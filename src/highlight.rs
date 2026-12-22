//! Synthesized LSP semantic tokens for ArkTS.
//!
//! DevEco's ace-server does not advertise `semanticTokensProvider`, so editors
//! have no ArkTS syntax highlighting beyond whatever grammar they bundle. We
//! answer `textDocument/semanticTokens/{full,range}` locally with tokens from
//! `tree-sitter-arkts` and this crate's highlight query. The proxy injects the
//! matching capability into the `initialize` response.

use serde_json::{json, Value};
use std::sync::OnceLock;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Language, Parser, Query, QueryCursor};

/// Standard LSP semantic token types, in legend order.
pub const TOKEN_TYPES: &[&str] = &[
    "namespace",
    "type",
    "class",
    "enum",
    "interface",
    "struct",
    "typeParameter",
    "parameter",
    "variable",
    "property",
    "enumMember",
    "decorator",
    "event",
    "function",
    "method",
    "macro",
    "label",
    "comment",
    "string",
    "keyword",
    "number",
    "regexp",
    "operator",
];

/// Standard LSP semantic token modifiers, in legend order.
pub const TOKEN_MODIFIERS: &[&str] = &[
    "declaration",
    "definition",
    "readonly",
    "static",
    "deprecated",
    "abstract",
    "async",
    "modification",
    "documentation",
    "defaultLibrary",
];

/// OpenIDEA's semantic layer intentionally ignores standard `keyword` tokens
/// (its syntax highlighter handles them). Its `TYPE_CLASS` maps `selfKeyword`
/// to its keyword class, so OpenIDEA clients get this legend alias for keywords
/// that their TypeScript mode leaves uncoloured, such as `struct` and `lazy`.
pub const OPENIDEA_KEYWORD_TYPE: &str = "selfKeyword";

/// Token types for the legend: the standard set, plus OpenIDEA's keyword alias.
pub fn token_types(openidea: bool) -> Vec<&'static str> {
    let mut types = TOKEN_TYPES.to_vec();
    if openidea {
        types.push(OPENIDEA_KEYWORD_TYPE);
    }
    types
}

/// Whether a client identifies itself as OpenIDEA.
pub fn is_openidea_client(params: &Value) -> bool {
    params
        .pointer("/clientInfo/name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("openidea"))
}

const MOD_DECLARATION: u16 = 1 << 0;
const MOD_READONLY: u16 = 1 << 2;
const MOD_DOCUMENTATION: u16 = 1 << 8;
const MOD_DEFAULT_LIBRARY: u16 = 1 << 9;

/// A single-line semantic token with UTF-16 columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub line: u32,
    pub start: u32,
    pub len: u32,
    pub type_idx: u8,
    pub mods: u16,
}

struct Highlighter {
    query: Query,
    /// Encoded paint for each capture index (`None` = leave uncoloured).
    paints: Vec<Option<u16>>,
}

static HIGHLIGHTER: OnceLock<Option<Highlighter>> = OnceLock::new();

fn highlighter() -> Option<&'static Highlighter> {
    HIGHLIGHTER
        .get_or_init(|| {
            let language = Language::new(tree_sitter_arkts::LANGUAGE);
            match Query::new(&language, include_str!("../queries/arkts/highlights.scm")) {
                Ok(query) => {
                    let paints = query
                        .capture_names()
                        .iter()
                        .map(|name| paint_for(name))
                        .collect();
                    Some(Highlighter { query, paints })
                }
                Err(error) => {
                    eprintln!("[arkts-lsp] failed to compile ArkTS highlight query: {error}");
                    None
                }
            }
        })
        .as_ref()
}

fn type_index(name: &str) -> u8 {
    TOKEN_TYPES
        .iter()
        .position(|token| *token == name)
        .expect("token type is in TOKEN_TYPES") as u8
}

fn encode_paint(type_name: &str, mods: u16) -> u16 {
    ((u16::from(type_index(type_name))) + 1) | (mods << 5)
}

