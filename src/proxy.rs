//! Stdio JSON-RPC proxy around `devecocli serve lsp`.
//!
//! Server→client frames are parsed and normalized (ace-server's hover payload
//! becomes standard Markdown; the `initialize` response gains a semantic-tokens
//! capability). Client→server `initialize` / `didOpen` / `didChange` frames
//! are translated into ace-server's private protocol (see `protocol.rs`);
//! `textDocument/semanticTokens/*` requests are answered locally with
//! tree-sitter tokens; everything else is forwarded verbatim.
//!
//! `stderr` is inherited so bridge and server logs still reach the editor's log
//! stream; `stdout` is reserved for LSP frames.

use crate::highlight;
use crate::protocol;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;

struct DocState {
    language_id: String,
    /// The text as the client sent it (CRLF intact). LSP positions and the
    /// semantic-token offsets address this buffer.
    raw: String,
    /// The text as ace-server stores it: CRLF normalised to LF, exactly as
    /// its `replaceSoftSpaceCharacter` does on every text it receives. This is
    /// what the forwarded `version` is computed from.
    text: String,
    tokens: Option<Vec<highlight::Token>>,
}

type Docs = Arc<Mutex<HashMap<String, DocState>>>;
type Output = Arc<Mutex<io::Stdout>>;

