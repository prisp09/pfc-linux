// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Priyanshu Patel
//! VS Code's settings.json is JSONC: comments and trailing commas are allowed. We read it by
//! stripping those, and change it by editing only the one top-level key we own, so the user's
//! comments and formatting elsewhere stay exactly as they were.

use serde_json::{Map, Value};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Str,
    Comment,
    Ch,
}

#[derive(Clone, Copy, Debug)]
struct Tok {
    kind: Kind,
    s: usize,
    e: usize,
}

/// Strings, comments and single characters, skipping whitespace.
fn scan(text: &str) -> Vec<Tok> {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let c = b[i];
        if c == b'"' {
            let mut j = i + 1;
            while j < n && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let e = (j + 1).min(n);
            out.push(Tok { kind: Kind::Str, s: i, e });
            i = e;
        } else if b[i..].starts_with(b"//") {
            let j = text[i..].find('\n').map(|x| i + x).unwrap_or(n);
            out.push(Tok { kind: Kind::Comment, s: i, e: j });
            i = j;
        } else if b[i..].starts_with(b"/*") {
            let j = text[i + 2..].find("*/").map(|x| i + 2 + x + 2).unwrap_or(n);
            out.push(Tok { kind: Kind::Comment, s: i, e: j });
            i = j;
        } else if c.is_ascii_whitespace() {
            i += 1;
        } else {
            // one character (may be multi-byte UTF-8 outside strings, e.g. a BOM)
            let len = text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            out.push(Tok { kind: Kind::Ch, s: i, e: i + len });
            i += len;
        }
    }
    out
}

fn ch(text: &str, t: &Tok) -> u8 {
    text.as_bytes()[t.s]
}

/// JSONC -> plain JSON text (drop comments and trailing commas).
pub fn strip(text: &str) -> String {
    let toks = scan(text);
    let mut drop = vec![false; toks.len()];
    for (k, t) in toks.iter().enumerate() {
        if t.kind == Kind::Comment {
            drop[k] = true;
        } else if t.kind == Kind::Ch && ch(text, t) == b',' {
            let next = toks[k + 1..].iter().find(|x| x.kind != Kind::Comment);
            if let Some(nx) = next {
                if nx.kind == Kind::Ch && matches!(ch(text, nx), b'}' | b']') {
                    drop[k] = true;
                }
            }
        }
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (k, t) in toks.iter().enumerate() {
        if drop[k] {
            out.push_str(&text[last..t.s]);
            out.push(' ');
            last = t.e;
        }
    }
    out.push_str(&text[last..]);
    out
}

pub fn parse(text: &str) -> Result<Map<String, Value>, String> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(&strip(text)) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err("settings.json isn't an object".into()),
        Err(e) => Err(format!("settings.json couldn't be read: {e}")),
    }
}

/// key -> (key_start, value_start, value_end) for the top-level object, plus the closing brace.
fn top_level_entries(text: &str) -> (Vec<(String, usize, usize, usize)>, Option<usize>) {
    let toks = scan(text);
    let mut entries = Vec::new();
    let mut depth: i32 = 0;
    let mut close = None;
    let mut k = 0;
    while k < toks.len() {
        let t = toks[k];
        if t.kind == Kind::Ch && matches!(ch(text, &t), b'{' | b'[') {
            depth += 1;
        } else if t.kind == Kind::Ch && matches!(ch(text, &t), b'}' | b']') {
            depth -= 1;
            if depth == 0 {
                close = Some(t.s);
            }
        } else if t.kind == Kind::Str && depth == 1 {
            let nxt = toks[k + 1..].iter().position(|x| x.kind != Kind::Comment).map(|p| k + 1 + p);
            if let Some(ni) = nxt {
                if toks[ni].kind == Kind::Ch && ch(text, &toks[ni]) == b':' {
                    let key: String = serde_json::from_str(&text[t.s..t.e]).unwrap_or_default();
                    let mut vi = ni + 1;
                    while vi < toks.len() && toks[vi].kind == Kind::Comment {
                        vi += 1;
                    }
                    let vstart = if vi < toks.len() { toks[vi].s } else { toks[ni].e };
                    let (mut d, mut vend, mut m) = (0i32, vstart, vi);
                    while m < toks.len() {
                        let tm = toks[m];
                        if tm.kind == Kind::Ch {
                            match ch(text, &tm) {
                                b'{' | b'[' => d += 1,
                                b'}' | b']' => {
                                    if d == 0 {
                                        break;
                                    }
                                    d -= 1;
                                }
                                b',' if d == 0 => break,
                                _ => {}
                            }
                        }
                        if tm.kind != Kind::Comment {
                            vend = tm.e;
                        }
                        m += 1;
                    }
                    entries.push((key, t.s, vstart, vend));
                    k = m;
                    continue;
                }
            }
        }
        k += 1;
    }
    (entries, close)
}