fn paint_for(capture: &str) -> Option<u16> {
    // Longest dotted prefix first, like nvim-treesitter's capture names.
    let mut prefix = capture;
    loop {
        if let Some((_, type_name, mods)) = PAINTS.iter().find(|(name, _, _)| *name == prefix) {
            return type_name.map(|type_name| encode_paint(type_name, *mods));
        }
        let dot = prefix.rfind('.')?;
        prefix = &prefix[..dot];
    }
}

const PAINTS: &[(&str, Option<&str>, u16)] = &[
    ("spell", None, 0),
    ("none", None, 0),
    ("embedded", None, 0),
    ("punctuation", None, 0),
    ("keyword", Some("keyword"), 0),
    ("include", Some("keyword"), 0),
    ("import", Some("keyword"), 0),
    ("conditional", Some("keyword"), 0),
    ("repeat", Some("keyword"), 0),
    ("exception", Some("keyword"), 0),
    ("boolean", Some("keyword"), 0),
    ("string.escape", Some("regexp"), 0),
    ("escape", Some("regexp"), 0),
    ("string.regex", Some("regexp"), 0),
    ("string.regexp", Some("regexp"), 0),
    ("string", Some("string"), 0),
    ("character", Some("string"), 0),
    ("number", Some("number"), 0),
    ("float", Some("number"), 0),
    ("constant.builtin", Some("keyword"), 0),
    ("constant.macro", Some("macro"), 0),
    ("constant", Some("variable"), MOD_READONLY),
    ("comment.documentation", Some("comment"), MOD_DOCUMENTATION),
    ("comment.doc", Some("comment"), MOD_DOCUMENTATION),
    ("comment", Some("comment"), 0),
    ("function.builtin", Some("function"), MOD_DEFAULT_LIBRARY),
    ("function.macro", Some("macro"), 0),
    ("function.definition", Some("function"), MOD_DECLARATION),
    ("function.method.call", Some("method"), 0),
    ("function.method", Some("method"), 0),
    ("function.call", Some("function"), 0),
    ("function", Some("function"), 0),
    ("method", Some("method"), 0),
    ("constructor", Some("class"), 0),
    ("type.builtin", Some("type"), MOD_DEFAULT_LIBRARY),
    ("type.class", Some("class"), 0),
    ("type.object", Some("class"), 0),
    ("type.trait", Some("interface"), 0),
    ("type.enum.entry", Some("enumMember"), 0),
    ("type.enum", Some("enum"), 0),
    ("type.alias", Some("type"), 0),
    ("type.parameter", Some("typeParameter"), 0),
    ("type", Some("type"), 0),
    ("module.builtin", Some("namespace"), MOD_DEFAULT_LIBRARY),
    ("module", Some("namespace"), 0),
    ("namespace", Some("namespace"), 0),
    ("variable.builtin", Some("keyword"), 0),
    ("variable.member", Some("property"), 0),
    ("variable.field", Some("property"), 0),
    ("variable.parameter", Some("parameter"), 0),
    ("parameter", Some("parameter"), 0),
    ("variable", Some("variable"), 0),
    ("property", Some("property"), 0),
    ("field", Some("property"), 0),
    ("attribute", Some("decorator"), 0),
    ("label", Some("label"), 0),
    ("tag", Some("class"), 0),
    ("operator", Some("operator"), 0),
];

