//! Client → server protocol translation.
//!
//! DevEco's ace-server is built for DevEco Studio, not for standard LSP
//! clients. Two things differ from the LSP spec and break third-party
//! editors such as OpenIDEA:
//!
//! 1. **Document versions.** LSP says `textDocument.version` is an opaque
//!    counter that increases on every change. ace-server's private protocol
//!    uses it as the *length of the new text*: full-text syncs store it as the
//!    document version, incremental syncs compare it against the merged text
//!    length and force the client to reopen the file when they differ (never
//!    re-validating, so diagnostics go stale). devecocli's own MCP path
//!    mirrors this by sending `version: text.length` on `didOpen`.
//!
//! 2. **`initializationOptions`.** ace-server refuses to start unless the
//!    options carry `rootUri`, `lspServerWorkspacePath` and `modules`, and
//!    reads `clientType: "intellij"` to pick IntelliJ-flavoured settings. The
//!    standard entry point fills all of that in from `--projectPath` /
//!    `--sdkPath` *only when the client sent nothing*.
//!
//! 3. **Line endings.** Before storing or comparing any text ace-server runs
//!    it through `replaceSoftSpaceCharacter`, which turns every `\r\n` into
//!    `\n`. The version must therefore be the length of the *normalised*
//!    text; a CRLF file would otherwise be one unit too long per line and
//!    trip the length check. The bridge keeps the client's original text for
//!    its own offset math (LSP positions address the raw buffer) and only
//!    normalises when computing the version.
//!
//! The bridge keeps its own copy of every open document, so it can rewrite
//! each `didOpen` / `didChange` into the shape ace-server expects and top up
//! any client-provided options, keeping the editor on plain LSP.

use serde_json::{json, Value};

/// Fields ace-server reads from `initializationOptions` before it will serve.
/// Missing any of the first three makes `initialize` answer `{capabilities:{}}`.
const REQUIRED_OPTIONS: [&str; 3] = ["rootUri", "lspServerWorkspacePath", "modules"];

/// The `clientType` ace-server special-cases; anything else falls back to its
/// defaults (the bundled DevEco configuration uses the same value).
pub const INTELLIJ_CLIENT_TYPE: &str = "intellij";

