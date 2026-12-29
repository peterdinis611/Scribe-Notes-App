//! JSON / YAML / TOML → TipTap outline for in-page insert.
//!
//! Recognized Scribe / TipTap JSON still uses `json_text_to_tiptap`. Arbitrary
//! configs become headings and bullets, similar to the XML outline importer.

use serde_json::{json, Value};

const EMPTY_DOC_JSON: &str = r#"{"type":"doc","content":[{"type":"paragraph"}]}"#;
const MAX_NODES: usize = 800;
const MAX_CHARS: usize = 800_000;

/// Convert JSON text to a document outline (or a code block when parsing fails).
pub fn json_text_to_outline_tiptap(text: &str) -> String {
    let source = clip(text);
    let stripped = strip_jsonc(&source);
    match serde_json::from_str::<Value>(&stripped) {
        Ok(value) => {
            if let Ok(doc) = crate::json_text_to_tiptap(&stripped) {
                return doc;
            }
            finish(json_value_nodes(&value, 1))
        }
        Err(_) => crate::source_code::source_text_to_tiptap(&source, "json"),
    }
}

/// JSON Lines / NDJSON → one outline section per parsed row.
pub fn jsonl_text_to_outline_tiptap(text: &str) -> String {
    let source = clip(text);
    let mut nodes = Vec::new();
    let mut parsed = 0usize;
    for (index, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(value) => {
                parsed += 1;
                nodes.push(heading(&format!("#{}", index + 1), 2));
                nodes.extend(json_value_nodes(&value, 3));
            }
            Err(_) => nodes.push(bullet(trimmed)),
        }
        if nodes.len() >= MAX_NODES {
            nodes.push(paragraph("…"));
            break;
        }
    }
    if parsed == 0 {
        return crate::source_code::source_text_to_tiptap(&source, "json");
    }
    finish(nodes)
}

/// Lightweight YAML outline: keys become headings, lists become bullets.
pub fn yaml_text_to_outline_tiptap(text: &str) -> String {
    let source = clip(text);
    let mut nodes = Vec::new();
    for raw in source.lines() {
        if nodes.len() >= MAX_NODES {
            nodes.push(paragraph("…"));
            break;
        }
        let line = strip_yaml_comment(raw).trim_end();
        if line.trim().is_empty() || line.trim() == "---" || line.trim() == "..." {
            continue;
        }
        let indent = line.chars().take_while(|ch| *ch == ' ').count();
        let level = ((indent / 2) + 1).clamp(1, 6) as i64;
        let trimmed = line.trim();
        if let Some(item) = trimmed.strip_prefix("- ") {
            nodes.push(bullet(item.trim()));
            continue;
        }
        if trimmed == "-" {
            continue;
        }
        if let Some((key, value)) = split_key_value(trimmed, ':') {
            if value.is_empty() {
                nodes.push(heading(key, level));
            } else {
                nodes.push(bullet(&format!("{key}: {value}")));
            }
            continue;
        }
        nodes.push(paragraph(trimmed));
    }
    if nodes.is_empty() {
        return crate::source_code::source_text_to_tiptap(&source, "yaml");
    }
    finish(nodes)
}

/// Lightweight TOML outline: tables become headings, keys become bullets.
pub fn toml_text_to_outline_tiptap(text: &str) -> String {
    let source = clip(text);
    let mut nodes = Vec::new();
    for raw in source.lines() {
        if nodes.len() >= MAX_NODES {
            nodes.push(paragraph("…"));
            break;
        }
        let line = strip_toml_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix("[[").and_then(|rest| rest.strip_suffix("]]")) {
            nodes.push(heading(name.trim(), 3));
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            nodes.push(heading(name.trim(), 2));
            continue;
        }
        if let Some((key, value)) = split_key_value(line, '=') {
            nodes.push(bullet(&format!("{key}: {value}")));
            continue;
        }
        nodes.push(paragraph(line));
    }
    if nodes.is_empty() {
        return crate::source_code::source_text_to_tiptap(&source, "toml");
    }
    finish(nodes)
}

pub fn text_was_clipped(text: &str) -> bool {
    text.len() > MAX_CHARS
}

fn clip(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.len() > MAX_CHARS {
        format!("{}\n…", &normalized[..MAX_CHARS])
    } else {
        normalized
    }
}