/// Parse `text` and return its non-overlapping ArkTS semantic tokens.
pub fn tokenize(text: &str) -> Vec<Token> {
    const MAX_HIGHLIGHT_BYTES: usize = 16 * 1024 * 1024;
    if text.len() > MAX_HIGHLIGHT_BYTES {
        return Vec::new();
    }
    let Some(highlighter) = highlighter() else {
        return Vec::new();
    };
    let language = Language::new(tree_sitter_arkts::LANGUAGE);
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return Vec::new();
    }
    let Some(tree) = parser.parse(text, None) else {
        return Vec::new();
    };

    // (byte len, pattern rank, start, end, paint): larger nodes are painted
    // first, so inner nodes and later patterns overwrite them.
    let mut captures: Vec<(usize, usize, usize, usize, u16)> = Vec::new();
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(&highlighter.query, tree.root_node(), text.as_bytes());
    while let Some(m) = matches.next() {
        for capture in m.captures {
            let Some(paint) = highlighter.paints[capture.index as usize] else {
                continue;
            };
            let range = capture.node.byte_range();
            if range.start < range.end {
                captures.push((
                    range.end - range.start,
                    m.pattern_index,
                    range.start,
                    range.end,
                    paint,
                ));
            }
        }
    }
    captures.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));

    let mut painted = vec![0u16; text.len()];
    for &(_, _, start, end, paint) in &captures {
        painted[start..end].fill(paint);
    }

    let mut tokens = Vec::new();
    let mut line_no = 0u32;
    let mut line_start = 0usize;
    loop {
        let mut line_end = line_start;
        while line_end < text.len() && text.as_bytes()[line_end] != b'\n' {
            line_end += 1;
        }
        let content_end = if line_end > line_start && text.as_bytes()[line_end - 1] == b'\r' {
            line_end - 1
        } else {
            line_end
        };

        let mut pos = line_start;
        let mut utf16_before_pos = 0u32;
        while pos < content_end {
            let value = painted[pos];
            let run_start = pos;
            while pos < content_end && painted[pos] == value {
                pos += 1;
            }
            let run_end = pos;
            let run_utf16_start = utf16_before_pos;
            let run_utf16_end =
                run_utf16_start + text[run_start..run_end].encode_utf16().count() as u32;
            utf16_before_pos = run_utf16_end;
            if value == 0 {
                continue;
            }

            let mut start = run_start;
            let mut end = run_end;
            while start < end && text.as_bytes()[start].is_ascii_whitespace() {
                start += 1;
            }
            while end > start && text.as_bytes()[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            if start >= end {
                continue;
            }
            let start_utf16 =
                run_utf16_start + text[run_start..start].encode_utf16().count() as u32;
            let len_utf16 = text[start..end].encode_utf16().count() as u32;
            if len_utf16 == 0 {
                continue;
            }
            tokens.push(Token {
                line: line_no,
                start: start_utf16,
                len: len_utf16,
                type_idx: ((value & 0x1f) - 1) as u8,
                mods: value >> 5,
            });
        }

        if line_end >= text.len() {
            break;
        }
        line_start = line_end + 1;
        line_no += 1;
    }
    tokens
}

/// Keep tokens intersecting an LSP range (`start`/`end` with `line`/`character`),
/// clipping tokens that cross the range boundaries.
pub fn tokens_in_range(tokens: &[Token], range: &Value) -> Vec<Token> {
    let position = |value: &Value| -> Option<(u32, u32)> {
        Some((
            u32::try_from(value.get("line")?.as_u64()?).ok()?,
            u32::try_from(value.get("character")?.as_u64()?).ok()?,
        ))
    };
    let start = range.get("start").and_then(position).unwrap_or((0, 0));
    let end = range
        .get("end")
        .and_then(position)
        .unwrap_or((u32::MAX, u32::MAX));
    tokens
        .iter()
        .filter_map(|token| {
            if token.line < start.0 || token.line > end.0 {
                return None;
            }
            let token_end = token.start.saturating_add(token.len);
            let clipped_start = token
                .start
                .max(if token.line == start.0 { start.1 } else { 0 });
            let clipped_end = token_end.min(if token.line == end.0 { end.1 } else { u32::MAX });
            (clipped_start < clipped_end).then(|| Token {
                start: clipped_start,
                len: clipped_end - clipped_start,
                ..*token
            })
        })
        .collect()
}