enum ClientAction {
    Forward,
    /// Forward the frame with this body instead of the one the client sent.
    ForwardBody(Vec<u8>),
    Respond(Vec<u8>),
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

/// Spawn `program args` and proxy LSP stdio, normalizing known DevEco quirks.
/// Returns the child's exit code.
pub fn run(program: &Path, args: &[String], cwd: &Path) -> i32 {
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = writeln!(
                io::stderr(),
                "[arkts-lsp] failed to start {}: {error}",
                program.display()
            );
            return 1;
        }
    };

    let mut child_stdin = match child.stdin.take() {
        Some(stdin) => stdin,
        None => return 1,
    };
    let child_stdout = match child.stdout.take() {
        Some(stdout) => stdout,
        None => return 1,
    };

    let output: Output = Arc::new(Mutex::new(io::stdout()));
    let docs: Docs = Arc::new(Mutex::new(HashMap::new()));
    let initialize_id: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let openidea = Arc::new(AtomicBool::new(false));

    // Client → server: parse frames, track documents, answer semantic tokens locally.
    {
        let docs = Arc::clone(&docs);
        let output = Arc::clone(&output);
        let initialize_id = Arc::clone(&initialize_id);
        let openidea = Arc::clone(&openidea);
        thread::spawn(move || {
            let stdin = io::stdin();
            let mut reader = BufReader::new(stdin.lock());
            let mut headers = Vec::new();
            loop {
                headers.clear();
                match read_headers(&mut reader, &mut headers) {
                    Ok(true) => {}
                    Ok(false) | Err(_) => break,
                }
                let Some(length) = content_length(&headers) else {
                    let _ = child_stdin.write_all(&headers);
                    let _ = io::copy(&mut reader, &mut child_stdin);
                    let _ = child_stdin.flush();
                    break;
                };
                let mut body = vec![0u8; length];
                if reader.read_exact(&mut body).is_err() {
                    break;
                }
                let action = handle_client_message(&body, &docs, &initialize_id, &openidea);
                match action {
                    ClientAction::Forward => {
                        if child_stdin.write_all(&headers).is_err()
                            || child_stdin.write_all(&body).is_err()
                        {
                            break;
                        }
                        let _ = child_stdin.flush();
                    }
                    ClientAction::ForwardBody(rewritten) => {
                        let header = format!("Content-Length: {}\r\n\r\n", rewritten.len());
                        if child_stdin.write_all(header.as_bytes()).is_err()
                            || child_stdin.write_all(&rewritten).is_err()
                        {
                            break;
                        }
                        let _ = child_stdin.flush();
                    }
                    ClientAction::Respond(response) => {
                        if write_frame(&output, &response).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }

    // Server → client: parse frames, normalize bodies, inject capabilities, re-frame.
    let mut reader = BufReader::new(child_stdout);
    let mut headers = Vec::new();
    loop {
        headers.clear();
        match read_headers(&mut reader, &mut headers) {
            Ok(true) => {}
            Ok(false) | Err(_) => break,
        }
        let Some(length) = content_length(&headers) else {
            // Unexpected framing: forward the header bytes and everything left.
            let mut out = lock(&output);
            let _ = out.write_all(&headers);
            let _ = io::copy(&mut reader, &mut *out);
            let _ = out.flush();
            break;
        };
        let mut body = vec![0u8; length];
        if reader.read_exact(&mut body).is_err() {
            break;
        }
        let normalized =
            process_server_message(&body, &initialize_id, openidea.load(Ordering::Relaxed));
        if write_frame(&output, &normalized).is_err() {
            break;
        }
    }
    drop(output);

    match child.wait() {
        Ok(status) => status.code().unwrap_or(1),
        Err(_) => 1,
    }
}

fn write_frame(output: &Output, body: &[u8]) -> io::Result<()> {
    let mut out = lock(output);
    write!(out, "Content-Length: {}\r\n\r\n", body.len())?;
    out.write_all(body)?;
    out.flush()
}

/// Normalize a server→client message and add our semantic tokens capability to
/// the `initialize` response.
fn process_server_message(
    body: &[u8],
    initialize_id: &Mutex<Option<Value>>,
    openidea: bool,
) -> Vec<u8> {
    if let Ok(mut message) = serde_json::from_slice::<Value>(body) {
        let is_initialize_response =
            message.get("method").is_none() && message.get("id").is_some() && {
                let mut pending = lock(initialize_id);
                if pending.is_some() && pending.as_ref() == message.get("id") {
                    *pending = None;
                    true
                } else {
                    false
                }
            };
        if is_initialize_response && highlight::inject_initialize_capability(&mut message, openidea)
        {
            return serde_json::to_vec(&message).unwrap_or_else(|_| body.to_vec());
        }
    }
    crate::translate::normalize_message(body)
}

/// Handle one client→server frame. Local semantic-token requests return a
/// response body instead of being forwarded. `initialize`, `didOpen` and
/// `didChange` are forwarded with a rewritten body; every other message is
/// forwarded as received.
fn handle_client_message(
    body: &[u8],
    docs: &Docs,
    initialize_id: &Mutex<Option<Value>>,
    openidea: &AtomicBool,
) -> ClientAction {
    if let Some(rewritten) = translate_client_body(body, docs) {
        return ClientAction::ForwardBody(rewritten);
    }
    let Ok(message) = serde_json::from_slice::<Value>(body) else {
        return ClientAction::Forward;
    };
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return ClientAction::Forward;
    };
    let params = message.get("params").unwrap_or(&Value::Null);
    match method {
        "initialize" => {
            if let Some(id) = message.get("id") {
                *lock(initialize_id) = Some(id.clone());
            }
            openidea.store(highlight::is_openidea_client(params), Ordering::Relaxed);
            ClientAction::Forward
        }
        "textDocument/didOpen" => ClientAction::Forward,
        "textDocument/didChange" => ClientAction::Forward,
        "textDocument/didClose" => {
            close_document(docs, params);
            ClientAction::Forward
        }
        "textDocument/semanticTokens/full" | "textDocument/semanticTokens/range" => {
            let Some(id) = message.get("id") else {
                return ClientAction::Forward;
            };
            let uri = params
                .pointer("/textDocument/uri")
                .and_then(Value::as_str)
                .unwrap_or("");
            let tokens = document_tokens(docs, uri);
            let tokens = if method.ends_with("/range") {
                params
                    .get("range")
                    .map(|range| highlight::tokens_in_range(&tokens, range))
                    .unwrap_or(tokens)
            } else {
                tokens
            };
            let data = highlight::encode_tokens_for(&tokens, openidea.load(Ordering::Relaxed));
            let response = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "data": data },
            });
            match serde_json::to_vec(&response) {
                Ok(bytes) => ClientAction::Respond(bytes),
                Err(_) => ClientAction::Forward,
            }
        }
        _ => ClientAction::Forward,
    }
}

