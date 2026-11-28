//! JSON CLI/MCP arguments: inline, `@path`, `-` (stdin), or an explicit file path.
//!
//! PowerShell treats unquoted `@name` as splatting. Prefer `--*-file PATH` on
//! Windows, or quote the at-form: `--fields '@payload.json'`.

use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

/// Parse a JSON value from an argument.
///
/// - `@path` reads that file
/// - `-` reads stdin
/// - otherwise parses the string as JSON
pub fn parse_json(s: &str) -> Result<Value> {
    let raw = load_raw(s)?;
    serde_json::from_str(raw.trim()).with_context(|| match json_source(s) {
        JsonSource::File(p) => format!("parsing JSON from file {p}"),
        JsonSource::Stdin => "parsing JSON from stdin".into(),
        JsonSource::Inline => "parsing JSON".into(),
    })
}

pub fn parse_json_opt(s: Option<&str>) -> Result<Option<Value>> {
    match s {
        None => Ok(None),
        Some(raw) => Ok(Some(parse_json(raw)?)),
    }
}

/// Empty / omitted → `{}`. Used by MCP object-string fields.
pub fn parse_obj(raw: Option<&str>) -> Result<Value> {
    match raw {
        None | Some("") => Ok(serde_json::json!({})),
        Some(s) => parse_json(s),
    }
}

/// `--json` plus optional `--json-file`. File wins when the inline value is
/// empty or the default `{}`. Both a non-default inline and a file is an error.
pub fn parse_json_arg(inline: &str, file: Option<&Path>) -> Result<Value> {
    match file {
        Some(p) if is_default_inline(inline) => parse_json_file(p),
        Some(_) => bail!("pass JSON inline or --*-file, not both"),
        None => parse_json(inline),
    }
}

pub fn parse_json_opt_arg(inline: Option<&str>, file: Option<&Path>) -> Result<Option<Value>> {
    match (inline, file) {
        (None, None) => Ok(None),
        (Some(s), None) => Ok(Some(parse_json(s)?)),
        (None, Some(p)) => Ok(Some(parse_json_file(p)?)),
        (Some(s), Some(p)) if is_default_inline(s) => Ok(Some(parse_json_file(p)?)),
        (Some(_), Some(_)) => bail!("pass JSON inline or --*-file, not both"),
    }
}

pub fn parse_json_file(path: &Path) -> Result<Value> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("reading JSON file {}", path.display()))?;
    serde_json::from_str(raw.trim())
        .with_context(|| format!("parsing JSON from {}", path.display()))
}

/// Pretty JSON that stays ASCII so Windows cp1252 consoles do not panic.
pub fn to_ascii_pretty(v: &Value) -> Result<String> {
    let pretty = serde_json::to_string_pretty(v)?;
    Ok(escape_non_ascii_json(&pretty))
}

fn is_default_inline(s: &str) -> bool {
    let t = s.trim();
    t.is_empty() || t == "{}"
}

enum JsonSource<'a> {
    File(&'a str),
    Stdin,
    Inline,
}

fn json_source(s: &str) -> JsonSource<'_> {
    if s == "-" {
        JsonSource::Stdin
    } else if let Some(path) = s.strip_prefix('@') {
        JsonSource::File(path)
    } else {
        JsonSource::Inline
    }
}

fn load_raw(s: &str) -> Result<String> {
    match json_source(s) {
        JsonSource::Stdin => {
            let mut buf = String::new();
            io::stdin()
                .read_to_string(&mut buf)
                .context("reading JSON from stdin")?;
            Ok(buf)
        }
        JsonSource::File(path) => {
            if path.is_empty() {
                bail!("@file path is empty");
            }
            fs::read_to_string(path).with_context(|| format!("reading JSON file {path}"))
        }
        JsonSource::Inline => Ok(s.to_string()),
    }
}

fn escape_non_ascii_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch == '\n' || ch == '\r' || ch == '\t' || (ch.is_ascii() && !ch.is_ascii_control()) {
            out.push(ch);
        } else {
            let code = ch as u32;
            if code <= 0xFFFF {
                out.push_str(&format!("\\u{code:04x}"));
            } else {
                let n = code - 0x10000;
                let hi = 0xD800 + (n >> 10);
                let lo = 0xDC00 + (n & 0x3FF);
                out.push_str(&format!("\\u{hi:04x}\\u{lo:04x}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    #[test]
    fn inline_object() {
        let v = parse_json(r#"{"entity_id":"script.x"}"#).unwrap();
        assert_eq!(v["entity_id"], "script.x");
    }

    #[test]
    fn at_file() {
        let dir = std::env::temp_dir();
        let path = dir.join("ha-operator-json-arg-test.json");
        let mut f = std::fs::File::create(&path).unwrap();
        write!(f, "{{\"ok\":true}}\n").unwrap();
        drop(f);
        let arg = format!("@{}", path.display());
        let v = parse_json(&arg).unwrap();
        assert_eq!(v["ok"], true);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn file_flag_wins_over_default_inline() {
        let dir = std::env::temp_dir();
        let path = dir.join("ha-operator-json-arg-fileflag.json");
        std::fs::write(&path, r#"{"from":"file"}"#).unwrap();
        let v = parse_json_arg("{}", Some(&path)).unwrap();
        assert_eq!(v["from"], "file");
        let err = parse_json_arg(r#"{"from":"inline"}"#, Some(&path)).unwrap_err();
        assert!(err.to_string().contains("not both"), "{err}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn empty_at_rejected() {
        let err = parse_json("@").unwrap_err();
        assert!(err.to_string().contains("empty"), "{err}");
    }

    #[test]
    fn ascii_pretty_escapes_unicode() {
        let s = to_ascii_pretty(&json!({"name": "café"})).unwrap();
        assert!(s.contains("\\u00e9"), "{s}");
        assert!(!s.contains('é'), "{s}");
    }

    #[test]
    fn parse_obj_empty_is_object() {
        assert_eq!(parse_obj(None).unwrap(), json!({}));
        assert_eq!(parse_obj(Some("")).unwrap(), json!({}));
    }
}