/// Encode tokens in LSP's relative `[deltaLine, deltaStart, length, type, modifiers]` form.
/// OpenIDEA receives its keyword alias type instead of standard `keyword` (see
/// [`OPENIDEA_KEYWORD_TYPE`]).
pub fn encode_tokens_for(tokens: &[Token], openidea: bool) -> Vec<u32> {
    let keyword_idx = type_index("keyword");
    let alias_idx = TOKEN_TYPES.len() as u8;
    let mut data = Vec::with_capacity(tokens.len() * 5);
    let mut prev_line = 0u32;
    let mut prev_start = 0u32;
    for token in tokens {
        let delta_line = token.line.saturating_sub(prev_line);
        let delta_start = if delta_line == 0 {
            token.start.saturating_sub(prev_start)
        } else {
            token.start
        };
        let type_idx = if openidea && token.type_idx == keyword_idx {
            alias_idx
        } else {
            token.type_idx
        };
        data.extend_from_slice(&[
            delta_line,
            delta_start,
            token.len,
            u32::from(type_idx),
            u32::from(token.mods),
        ]);
        prev_line = token.line;
        prev_start = token.start;
    }
    data
}

/// The `semanticTokensProvider` capability advertised in `initialize`.
pub fn provider_capability(openidea: bool) -> Value {
    json!({
        "legend": {
            "tokenTypes": token_types(openidea),
            "tokenModifiers": TOKEN_MODIFIERS,
        },
        "full": true,
        "range": true,
    })
}