/// Translate the client→server frames ace-server needs in its own shape.
/// Updates the local document mirror as a side effect and returns the body to
/// forward, or `None` when the frame is forwarded untouched.
fn translate_client_body(body: &[u8], docs: &Docs) -> Option<Vec<u8>> {
    let Ok(message) = serde_json::from_slice::<Value>(body) else {
        return None;
    };
    let method = message.get("method")?.as_str()?;
    let params = message.get("params")?;
    match method {
        "initialize" => protocol::initialize_body(body),
        "textDocument/didOpen" => {
            let text = open_document(docs, params)?;
            protocol::did_open_body(body, &text)
        }
        "textDocument/didChange" => {
            let merged = change_document(docs, params)?;
            protocol::did_change_body(body, &merged)
        }
        _ => None,
    }
}

/// Record a newly opened document and return the text ace-server will store.
fn open_document(docs: &Docs, params: &Value) -> Option<String> {
    let text_document = params.get("textDocument")?;
    let (Some(uri), Some(text)) = (
        text_document.get("uri").and_then(Value::as_str),
        text_document.get("text").and_then(Value::as_str),
    ) else {
        return None;
    };
    let language_id = text_document
        .get("languageId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let normalized = protocol::normalize_line_endings(text);
    lock(docs).insert(
        uri.to_string(),
        DocState {
            language_id,
            raw: text.to_string(),
            text: normalized.clone(),
            tokens: None,
        },
    );
    Some(normalized)
}

/// Apply a change list to the document mirror and return the text ace-server
/// will store afterwards.
///
/// Ranges are resolved against the raw buffer, because that is what the
/// client's positions address. The resulting raw text is then normalised the
/// same way the server normalises what it receives, so the mirror's `text`
/// stays byte-identical to the server's copy — including for incremental
/// edits, which the server also normalises after splicing.
fn change_document(docs: &Docs, params: &Value) -> Option<String> {
    let uri = params
        .pointer("/textDocument/uri")
        .and_then(Value::as_str)?;
    let changes = params.get("contentChanges")?.as_array()?;
    let mut docs = lock(docs);
    let doc = docs.get_mut(uri)?;
    for change in changes {
        let Some(text) = change.get("text").and_then(Value::as_str) else {
            continue;
        };
        match change.get("range") {
            Some(range) if !range.is_null() => {
                let (Some(start), Some(end)) = (range.get("start"), range.get("end")) else {
                    continue;
                };
                let start = position_to_offset(&doc.raw, start);
                let end = position_to_offset(&doc.raw, end);
                if start <= end && end <= doc.raw.len() {
                    doc.raw.replace_range(start..end, text);
                }
            }
            _ => doc.raw = text.to_string(),
        }
    }
    doc.text = protocol::normalize_line_endings(&doc.raw);
    doc.tokens = None;
    Some(doc.text.clone())
}

fn close_document(docs: &Docs, params: &Value) {
    if let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) {
        lock(docs).remove(uri);
    }
}

fn document_tokens(docs: &Docs, uri: &str) -> Vec<highlight::Token> {
    let mut docs = lock(docs);
    let Some(doc) = docs.get_mut(uri) else {
        return Vec::new();
    };
    if doc.tokens.is_none() {
        // Token offsets are shown in the editor's buffer, so tokenise the raw
        // text rather than the server-normalised copy.
        doc.tokens = Some(if is_arkts_document(uri, &doc.language_id) {
            highlight::tokenize(&doc.raw)
        } else {
            Vec::new()
        });
    }
    doc.tokens.clone().unwrap_or_default()
}

fn is_arkts_document(uri: &str, language_id: &str) -> bool {
    let id = language_id.to_ascii_lowercase();
    let path = uri
        .split(['?', '#'])
        .next()
        .unwrap_or(uri)
        .to_ascii_lowercase();
    path.ends_with(".ets") || id == "arkts" || id == "ets"
}

/// UTF-16 LSP position (zero-based line/character) to a byte offset.
fn position_to_offset(text: &str, position: &Value) -> usize {
    let line = position.get("line").and_then(Value::as_u64).unwrap_or(0) as usize;
    let character = position
        .get("character")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let mut line_start = 0usize;
    for _ in 0..line {
        let Some(newline) = text[line_start..].find('\n') else {
            return text.len();
        };
        line_start += newline + 1;
    }
    let mut line_end = text[line_start..]
        .find('\n')
        .map(|newline| line_start + newline)
        .unwrap_or(text.len());
    if line_end > line_start && text.as_bytes()[line_end - 1] == b'\r' {
        line_end -= 1;
    }
    let line_text = &text[line_start..line_end];
    let mut units = 0usize;
    for (offset, ch) in line_text.char_indices() {
        if units >= character {
            return line_start + offset;
        }
        let next = units + ch.len_utf16();
        if next > character {
            return line_start + offset;
        }
        units = next;
    }
    line_end
}