fn json_value_nodes(value: &Value, level: i64) -> Vec<Value> {
    match value {
        Value::Object(map) => {
            let mut nodes = Vec::new();
            for (key, child) in map {
                if nodes.len() >= MAX_NODES {
                    nodes.push(paragraph("…"));
                    break;
                }
                match child {
                    Value::Object(_) | Value::Array(_) => {
                        nodes.push(heading(key, level.clamp(1, 6)));
                        nodes.extend(json_value_nodes(child, (level + 1).min(6)));
                    }
                    _ => nodes.push(bullet(&format!("{key}: {}", scalar(child)))),
                }
            }
            nodes
        }
        Value::Array(items) => {
            let mut nodes = Vec::new();
            for (index, child) in items.iter().enumerate() {
                if nodes.len() >= MAX_NODES {
                    nodes.push(paragraph("…"));
                    break;
                }
                match child {
                    Value::Object(_) | Value::Array(_) => {
                        let title = object_label(child).unwrap_or_else(|| format!("{}", index + 1));
                        nodes.push(heading(&title, level.clamp(1, 6)));
                        nodes.extend(json_value_nodes(child, (level + 1).min(6)));
                    }
                    _ => nodes.push(bullet(&scalar(child))),
                }
            }
            nodes
        }
        other => vec![paragraph(&scalar(other))],
    }
}

fn object_label(value: &Value) -> Option<String> {
    let map = value.as_object()?;
    for key in ["title", "name", "id", "key"] {
        if let Some(label) = map.get(key).and_then(Value::as_str) {
            let trimmed = label.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn split_key_value(line: &str, sep: char) -> Option<(&str, &str)> {
    let index = line.find(sep)?;
    let key = line[..index].trim();
    if key.is_empty() {
        return None;
    }
    Some((key, line[index + sep.len_utf8()..].trim().trim_matches('"')))
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    for (index, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double => return line[..index].trim_end(),
            _ => {}
        }
    }
    line
}

fn strip_toml_comment(line: &str) -> &str {
    strip_yaml_comment(line)
}

fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    let mut in_string = false;
    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            out.push(ch);
            if ch == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

fn heading(text: &str, level: i64) -> Value {
    json!({
        "type": "heading",
        "attrs": { "level": level.clamp(1, 6) },
        "content": [{ "type": "text", "text": text }],
    })
}

fn bullet(text: &str) -> Value {
    json!({
        "type": "bulletList",
        "content": [{
            "type": "listItem",
            "content": [{
                "type": "paragraph",
                "content": [{ "type": "text", "text": text }],
            }],
        }],
    })
}

fn paragraph(text: &str) -> Value {
    json!({
        "type": "paragraph",
        "content": [{ "type": "text", "text": text }],
    })
}

fn finish(nodes: Vec<Value>) -> String {
    let content = if nodes.is_empty() {
        vec![json!({ "type": "paragraph" })]
    } else {
        nodes
    };
    serde_json::to_string(&json!({ "type": "doc", "content": content }))
        .unwrap_or_else(|_| EMPTY_DOC_JSON.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_object_becomes_outline() {
        let json = json_text_to_outline_tiptap(r#"{"apiVersion":1,"meta":{"name":"scribe"}}"#);
        assert!(json.contains("apiVersion"));
        assert!(json.contains("meta"));
        assert!(json.contains("scribe"));
        assert!(!json.contains("codeBlock"));
    }

    #[test]
    fn structured_json_stays_document() {
        let json = json_text_to_outline_tiptap(
            r#"{"title":"Note","blocks":[{"type":"heading","level":1,"text":"Hi"}]}"#,
        );
        assert!(json.contains("heading"));
        assert!(json.contains("Hi"));
    }

    #[test]
    fn yaml_and_toml_become_outline() {
        let yaml = yaml_text_to_outline_tiptap("name: Scribe\nserver:\n  port: 8787\n");
        assert!(yaml.contains("name: Scribe") || yaml.contains("name"));
        assert!(yaml.contains("server"));
        assert!(yaml.contains("port"));

        let toml = toml_text_to_outline_tiptap("[package]\nname = \"scribe\"\n");
        assert!(toml.contains("package"));
        assert!(toml.contains("name"));
    }
}