/// Insert our semantic token capability into an `initialize` response.
pub fn inject_initialize_capability(message: &mut Value, openidea: bool) -> bool {
    let Some(capabilities) = message
        .pointer_mut("/result/capabilities")
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    capabilities.insert(
        "semanticTokensProvider".to_string(),
        provider_capability(openidea),
    );
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_of(name: &str) -> u8 {
        TOKEN_TYPES.iter().position(|t| *t == name).unwrap() as u8
    }

    fn texts(text: &str, tokens: &[Token]) -> Vec<(String, u8, u16)> {
        let lines: Vec<Vec<u16>> = text
            .split('\n')
            .map(|line| {
                let line = line.strip_suffix('\r').unwrap_or(line);
                line.encode_utf16().collect()
            })
            .collect();
        tokens
            .iter()
            .map(|token| {
                let line = &lines[token.line as usize];
                let start = token.start as usize;
                let end = (token.start + token.len) as usize;
                (
                    String::from_utf16(&line[start..end]).unwrap(),
                    token.type_idx,
                    token.mods,
                )
            })
            .collect()
    }

    #[test]
    fn tokenizes_arkts_constructs() {
        let src = "import lazy { Foo } from './Foo';\n// hi\n@Entry\n@Component\nstruct Index {\n  @State message: string = 'Hello';\n  build() {\n    Column() {\n      Text(this.message).fontSize(20).fontColor($r('app.color.primary'))\n    }\n  }\n}\nfunction helper(x: number): number { return x; }\n";
        let tokens = tokenize(src);
        let got = texts(src, &tokens);
        for (text, type_name, mods) in [
            ("import", "keyword", 0),
            ("lazy", "keyword", 0),
            ("// hi", "comment", 0),
            ("@Entry", "decorator", 0),
            ("@Component", "decorator", 0),
            ("@State", "decorator", 0),
            ("struct", "keyword", 0),
            ("Index", "type", 0),
            ("message", "property", 0),
            ("string", "type", MOD_DEFAULT_LIBRARY),
            ("'Hello'", "string", 0),
            ("build", "function", MOD_DECLARATION),
            ("Column", "type", MOD_DEFAULT_LIBRARY),
            ("Text", "type", MOD_DEFAULT_LIBRARY),
            ("fontSize", "method", 0),
            ("20", "number", 0),
            ("$r", "function", MOD_DEFAULT_LIBRARY),
            ("helper", "function", MOD_DECLARATION),
            ("number", "type", MOD_DEFAULT_LIBRARY),
            ("return", "keyword", 0),
        ] {
            assert!(
                got.iter()
                    .any(|(t, ty, m)| t == text && *ty == type_of(type_name) && *m == mods),
                "missing {text:?} as {type_name} ({mods}) in {got:?}"
            );
        }
        // Sorted and non-overlapping.
        assert!(tokens.windows(2).all(
            |pair| (pair[0].line, pair[0].start + pair[0].len) <= (pair[1].line, pair[1].start)
        ));
    }

    #[test]
    fn encodes_lsp_relative_deltas() {
        let tokens = vec![
            Token {
                line: 1,
                start: 2,
                len: 3,
                type_idx: 1,
                mods: 0,
            },
            Token {
                line: 1,
                start: 7,
                len: 2,
                type_idx: 2,
                mods: 4,
            },
            Token {
                line: 3,
                start: 1,
                len: 4,
                type_idx: 3,
                mods: 0,
            },
        ];
        assert_eq!(
            encode_tokens_for(&tokens, false),
            vec![1, 2, 3, 1, 0, 0, 5, 2, 2, 4, 2, 1, 4, 3, 0]
        );
    }

    #[test]
    fn filters_tokens_in_range() {
        let src = "const a = 1;\nconst b = 2;\n";
        let tokens = tokenize(src);
        let range = json!({
            "start": { "line": 1, "character": 0 },
            "end": { "line": 1, "character": 20 },
        });
        let in_range = tokens_in_range(&tokens, &range);
        assert!(!in_range.is_empty());
        assert!(in_range.iter().all(|token| token.line == 1));
        let text: Vec<_> = texts(src, &in_range);
        assert!(text.iter().any(|(t, _, _)| t == "const"));
        assert!(text.iter().any(|(t, _, _)| t == "2"));
    }

    #[test]
    fn injects_semantic_tokens_capability() {
        let mut message = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "capabilities": { "hoverProvider": true } }
        });
        assert!(inject_initialize_capability(&mut message, false));
        let provider = &message["result"]["capabilities"]["semanticTokensProvider"];
        assert_eq!(provider["full"], true);
        assert_eq!(provider["range"], true);
        assert_eq!(provider["legend"]["tokenTypes"], json!(TOKEN_TYPES));
        assert_eq!(provider["legend"]["tokenModifiers"], json!(TOKEN_MODIFIERS));
        assert!(!inject_initialize_capability(
            &mut json!({ "result": {} }),
            false
        ));
    }

    #[test]
    fn openidea_uses_keyword_alias() {
        let src = "struct Index { lazy x: number = 1; }\n";
        let tokens = tokenize(src);
        let keyword_idx = type_of("keyword");
        assert!(tokens
            .iter()
            .any(|t| t.type_idx == keyword_idx && t.line == 0));
        let standard = encode_tokens_for(&tokens, false);
        let openidea = encode_tokens_for(&tokens, true);
        assert!(standard.chunks(5).any(|t| t[3] == u32::from(keyword_idx)));
        assert!(!standard.chunks(5).any(|t| t[3] == TOKEN_TYPES.len() as u32));
        assert!(openidea.chunks(5).any(|t| t[3] == TOKEN_TYPES.len() as u32));
        assert!(!openidea.chunks(5).any(|t| t[3] == u32::from(keyword_idx)));

        let mut message = json!({ "result": { "capabilities": {} } });
        assert!(inject_initialize_capability(&mut message, true));
        let types = message["result"]["capabilities"]["semanticTokensProvider"]["legend"]
            ["tokenTypes"]
            .as_array()
            .unwrap();
        assert_eq!(
            types.last().and_then(Value::as_str),
            Some(OPENIDEA_KEYWORD_TYPE)
        );
        assert!(is_openidea_client(
            &json!({ "clientInfo": { "name": "OpenIDEA" } })
        ));
        assert!(!is_openidea_client(
            &json!({ "clientInfo": { "name": "Visual Studio Code" } })
        ));
    }
}
