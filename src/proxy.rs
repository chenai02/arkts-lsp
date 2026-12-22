//! Stdio JSON-RPC proxy around `devecocli serve lsp`.
//!
//! Client→server bytes are forwarded verbatim. Server→client frames are parsed,
//! passed through [`crate::translate::normalize_message`], and re-framed with a
//! corrected `Content-Length` — this is what turns ace-server's proprietary
//! hover payload into standard Markdown. All other messages are forwarded
//! unchanged.
//!
//! `stderr` is inherited so bridge and server logs still reach the editor's log
//! stream; `stdout` is reserved for LSP frames.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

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

    // Client → server: forward raw bytes; closing our stdin closes the child's.
    thread::spawn(move || {
        let stdin = io::stdin();
        let mut input = stdin.lock();
        let mut buffer = [0u8; 8192];
        loop {
            match input.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if child_stdin.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                    let _ = child_stdin.flush();
                }
            }
        }
    });

    // Server → client: parse frames, normalize bodies, re-frame.
    let stdout = io::stdout();
    let mut output = stdout.lock();
    let mut reader = BufReader::new(child_stdout);
    let mut headers = Vec::new();
    loop {
        headers.clear();
        match read_headers(&mut reader, &mut headers) {
            Ok(true) => {}
            Ok(false) => break,
            Err(_) => break,
        }
        let Some(length) = content_length(&headers) else {
            // Unexpected framing: forward the header bytes and everything left.
            let _ = output.write_all(&headers);
            let _ = io::copy(&mut reader, &mut output);
            let _ = output.flush();
            break;
        };
        let mut body = vec![0u8; length];
        if reader.read_exact(&mut body).is_err() {
            break;
        }
        let normalized = crate::translate::normalize_message(&body);
        let frame = format!("Content-Length: {}\r\n\r\n", normalized.len());
        if output.write_all(frame.as_bytes()).is_err()
            || output.write_all(&normalized).is_err()
            || output.flush().is_err()
        {
            break;
        }
    }
    drop(output);

    match child.wait() {
        Ok(status) => status.code().unwrap_or(1),
        Err(_) => 1,
    }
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
}