/// ace-server's `replaceSoftSpaceCharacter`: CRLF becomes LF before the text
/// is stored or measured. Lone `\r` is left alone, as in the original.
pub fn normalize_line_endings(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Length of `text` in UTF-16 code units, which is what ace-server compares
/// the version against (and what a JS `string.length` would report), after
/// CRLF has been normalised the way the server does it.
pub fn text_version(text: &str) -> u64 {
    normalize_line_endings(text)
        .chars()
        .map(char::len_utf16)
        .sum::<usize>() as u64
}

/// Rewrite an `initialize` body so ace-server accepts it.
///
/// * `initializationOptions` absent or `null` → left alone: ace-server's
///   standard entry point derives the full set from the project path it was
///   started with, which is the best source of truth.
/// * options present → `clientType` is added when missing; the fields
///   ace-server cannot do without are filled from the request's `rootUri`
///   and workspace folders when the client omitted them.
///
/// Returns the body to forward (`None` when nothing needs changing or the
/// message is not JSON).
pub fn initialize_body(body: &[u8]) -> Option<Vec<u8>> {
    let mut message: Value = serde_json::from_slice(body).ok()?;
    let params = message.get_mut("params")?.as_object_mut()?;
    let root_uri = params
        .get("rootUri")
        .and_then(Value::as_str)
        .filter(|uri| !uri.is_empty())
        .or_else(|| {
            params
                .get("workspaceFolders")
                .and_then(|folders| folders.get(0))
                .and_then(|folder| folder.get("uri"))
                .and_then(Value::as_str)
        })
        .map(str::to_string);
    let Some(options) = params
        .get_mut("initializationOptions")
        .and_then(Value::as_object_mut)
    else {
        // Absent / null: let the server derive everything itself.
        return None;
    };

    let mut changed = false;
    for key in REQUIRED_OPTIONS {
        let present = options
            .get(key)
            .is_some_and(|value| !value.is_null() && value != &json!(""));
        if present {
            continue;
        }
        let filler = match (key, &root_uri) {
            ("rootUri", Some(uri)) | ("lspServerWorkspacePath", Some(uri)) => {
                Some(Value::String(uri.clone()))
            }
            // Without a workspace we cannot invent module paths; leave it out so
            // ace-server reports the precise missing field in its log.
            _ => None,
        };
        if let Some(value) = filler {
            options.insert((*key).to_string(), value);
            changed = true;
        }
    }

    if !options.contains_key("clientType") {
        options.insert(
            "clientType".to_string(),
            Value::String(INTELLIJ_CLIENT_TYPE.to_string()),
        );
        changed = true;
    }

    changed.then(|| serde_json::to_vec(&message).ok()).flatten()
}

/// Body of a `textDocument/didOpen` with `version` set to the text length.
pub fn did_open_body(body: &[u8], text: &str) -> Option<Vec<u8>> {
    let mut message: Value = serde_json::from_slice(body).ok()?;
    let version = text_version(text);
    let document = message.pointer_mut("/params/textDocument")?.as_object_mut()?;
    document.insert("version".to_string(), json!(version));
    Some(serde_json::to_vec(&message).ok()?)
}

/// Body of a `textDocument/didChange` with `version` set to the length of the
/// resulting text, which the caller has already merged from `contentChanges`.
/// Empty change lists are passed through untouched.
pub fn did_change_body(body: &[u8], merged_text: &str) -> Option<Vec<u8>> {
    let mut message: Value = serde_json::from_slice(body).ok()?;
    let changes = message
        .pointer("/params/contentChanges")
        .and_then(Value::as_array)?;
    if changes.is_empty() {
        return None;
    }
    let version = text_version(merged_text);
    let document = message.pointer_mut("/params/textDocument")?.as_object_mut()?;
    document.insert("version".to_string(), json!(version));
    Some(serde_json::to_vec(&message).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version_of(body: &[u8]) -> u64 {
        let message: Value = serde_json::from_slice(body).unwrap();
        message
            .pointer("/params/textDocument/version")
            .and_then(Value::as_u64)
            .unwrap()
    }

    #[test]
    fn text_version_counts_utf16_units() {
        assert_eq!(text_version(""), 0);
        assert_eq!(text_version("abc"), 3);
        // '😀' is one char, two UTF-16 units.
        assert_eq!(text_version("a😀b"), 4);
        assert_eq!(text_version("中文"), 2);
    }

    #[test]
    fn text_version_normalises_crlf_like_ace_server() {
        // ace-server stores text through replaceSoftSpaceCharacter (`\r\n` → `\n`)
        // and compares the version against that normalised text.
        assert_eq!(text_version("a\r\nb\r\n"), 4);
        assert_eq!(text_version("a\r\nb\r\n"), text_version("a\nb\n"));
        // Each CRLF line costs exactly one unit.
        let crlf = "struct A {\r\n  build() {}\r\n}\r\n";
        assert_eq!(text_version(crlf), crlf.len() as u64 - 3);
        // A lone CR is not touched by the server, so neither do we.
        assert_eq!(text_version("a\rb"), 3);
        // Mixed endings: only the CRLF pairs shrink.
        assert_eq!(text_version("a\r\nb\nc\rd"), 7);
    }

    #[test]
    fn normalize_line_endings_matches_server_semantics() {
        assert_eq!(normalize_line_endings("a\r\nb"), "a\nb");
        assert_eq!(normalize_line_endings("a\nb"), "a\nb");
        assert_eq!(normalize_line_endings("a\rb"), "a\rb");
        assert_eq!(normalize_line_endings("\r\n\r\n"), "\n\n");
    }

    #[test]
    fn did_change_version_uses_normalised_length_for_crlf() {
        // The merged text is what the client sent (CRLF preserved); the version
        // the server sees must be the LF-normalised length.
        let merged = "let a = 1\r\nlet b = 2\r\n";
        let body = br#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///a.ets","version":2},"contentChanges":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}},"text":"x"}]}}"#;
        let out = did_change_body(body, merged).unwrap();
        assert_eq!(version_of(&out), merged.len() as u64 - 2);
    }

    #[test]
    fn did_open_version_becomes_text_length() {
        let body = br#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///a.ets","languageId":"arkts","version":1,"text":"struct A {}"}}}"#;
        let out = did_open_body(body, "struct A {}").unwrap();
        assert_eq!(version_of(&out), "struct A {}".len() as u64);
        // Nothing else in the frame changes.
        let message: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(message["params"]["textDocument"]["uri"], "file:///a.ets");
        assert_eq!(message["params"]["textDocument"]["languageId"], "arkts");
    }

    #[test]
    fn did_open_version_uses_utf16_length_for_non_bmp_text() {
        // '😀' is one char but two UTF-16 units: the body carries a JSON escape,
        // the mirrored text carries the real character.
        let body = br#"{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":"file:///a.ets","languageId":"arkts","version":7,"text":"\ud83d\ude00"}}}"#;
        assert_eq!(version_of(&did_open_body(body, "\u{1F600}").unwrap()), 2);
    }

    #[test]
    fn did_change_version_becomes_merged_text_length() {
        let body = br#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///a.ets","version":2},"contentChanges":[{"text":"let x = 1\n"}]}}"#;
        let out = did_change_body(body, "let x = 1\n").unwrap();
        assert_eq!(version_of(&out), "let x = 1\n".len() as u64);
        // The change itself is forwarded as-is (range/text untouched).
        let message: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(message["params"]["contentChanges"][0]["text"], "let x = 1\n");
    }

    #[test]
    fn did_change_with_empty_changes_is_left_alone() {
        let body = br#"{"jsonrpc":"2.0","method":"textDocument/didChange","params":{"textDocument":{"uri":"file:///a.ets","version":9},"contentChanges":[]}}"#;
        assert!(did_change_body(body, "").is_none());
    }

    #[test]
    fn initialize_without_options_is_untouched() {
        let body = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":"file:///p","capabilities":{}}}"#;
        assert!(initialize_body(body).is_none());
        let null = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":"file:///p","initializationOptions":null,"capabilities":{}}}"#;
        assert!(initialize_body(null).is_none());
    }

    #[test]
    fn initialize_tops_up_client_options() {
        let body = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":"file:///p","workspaceFolders":[{"uri":"file:///p","name":"p"}],"initializationOptions":{"modules":[]}}}"#;
        let out: Value = serde_json::from_slice(&initialize_body(body).unwrap()).unwrap();
        let options = &out["params"]["initializationOptions"];
        assert_eq!(options["clientType"], "intellij");
        assert_eq!(options["rootUri"], "file:///p");
        assert_eq!(options["lspServerWorkspacePath"], "file:///p");
        assert_eq!(options["modules"], json!([])); // client value preserved
        // Client capabilities etc. untouched.
        assert_eq!(out["params"]["workspaceFolders"][0]["name"], "p");
    }

    #[test]
    fn initialize_keeps_existing_client_type_and_fields() {
        // Everything ace-server needs is already there: the frame is forwarded untouched.
        let body = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":"file:///p","initializationOptions":{"clientType":"deveco","rootUri":"file:///other","lspServerWorkspacePath":"x","modules":[{"name":"entry"}]}}}"#;
        assert!(initialize_body(body).is_none());
    }

    #[test]
    fn initialize_adds_client_type_even_when_other_fields_present() {
        let body = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"rootUri":"file:///p","initializationOptions":{"rootUri":"file:///other","lspServerWorkspacePath":"x","modules":[{"name":"entry"}]}}}"#;
        let out: Value = serde_json::from_slice(&initialize_body(body).unwrap()).unwrap();
        let options = &out["params"]["initializationOptions"];
        assert_eq!(options["clientType"], "intellij");
        assert_eq!(options["rootUri"], "file:///other");
        assert_eq!(options["lspServerWorkspacePath"], "x");
        assert_eq!(options["modules"][0]["name"], "entry");
    }

    #[test]
    fn initialize_without_workspace_only_adds_client_type() {
        let body = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"initializationOptions":{"modules":[]}}}"#;
        let out: Value = serde_json::from_slice(&initialize_body(body).unwrap()).unwrap();
        let options = &out["params"]["initializationOptions"];
        assert_eq!(options["clientType"], "intellij");
        assert!(options.get("rootUri").is_none());
        assert!(options.get("lspServerWorkspacePath").is_none());
    }

    #[test]
    fn non_json_or_unrelated_bodies_yield_none() {
        assert!(initialize_body(b"not json").is_none());
        assert!(did_open_body(b"[]", "").is_none());
        let response = br#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
        assert!(initialize_body(response).is_none());
    }
}
