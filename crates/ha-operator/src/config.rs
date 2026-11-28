//! Load HA connection settings from repo `.env` + process environment.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Config {
    pub repo_root: PathBuf,
    pub ha_url: String,
    pub ha_token: String,
    #[allow(dead_code)]
    pub ha_ssh_host: Option<String>,
    pub ha_ssh_user: Option<String>,
    pub ha_ssh_port: Option<u16>,
    pub ha_ssh_key: Option<PathBuf>,
    pub ha_config_mirror: Option<PathBuf>,
    /// DEST gate: true only when `HA_ALLOW_DESTRUCTIVE=1` (or truthy equivalent).
    /// Destructive ops also require explicit `--confirm` / MCP `confirm: true`.
    pub allow_destructive: bool,
}

impl Config {
    pub fn load() -> Result<Self> {
        let repo_root = discover_repo_root()?;
        let env_path = repo_root.join(".env");
        if env_path.is_file() {
            // Simple KEY=VALUE loader — no escape interpretation (Windows paths).
            load_dotenv_simple(&env_path)?;
        }

        let ha_url = std::env::var("HA_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:8123".into())
            .trim_end_matches('/')
            .to_string();

        let ha_token = std::env::var("HA_TOKEN").unwrap_or_default();

        Ok(Self {
            repo_root,
            ha_url,
            ha_token,
            ha_ssh_host: std::env::var("HA_SSH_HOST").ok().filter(|s| !s.is_empty()),
            ha_ssh_user: std::env::var("HA_SSH_USER").ok().filter(|s| !s.is_empty()),
            ha_ssh_port: std::env::var("HA_SSH_PORT")
                .ok()
                .and_then(|p| p.parse().ok()),
            ha_ssh_key: std::env::var("HA_SSH_KEY").ok().map(PathBuf::from),
            ha_config_mirror: std::env::var("HA_CONFIG_MIRROR").ok().map(PathBuf::from),
            allow_destructive: env_flag_truthy("HA_ALLOW_DESTRUCTIVE"),
        })
    }

    pub fn require_token(&self) -> Result<&str> {
        if self.ha_token.is_empty() {
            bail!(
                "HA_TOKEN missing — set it in .env (Profile → Security → Long-lived access tokens)"
            );
        }
        Ok(&self.ha_token)
    }

    pub fn mirror_dir(&self) -> PathBuf {
        self.ha_config_mirror
            .clone()
            .unwrap_or_else(|| self.repo_root.join("ha-config-mirror"))
    }
}

/// True for `1`, `true`, `yes`, `on` (case-insensitive).
fn env_flag_truthy(key: &str) -> bool {
    match std::env::var(key) {
        Ok(v) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        Err(_) => false,
    }
}

/// Parse `.env` without escape processing so `C:\Users\...` works.
fn load_dotenv_simple(path: &Path) -> Result<()> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        let mut val = val.trim().to_string();
        if (val.starts_with('"') && val.ends_with('"')) || (val.starts_with('\'') && val.ends_with('\''))
        {
            val = val[1..val.len() - 1].to_string();
        }
        // Do not override process env already set by the operator/shell.
        if std::env::var_os(key).is_none() {
            std::env::set_var(key, val);
        }
    }
    Ok(())
}

fn discover_repo_root() -> Result<PathBuf> {
    // Explicit override for MCP / agent launches (cwd may not be the repo).
    if let Some(root) = std::env::var_os("HA_OPERATOR_ROOT")
        .or_else(|| std::env::var_os("CURSOR_HA_ROOT"))
        .or_else(|| std::env::var_os("HA_REPO_ROOT"))
    {
        let p = PathBuf::from(root);
        if p.is_dir() {
            return Ok(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = find_root_with_env(exe.parent()) {
            return Ok(root);
        }
    }
    let cwd = std::env::current_dir().context("current_dir")?;
    if let Some(root) = find_root_with_env(Some(cwd.as_path())) {
        return Ok(root);
    }
    Ok(cwd)
}

fn find_root_with_env(start: Option<&Path>) -> Option<PathBuf> {
    let mut cur = start?.to_path_buf();
    for _ in 0..8 {
        if cur.join("crates").is_dir()
            || cur.join(".env.example").is_file()
            || cur.join("AGENTS.md").is_file()
        {
            return Some(cur);
        }
        if !cur.pop() {
            break;
        }
    }
    None
}
