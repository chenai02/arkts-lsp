//! LSP response normalization for DevEco's ace-server quirks.
//!
//! ace-server answers `textDocument/hover` with a non-standard payload:
//!
//! ```json
//! "contents": {
//!   "kind": "plaintext",
//!   "value": "{\"info\":[{\"code\":{\"language\":\"ts\",\"value\":\"(property) Index.history: number[]\"},\"data\":[{\"document\":\"...\",\"tags\":[]}]}]}"
//! }
//! ```
//!
//! DevEco Studio parses that JSON itself; every other LSP client shows the raw
//! string. We rewrite it into a standard Markdown `MarkupContent` (a fenced code
//! block per `code` entry followed by its `document` text) so any editor renders
//! hover properly.

use serde_json::Value;

/// Normalize a server→client JSON-RPC message body. Returns the body unchanged
/// unless it is a DevEco-shaped hover response.
pub fn normalize_message(body: &[u8]) -> Vec<u8> {
    let Ok(mut message) = serde_json::from_slice::<Value>(body) else {
        return body.to_vec();
    };

    let Some(result) = message.get_mut("result") else {
        return body.to_vec();
    };
    let Some(contents) = result.get_mut("contents") else {
        return body.to_vec();
    };

    let Some(markdown) = dev_eco_hover(contents) else {
        return body.to_vec();
    };

    *contents = serde_json::json!({ "kind": "markdown", "value": markdown });
    serde_json::to_vec(&message).unwrap_or_else(|_| body.to_vec())
}

/// If `contents` is a plaintext DevEco hover JSON, return its Markdown form.
fn dev_eco_hover(contents: &Value) -> Option<String> {
    let object = contents.as_object()?;
    if object.get("kind").and_then(Value::as_str) != Some("plaintext") {
        return None;
    }
    let raw = object.get("value").and_then(Value::as_str)?;
    dev_eco_hover_to_markdown(raw)
}

/// Convert the DevEco hover `info` JSON to standard Markdown.
pub fn dev_eco_hover_to_markdown(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let json: Value = serde_json::from_str(trimmed).ok()?;
    let info = json.get("info")?.as_array()?;

    let mut sections: Vec<String> = Vec::new();
    for entry in info {
        let Some(code) = entry.get("code") else {
            continue;
        };
        let Some(statement) = code.get("value").and_then(Value::as_str) else {
            continue;
        };
        if statement.trim().is_empty() {
            continue;
        }
        let language = code.get("language").and_then(Value::as_str).unwrap_or("ts");

        let mut section = format!("```{language}\n{}\n```", statement.trim_end());
        if let Some(data) = entry.get("data").and_then(Value::as_array) {
            for item in data {
                let document = item
                    .get("document")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if !document.is_empty() {
                    section.push_str("\n\n");
                    section.push_str(document);
                }
            }
        }
        sections.push(section);
    }

    if sections.is_empty() {
        None
    } else {
        Some(sections.join("\n\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn converts_dev_eco_hover_to_markdown() {
        let raw = r#"{"info":[{"code":{"language":"ts","value":"(property) IndexViewModel.precisionSearch: boolean"},"data":[{"document":"与 Legado 语义接近","tags":[]}]}]}"#;
        let markdown = dev_eco_hover_to_markdown(raw).unwrap();
        assert_eq!(
            markdown,
            "```ts\n(property) IndexViewModel.precisionSearch: boolean\n```\n\n与 Legado 语义接近"
        );
    }

    #[test]
    fn omits_empty_document_and_handles_multiple_entries() {
        let raw = r#"{"info":[
            {"code":{"language":"ts","value":"(property) Index.history: number[]"},"data":[{"document":"","tags":[]}]},
            {"code":{"value":"(method) Index.add(): void"},"data":[{"document":"Adds.","tags":[]},{"document":"More.","tags":[]}]}
        ]}"#;
        let markdown = dev_eco_hover_to_markdown(raw).unwrap();
        assert_eq!(
            markdown,
            "```ts\n(property) Index.history: number[]\n```\n\n```ts\n(method) Index.add(): void\n```\n\nAdds.\n\nMore."
        );
    }

    #[test]
    fn ignores_standard_or_unrelated_content() {
        assert!(dev_eco_hover_to_markdown("std::vector").is_none());
        assert!(dev_eco_hover_to_markdown(r#"{"other":1}"#).is_none());
        assert!(dev_eco_hover_to_markdown(r#"{"info":[]}"#).is_none());
    }

    #[test]
    fn normalizes_only_dev_eco_plaintext_hover_responses() {
        let hover = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "result": {
                "contents": {
                    "kind": "plaintext",
                    "value": r#"{"info":[{"code":{"language":"ts","value":"(property) Index.history: number[]"},"data":[{"document":"","tags":[]}]}]}"#
                }
            }
        });
        let out: Value =
            serde_json::from_slice(&normalize_message(hover.to_string().as_bytes())).unwrap();
        assert_eq!(out["result"]["contents"]["kind"], "markdown");
        assert_eq!(
            out["result"]["contents"]["value"],
            "```ts\n(property) Index.history: number[]\n```"
        );

        let standard = json!({
            "jsonrpc": "2.0",
            "id": 8,
            "result": { "contents": { "kind": "markdown", "value": "**hi**" } }
        });
        let bytes = standard.to_string().into_bytes();
        assert_eq!(normalize_message(&bytes), bytes);

        let other =
            b"{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{}}";
        assert_eq!(normalize_message(other), other);
    }
}