fn pretty(v: &Value) -> String {
    // 4-space indent, continued lines indented one level (they sit inside the top object)
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(v, &mut ser).expect("json");
    String::from_utf8(buf).expect("utf8").replace('\n', "\n    ")
}

/// Set (or with None, remove) a top-level key, keeping comments and formatting elsewhere.
pub fn set(text: &str, key: &str, value: Option<&Value>) -> Result<String, String> {
    let text = if text.trim().is_empty() { "{\n}\n" } else { text };
    let (entries, close) = top_level_entries(text);
    let close = close.ok_or("settings.json isn't a JSON object")?;
    if let Some((_, ks, vs, ve)) = entries.iter().find(|e| e.0 == key) {
        return Ok(match value {
            None => remove_entry(text, *ks, *ve),
            Some(v) => format!("{}{}{}", &text[..*vs], pretty(v), &text[*ve..]),
        });
    }
    let Some(v) = value else { return Ok(text.to_string()) };
    let prev = scan(text).into_iter().rev().find(|t| t.s < close && t.kind != Kind::Comment);
    let head = text[..close].trim_end();
    let needs_comma = prev.is_some_and(|p| !(p.kind == Kind::Ch && matches!(ch(text, &p), b'{' | b',')));
    Ok(format!(
        "{head}{}\n    {}: {}\n{}",
        if needs_comma { "," } else { "" },
        Value::String(key.into()),
        pretty(v),
        &text[close..]
    ))
}

/// Length of `[ \t]*\r?\n?` at the start of s.
fn trailing_ws(s: &str) -> usize {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    if i < b.len() && b[i] == b'\r' {
        i += 1;
    }
    if i < b.len() && b[i] == b'\n' {
        i += 1;
    }
    i
}

/// Remove a top-level "key": value (from ks to ve) and one neighbouring comma.
fn remove_entry(text: &str, ks: usize, ve: usize) -> String {
    let toks: Vec<Tok> = scan(text).into_iter().filter(|t| t.kind != Kind::Comment).collect();
    let line_start = text[..ks].rfind('\n').map(|x| x + 1).unwrap_or(0);
    let start = if text[line_start..ks].trim().is_empty() { line_start } else { ks };
    if let Some(after) = toks.iter().find(|t| t.s >= ve) {
        if after.kind == Kind::Ch && ch(text, after) == b',' {
            let end = after.e;
            return format!("{}{}", &text[..start], &text[end + trailing_ws(&text[end..])..]);
        }
    }
    if let Some(before) = toks.iter().rev().find(|t| t.e <= ks) {
        if before.kind == Kind::Ch && ch(text, before) == b',' {
            return format!("{}{}", &text[..before.s], &text[ve..]);
        }
    }
    format!("{}{}", &text[..start], &text[ve + trailing_ws(&text[ve..])..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SAMPLE: &str = r#"// my settings
{
    "editor.fontSize": 14, // comfy
    "http.proxy": "http://example.com//not-a-comment",
    "files.exclude": { "**/.git": true, },
}
"#;

    #[test]
    fn parses_comments_and_trailing_commas() {
        let m = parse(SAMPLE).unwrap();
        assert_eq!(m["editor.fontSize"], 14);
        assert_eq!(m["http.proxy"], "http://example.com//not-a-comment");
    }

    #[test]
    fn adds_replaces_and_removes() {
        let t = set(SAMPLE, "a.b", Some(&json!([{"name": "X", "value": "1"}]))).unwrap();
        assert!(t.contains("// comfy"));
        assert_eq!(parse(&t).unwrap()["a.b"][0]["value"], "1");
        let t2 = set(&t, "a.b", Some(&json!(5))).unwrap();
        assert_eq!(parse(&t2).unwrap()["a.b"], 5);
        let t3 = set(&t2, "a.b", None).unwrap();
        let m = parse(&t3).unwrap();
        assert!(!m.contains_key("a.b"));
        assert_eq!(m["editor.fontSize"], 14);
        assert!(t3.contains("// comfy"));
        let t4 = set(&t3, "editor.fontSize", None).unwrap();
        assert!(!parse(&t4).unwrap().contains_key("editor.fontSize"));
    }

    #[test]
    fn empty_file() {
        let t = set("", "k", Some(&json!(1))).unwrap();
        assert_eq!(parse(&t).unwrap()["k"], 1);
        assert!(parse("").unwrap().is_empty());
        assert!(parse("[1]").is_err());
    }
}