/// Read LSP header lines up to the blank separator. Returns `Ok(false)` at EOF.
fn read_headers<R: BufRead>(reader: &mut R, headers: &mut Vec<u8>) -> io::Result<bool> {
    loop {
        let mut line = Vec::new();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(false);
        }
        headers.extend_from_slice(&line);
        if line == b"\r\n" || line == b"\n" {
            return Ok(true);
        }
        if headers.len() > 64 * 1024 {
            return Ok(false);
        }
    }
}

fn content_length(headers: &[u8]) -> Option<usize> {
    let text = String::from_utf8_lossy(headers);
    for line in text.split('\n') {
        let line = line.trim();
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            if let Ok(length) = value.trim().parse::<usize>() {
                return Some(length);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_content_length_and_headers() {
        let raw = b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\nContent-Length: 23\r\n\r\n";
        let mut cursor = Cursor::new(&raw[..]);
        let mut headers = Vec::new();
        assert!(read_headers(&mut cursor, &mut headers).unwrap());
        assert_eq!(content_length(&headers), Some(23));
    }

    #[test]
    fn reports_eof_and_missing_length() {
        let mut cursor = Cursor::new(&b"X: y\r\n\r\n"[..]);
        let mut headers = Vec::new();
        assert!(read_headers(&mut cursor, &mut headers).unwrap());
        assert_eq!(content_length(&headers), None);

        let mut cursor = Cursor::new(&b""[..]);
        let mut headers = Vec::new();
        assert!(!read_headers(&mut cursor, &mut headers).unwrap());
    }

    #[test]
    fn injects_semantic_tokens_into_initialize_response() {
        let initialize_id = Mutex::new(Some(json!(1)));
        let response = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "capabilities": { "hoverProvider": true } }
        });
        let body = serde_json::to_vec(&response).unwrap();
        let out: Value =
            serde_json::from_slice(&process_server_message(&body, &initialize_id, false)).unwrap();
        assert!(out["result"]["capabilities"]["semanticTokensProvider"]["full"] == true);
        assert!(lock(&initialize_id).is_none());
    }

    #[test]
    fn openidea_client_gets_keyword_alias_legend_and_tokens() {
        let docs: Docs = Arc::new(Mutex::new(HashMap::new()));
        let initialize_id = Mutex::new(None);
        let openidea = AtomicBool::new(false);
        let initialize = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": { "name": "OpenIDEA", "version": "0.1.62" },
                "capabilities": {}
            }
        });
        assert!(matches!(
            handle_client_message(
                &serde_json::to_vec(&initialize).unwrap(),
                &docs,
                &initialize_id,
                &openidea
            ),
            ClientAction::Forward
        ));
        assert!(openidea.load(Ordering::Relaxed));
        let response = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "capabilities": {} }
        });
        let out: Value = serde_json::from_slice(&process_server_message(
            &serde_json::to_vec(&response).unwrap(),
            &initialize_id,
            openidea.load(Ordering::Relaxed),
        ))
        .unwrap();
        let types = out["result"]["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .unwrap();
        assert_eq!(
            types.last().and_then(Value::as_str),
            Some(highlight::OPENIDEA_KEYWORD_TYPE)
        );

        let open = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": "file:///app/Index.ets",
                    "languageId": "arkts",
                    "version": 1,
                    "text": "struct Index {}\n"
                }
            }
        });
        handle_client_message(
            &serde_json::to_vec(&open).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        );
        let request = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/semanticTokens/full",
            "params": { "textDocument": { "uri": "file:///app/Index.ets" } }
        });
        let ClientAction::Respond(response) = handle_client_message(
            &serde_json::to_vec(&request).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        ) else {
            panic!("semantic tokens request should be answered locally");
        };
        let response: Value = serde_json::from_slice(&response).unwrap();
        let data = response["result"]["data"].as_array().unwrap();
        // First token is `struct`, using the OpenIDEA keyword alias index.
        assert_eq!(data[3], highlight::TOKEN_TYPES.len() as u64);
    }

    #[test]
    fn tracks_documents_and_answers_semantic_tokens() {
        let docs: Docs = Arc::new(Mutex::new(HashMap::new()));
        let initialize_id = Mutex::new(None);
        let openidea = AtomicBool::new(false);
        let open = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": "file:///app/Index.ets",
                    "languageId": "arkts",
                    "version": 1,
                    "text": "const s = \"😀\";\nstruct Index { build() {} }\n"
                }
            }
        });
        // didOpen is forwarded with `version` rewritten to the text length.
        let ClientAction::ForwardBody(forwarded) = handle_client_message(
            &serde_json::to_vec(&open).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        ) else {
            panic!("didOpen should be forwarded with a rewritten body");
        };
        let rewritten: Value = serde_json::from_slice(&forwarded).unwrap();
        let expected_text = "const s = \"😀\";\nstruct Index { build() {} }\n";
        assert_eq!(
            rewritten["params"]["textDocument"]["version"],
            expected_text.encode_utf16().count()
        );
        assert_eq!(rewritten["params"]["textDocument"]["text"], expected_text);

        // UTF-16 position 11..13 covers the surrogate pair in line 0.
        let change = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": "file:///app/Index.ets", "version": 2 },
                "contentChanges": [{
                    "range": { "start": { "line": 0, "character": 11 }, "end": { "line": 0, "character": 13 } },
                    "text": "x"
                }]
            }
        });
        // didChange is forwarded with `version` rewritten to the merged text length.
        let ClientAction::ForwardBody(forwarded) = handle_client_message(
            &serde_json::to_vec(&change).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        ) else {
            panic!("didChange should be forwarded with a rewritten body");
        };
        let rewritten: Value = serde_json::from_slice(&forwarded).unwrap();
        let merged_text = "const s = \"x\";\nstruct Index { build() {} }\n";
        assert_eq!(
            rewritten["params"]["textDocument"]["version"],
            merged_text.encode_utf16().count()
        );
        // The incremental edit itself is forwarded untouched.
        assert_eq!(rewritten["params"]["contentChanges"][0]["text"], "x");
        assert_eq!(
            lock(&docs).get("file:///app/Index.ets").unwrap().text,
            merged_text
        );

        let request = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/semanticTokens/full",
            "params": { "textDocument": { "uri": "file:///app/Index.ets" } }
        });
        let ClientAction::Respond(response) = handle_client_message(
            &serde_json::to_vec(&request).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        ) else {
            panic!("semantic tokens request should be answered locally");
        };
        let response: Value = serde_json::from_slice(&response).unwrap();
        assert_eq!(response["id"], 2);
        assert!(!response["result"]["data"].as_array().unwrap().is_empty());

        let range_request = json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/semanticTokens/range",
            "params": {
                "textDocument": { "uri": "file:///app/Index.ets" },
                "range": {
                    "start": { "line": 1, "character": 0 },
                    "end": { "line": 1, "character": 40 }
                }
            }
        });
        let ClientAction::Respond(response) = handle_client_message(
            &serde_json::to_vec(&range_request).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        ) else {
            panic!("range request should be answered locally");
        };
        let response: Value = serde_json::from_slice(&response).unwrap();
        let data = response["result"]["data"].as_array().unwrap();
        assert!(!data.is_empty());
        // The first token is on line 1 (deltaLine 1 from line 0), i.e. `struct`.
        assert_eq!(data[0], 1);

        let close = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didClose",
            "params": { "textDocument": { "uri": "file:///app/Index.ets" } }
        });
        assert!(matches!(
            handle_client_message(
                &serde_json::to_vec(&close).unwrap(),
                &docs,
                &initialize_id,
                &openidea
            ),
            ClientAction::Forward
        ));
        assert!(lock(&docs).is_empty());
    }

    #[test]
    fn crlf_documents_mirror_the_server_text_and_keep_raw_for_ranges() {
        let docs: Docs = Arc::new(Mutex::new(HashMap::new()));
        let initialize_id = Mutex::new(None);
        let openidea = AtomicBool::new(false);
        let uri = "file:///app/Crlf.ets";
        // A Windows-checkout file: every line ends in CRLF.
        let crlf_text = "@Entry\r\n@Component\r\nstruct Crlf {}\r\n";

        let open = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": uri, "languageId": "arkts", "version": 1, "text": crlf_text } }
        });
        let ClientAction::ForwardBody(forwarded) = handle_client_message(
            &serde_json::to_vec(&open).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        ) else {
            panic!("didOpen should be forwarded with a rewritten body");
        };
        let rewritten: Value = serde_json::from_slice(&forwarded).unwrap();
        // Version is the length of the normalised text, matching what
        // ace-server stores via replaceSoftSpaceCharacter; the frame's text
        // itself is forwarded untouched for the server to normalise itself.
        let normalised_len = crlf_text.replace("\r\n", "\n").encode_utf16().count();
        assert_eq!(
            rewritten["params"]["textDocument"]["version"],
            normalised_len
        );
        assert_eq!(rewritten["params"]["textDocument"]["text"], crlf_text);
        // The mirror holds BOTH: the raw text for LSP positions, and the
        // normalised text identical to the server's copy. They differ only
        // in line endings. (Scope the guard: the next handle_client_message
        // locks the same mutex.)
        {
            let docs_guard = lock(&docs);
            let doc = docs_guard.get(uri).unwrap();
            assert_eq!(doc.raw, crlf_text);
            assert_eq!(doc.text, crlf_text.replace("\r\n", "\n"));
            assert_eq!(
                doc.text.chars().filter(|c| *c != '\n').count(),
                doc.raw.chars().filter(|c| *c != '\r' && *c != '\n').count()
            );
        }

        // An incremental edit on line 2 is resolved against the raw text...
        let change = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{
                    "range": { "start": { "line": 2, "character": 13 }, "end": { "line": 2, "character": 13 } },
                    "text": " // note"
                }]
            }
        });
        let ClientAction::ForwardBody(forwarded) = handle_client_message(
            &serde_json::to_vec(&change).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        ) else {
            panic!("didChange should be forwarded with a rewritten body");
        };
        let rewritten: Value = serde_json::from_slice(&forwarded).unwrap();
        // Line 2 is "struct Crlf {}"; character 13 is right after the "{".
        let merged = crlf_text.replace("struct Crlf {}", "struct Crlf { // note}");
        let server_text = merged.replace("\r\n", "\n");
        assert_eq!(
            rewritten["params"]["textDocument"]["version"],
            server_text.encode_utf16().count()
        );
        // ...and both mirror copies are updated consistently: the raw keeps
        // CRLF (positions stay valid), `text` equals the server's copy.
        let docs_guard = lock(&docs);
        let doc = docs_guard.get(uri).unwrap();
        assert_eq!(doc.raw, merged);
        assert_eq!(doc.text, server_text);
        assert!(doc.raw.contains("\r\n"));
        assert!(!doc.text.contains('\r'));
    }

    #[test]
    fn full_text_did_change_normalises_crlf_on_entry() {
        let docs: Docs = Arc::new(Mutex::new(HashMap::new()));
        let initialize_id = Mutex::new(None);
        let openidea = AtomicBool::new(false);
        let uri = "file:///app/Full.ets";
        let open = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": uri, "languageId": "arkts", "version": 1, "text": "a\n" } }
        });
        handle_client_message(
            &serde_json::to_vec(&open).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        );

        // The client replaces the whole buffer with a CRLF version.
        let crlf = "struct X {}\r\nstruct Y {}\r\n";
        let change = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": { "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": crlf }] }
        });
        let ClientAction::ForwardBody(forwarded) = handle_client_message(
            &serde_json::to_vec(&change).unwrap(),
            &docs,
            &initialize_id,
            &openidea,
        ) else {
            panic!("didChange should be forwarded with a rewritten body");
        };
        let rewritten: Value = serde_json::from_slice(&forwarded).unwrap();
        let server_text = crlf.replace("\r\n", "\n");
        assert_eq!(
            rewritten["params"]["textDocument"]["version"],
            server_text.encode_utf16().count()
        );
        assert_eq!(rewritten["params"]["contentChanges"][0]["text"], crlf);
        let docs_guard = lock(&docs);
        let doc = docs_guard.get(uri).unwrap();
        assert_eq!(doc.raw, crlf);
        assert_eq!(doc.text, server_text);
    }
}
