//! Destructive-op gating, path sanity, and secret redaction.
//!
//! Shared authorization and redaction helpers for CLI and MCP operations.

#![allow(dead_code)]

use crate::config::Config;
use anyhow::{bail, Result};
use std::path::{Component, Path};

/// Refuse DEST ops unless BOTH `HA_ALLOW_DESTRUCTIVE=1` (via [`Config::allow_destructive`])
/// and an explicit `confirm: true` / `--confirm` are set.
pub fn require_destructive(cfg: &Config, confirm: bool) -> Result<()> {
    if !cfg.allow_destructive {
        bail!(
            "destructive operation refused: set HA_ALLOW_DESTRUCTIVE=1 in the environment \
             (and confirm with --confirm / confirm: true)"
        );
    }
    if !confirm {
        bail!(
            "destructive operation refused: pass --confirm (CLI) or confirm: true (MCP); \
             HA_ALLOW_DESTRUCTIVE alone is not enough"
        );
    }
    Ok(())
}

/// Reject path traversal and absolute paths for relative `/config` ops.
///
/// Allowed: empty, `.`, and relative segments without `..`.
pub fn assert_safe_rel_path(rel: &str) -> Result<()> {
    let trimmed = rel.trim();
    if trimmed.is_empty() || trimmed == "." {
        return Ok(());
    }

    let path = Path::new(trimmed);
    if path.is_absolute() {
        bail!("path must be relative to /config, not absolute: {trimmed}");
    }

    // Windows drive / UNC style absolute paths may not report as is_absolute on all Rust builds.
    if trimmed.contains(':') {
        bail!("path must not contain drive/UNC prefixes: {trimmed}");
    }

    for component in path.components() {
        match component {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir => {
                bail!("path must not contain '..': {trimmed}");
            }
            Component::RootDir | Component::Prefix(_) => {
                bail!("path must be relative to /config: {trimmed}");
            }
        }
    }

    if trimmed.contains('\0') {
        bail!("path must not contain NUL");
    }

    Ok(())
}

/// Redact common secret substrings for logs / agent-facing errors.
pub fn redact_secrets(text: &str) -> String {
    let mut out = text.to_string();
    // Bearer tokens and long hex/base64-ish blobs after common prefixes.
    for needle in [
        "Bearer ",
        "HA_TOKEN=",
        "access_token=",
        "Authorization: ",
    ] {
        if let Some(idx) = out.find(needle) {
            let start = idx + needle.len();
            let end = out[start..]
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
                .map(|i| start + i)
                .unwrap_or(out.len());
            if end > start {
                out.replace_range(start..end, "***");
            }
        }
    }
    out
}

/// Redact a token value when it appears verbatim in `text`.
pub fn redact_token(text: &str, token: &str) -> String {
    if token.is_empty() {
        return text.to_string();
    }
    text.replace(token, "***")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::path::PathBuf;

    fn cfg(allow: bool) -> Config {
        Config {
            repo_root: PathBuf::from("."),
            ha_url: "http://127.0.0.1:8123".into(),
            ha_token: String::new(),
            ha_ssh_host: None,
            ha_ssh_user: None,
            ha_ssh_port: None,
            ha_ssh_key: None,
            ha_config_mirror: None,
            allow_destructive: allow,
        }
    }

    #[test]
    fn dest_refuses_without_env_flag() {
        let err = require_destructive(&cfg(false), true).unwrap_err();
        assert!(
            err.to_string().contains("HA_ALLOW_DESTRUCTIVE"),
            "{err}"
        );
    }

    #[test]
    fn dest_refuses_without_confirm() {
        let err = require_destructive(&cfg(true), false).unwrap_err();
        assert!(err.to_string().contains("confirm"), "{err}");
    }

    #[test]
    fn dest_allows_when_both_set() {
        require_destructive(&cfg(true), true).unwrap();
    }

    #[test]
    fn safe_rel_path_blocks_traversal() {
        assert!(assert_safe_rel_path("..").is_err());
        assert!(assert_safe_rel_path("foo/../bar").is_err());
        assert!(assert_safe_rel_path("/etc/passwd").is_err());
        assert!(assert_safe_rel_path("custom_components/foo").is_ok());
        assert!(assert_safe_rel_path(".").is_ok());
    }
}
