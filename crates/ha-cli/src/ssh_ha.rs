//! Allowlisted Supervisor `ha` CLI over SSH (Track SSH — G10a, G25–G28).
//!
//! Cipher / BatchMode patterns match [`crate::sync`] (duplicated; do not couple).
//! DEST ops require [`crate::safety::require_destructive`].

#![allow(dead_code)]

use crate::config::Config;
use crate::safety::{redact_secrets, require_destructive};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::process::Command;

/// Track marker for capability discovery / future wiring.
pub const TRACK: &str = "ssh";

// --- Read-only ----------------------------------------------------------------

/// `ha core info --raw-json`
pub fn core_info(cfg: &Config, ssh_host: &str) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["core", "info"], false, false)
}

/// `ha core logs` (text wrapped as JSON; optional line count).
pub fn core_logs(cfg: &Config, ssh_host: &str, lines: Option<u32>) -> Result<Value> {
    let mut args = vec!["core".into(), "logs".into()];
    if let Some(n) = lines {
        args.push("-n".into());
        args.push(n.to_string());
    }
    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
    run_ha_text(cfg, ssh_host, &args_ref, false, false)
}

/// `ha core check --raw-json`
pub fn core_check(cfg: &Config, ssh_host: &str) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["core", "check"], false, false)
}

/// `ha host info --raw-json`
pub fn host_info(cfg: &Config, ssh_host: &str) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["host", "info"], false, false)
}

/// `ha addons list --raw-json`
pub fn addons_list(cfg: &Config, ssh_host: &str) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["addons", "list"], false, false)
}

/// `ha addons info <slug> --raw-json`
pub fn addons_info(cfg: &Config, ssh_host: &str, slug: &str) -> Result<Value> {
    assert_safe_slug(slug)?;
    run_ha_json(cfg, ssh_host, &["addons", "info", slug], false, false)
}

/// `ha backups list --raw-json`
pub fn backups_list(cfg: &Config, ssh_host: &str) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["backups", "list"], false, false)
}

// --- Destructive (DEST) -------------------------------------------------------

/// `ha core restart --raw-json`
pub fn core_restart(cfg: &Config, ssh_host: &str, confirm: bool) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["core", "restart"], true, confirm)
}

/// `ha core update --raw-json`
pub fn core_update(cfg: &Config, ssh_host: &str, confirm: bool) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["core", "update"], true, confirm)
}

/// `ha backups new --raw-json` (optional name).
pub fn backups_new(
    cfg: &Config,
    ssh_host: &str,
    name: Option<&str>,
    confirm: bool,
) -> Result<Value> {
    let mut args = vec!["backups".to_string(), "new".to_string()];
    if let Some(n) = name {
        assert_safe_name(n)?;
        args.push("--name".into());
        args.push(n.to_string());
    }
    let args_ref: Vec<&str> = args.iter().map(String::as_str).collect();
    run_ha_json(cfg, ssh_host, &args_ref, true, confirm)
}

/// `ha backups restore <slug> --raw-json`
pub fn backups_restore(cfg: &Config, ssh_host: &str, slug: &str, confirm: bool) -> Result<Value> {
    assert_safe_slug(slug)?;
    run_ha_json(cfg, ssh_host, &["backups", "restore", slug], true, confirm)
}

/// `ha addons start <slug> --raw-json`
pub fn addons_start(cfg: &Config, ssh_host: &str, slug: &str, confirm: bool) -> Result<Value> {
    addon_lifecycle(cfg, ssh_host, "start", slug, confirm)
}

/// `ha addons stop <slug> --raw-json`
pub fn addons_stop(cfg: &Config, ssh_host: &str, slug: &str, confirm: bool) -> Result<Value> {
    addon_lifecycle(cfg, ssh_host, "stop", slug, confirm)
}

/// `ha addons restart <slug> --raw-json`
pub fn addons_restart(cfg: &Config, ssh_host: &str, slug: &str, confirm: bool) -> Result<Value> {
    addon_lifecycle(cfg, ssh_host, "restart", slug, confirm)
}

/// `ha addons update <slug> --raw-json`
pub fn addons_update(cfg: &Config, ssh_host: &str, slug: &str, confirm: bool) -> Result<Value> {
    addon_lifecycle(cfg, ssh_host, "update", slug, confirm)
}

/// `ha addons install <slug> --raw-json`
pub fn addons_install(cfg: &Config, ssh_host: &str, slug: &str, confirm: bool) -> Result<Value> {
    addon_lifecycle(cfg, ssh_host, "install", slug, confirm)
}

/// `ha addons uninstall <slug> --raw-json`
pub fn addons_uninstall(cfg: &Config, ssh_host: &str, slug: &str, confirm: bool) -> Result<Value> {
    addon_lifecycle(cfg, ssh_host, "uninstall", slug, confirm)
}

/// `ha host reboot --raw-json`
pub fn host_reboot(cfg: &Config, ssh_host: &str, confirm: bool) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["host", "reboot"], true, confirm)
}

/// `ha os update --raw-json`
pub fn os_update(cfg: &Config, ssh_host: &str, confirm: bool) -> Result<Value> {
    run_ha_json(cfg, ssh_host, &["os", "update"], true, confirm)
}

fn addon_lifecycle(
    cfg: &Config,
    ssh_host: &str,
    action: &str,
    slug: &str,
    confirm: bool,
) -> Result<Value> {
    assert_safe_slug(slug)?;
    match action {
        "start" | "stop" | "restart" | "update" | "install" | "uninstall" => {}
        other => bail!("ssh_ha: unknown addon action '{other}'"),
    }
    run_ha_json(cfg, ssh_host, &["addons", action, slug], true, confirm)
}

// --- Internals ----------------------------------------------------------------

fn run_ha_json(
    cfg: &Config,
    ssh_host: &str,
    ha_args: &[&str],
    destructive: bool,
    confirm: bool,
) -> Result<Value> {
    if destructive {
        require_destructive(cfg, confirm)?;
    }
    assert_allowlisted(ha_args, destructive)?;

    let mut remote = Vec::with_capacity(ha_args.len() + 2);
    remote.push("ha");
    remote.extend_from_slice(ha_args);
    remote.push("--raw-json");

    let (stdout, stderr, status) = ssh_ha_output(cfg, ssh_host, &remote)?;
    if !status {
        bail!(
            "ssh ha {} failed: {}",
            ha_args.join(" "),
            redact_secrets(&stderr)
        );
    }

    parse_json_or_wrap(&stdout, &stderr)
}

fn run_ha_text(
    cfg: &Config,
    ssh_host: &str,
    ha_args: &[&str],
    destructive: bool,
    confirm: bool,
) -> Result<Value> {
    if destructive {
        require_destructive(cfg, confirm)?;
    }
    assert_allowlisted(ha_args, destructive)?;

    let mut remote = Vec::with_capacity(ha_args.len() + 1);
    remote.push("ha");
    remote.extend_from_slice(ha_args);

    let (stdout, stderr, status) = ssh_ha_output(cfg, ssh_host, &remote)?;
    if !status {
        bail!(
            "ssh ha {} failed: {}",
            ha_args.join(" "),
            redact_secrets(&stderr)
        );
    }

    Ok(json!({
        "ok": true,
        "command": ha_args,
        "stdout": stdout,
        "stderr": stderr,
    }))
}

fn parse_json_or_wrap(stdout: &str, stderr: &str) -> Result<Value> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Ok(json!({
            "ok": true,
            "data": {},
            "stderr": stderr,
        }));
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(v) => Ok(v),
        Err(_) => Ok(json!({
            "ok": true,
            "raw": trimmed,
            "stderr": stderr,
        })),
    }
}

fn ssh_ha_output(
    cfg: &Config,
    ssh_host: &str,
    remote_argv: &[&str],
) -> Result<(String, String, bool)> {
    let remote = remote_argv.join(" ");
    let output = ssh_cmd(cfg, ssh_host)?
        .arg(&remote)
        .output()
        .with_context(|| format!("running ssh {ssh_host}: {remote}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    Ok((stdout, stderr, output.status.success()))
}

/// Same SSH options as sync.rs (`BatchMode`, GCM ciphers, ETM MACs).
fn ssh_cmd(cfg: &Config, ssh_host: &str) -> Result<Command> {
    crate::ssh_bin::validate_host(ssh_host)?;
    let mut cmd = crate::ssh_bin::ssh();
    if ssh_host != "ha" {
        if let Some(port) = cfg.ha_ssh_port {
            cmd.arg("-p").arg(port.to_string());
        }
        if let Some(key) = &cfg.ha_ssh_key {
            cmd.arg("-i").arg(key);
        }
    }
    cmd.arg("-o").arg("BatchMode=yes");
    cmd.arg("-o")
        .arg("Ciphers=aes256-gcm@openssh.com,aes128-gcm@openssh.com");
    cmd.arg("-o")
        .arg("MACs=hmac-sha2-256-etm@openssh.com,hmac-sha2-512-etm@openssh.com");

    let destination = if ssh_host == "ha" {
        "ha".to_string()
    } else if let Some(user) = &cfg.ha_ssh_user {
        format!("{user}@{ssh_host}")
    } else {
        ssh_host.to_string()
    };
    cmd.arg(destination);
    Ok(cmd)
}

fn assert_allowlisted(ha_args: &[&str], destructive: bool) -> Result<()> {
    if ha_args.is_empty() {
        bail!("ssh_ha: empty ha command");
    }
    let group = ha_args[0];
    let action = ha_args.get(1).copied().unwrap_or("");

    let ok = match (group, action, destructive) {
        // RO
        ("core", "info" | "logs" | "check", false) => true,
        ("host", "info", false) => true,
        ("addons", "list", false) => true,
        ("addons", "info", false) if ha_args.len() >= 3 => true,
        ("backups", "list", false) => true,
        // DEST
        ("core", "restart" | "update", true) => true,
        ("host", "reboot", true) => true,
        ("os", "update", true) => true,
        ("backups", "new", true) => true,
        ("backups", "restore", true) if ha_args.len() >= 3 => true,
        ("addons", "start" | "stop" | "restart" | "update" | "install" | "uninstall", true)
            if ha_args.len() >= 3 =>
        {
            true
        }
        _ => false,
    };

    if !ok {
        bail!(
            "ssh_ha: command not on allowlist (destructive={destructive}): ha {}",
            ha_args.join(" ")
        );
    }
    Ok(())
}

fn assert_safe_slug(slug: &str) -> Result<()> {
    if slug.is_empty() || slug.len() > 128 {
        bail!("ssh_ha: invalid addon/backup slug length");
    }
    if !slug
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        bail!("ssh_ha: slug must be alphanumeric/[_-]: {slug}");
    }
    Ok(())
}

fn assert_safe_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 200 {
        bail!("ssh_ha: invalid backup name length");
    }
    if name.contains('\0') || name.contains('\n') || name.contains('\'') || name.contains('"') {
        bail!("ssh_ha: backup name contains forbidden characters");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn allowlist_accepts_ro_core_info() {
        assert_allowlisted(&["core", "info"], false).unwrap();
    }

    #[test]
    fn allowlist_rejects_ro_core_restart() {
        assert!(assert_allowlisted(&["core", "restart"], false).is_err());
    }

    #[test]
    fn dest_restart_requires_gate() {
        let err = core_restart(&cfg(false), "ha", true).unwrap_err();
        assert!(err.to_string().contains("HA_ALLOW_DESTRUCTIVE"), "{err}");
        let err = core_restart(&cfg(true), "ha", false).unwrap_err();
        assert!(err.to_string().contains("confirm"), "{err}");
    }

    #[test]
    fn slug_rejects_injection() {
        assert!(assert_safe_slug("core_ssh; rm -rf /").is_err());
        assert!(assert_safe_slug("core_ssh").is_ok());
        assert!(assert_safe_slug("5c53de3b_esphome").is_ok());
    }

    #[test]
    #[ignore = "requires an explicitly configured Home Assistant instance"]
    fn live_ro_when_env_set() {
        if std::env::var("HA_VALIDATE_SSH").ok().as_deref() != Some("1") {
            return;
        }
        // Use the checkout configuration when CURSOR_HA_ROOT is set.
        let cfg = Config::load().expect("Config::load");
        let host = cfg.ha_ssh_host.clone().unwrap_or_else(|| "ha".to_string());
        let info = core_info(&cfg, &host).expect("core_info");
        assert!(
            info.get("result").is_some() || info.get("data").is_some() || info.get("ok").is_some(),
            "{info}"
        );
        let addons = addons_list(&cfg, &host).expect("addons_list");
        assert!(
            addons.get("result").is_some() || addons.get("data").is_some(),
            "{addons}"
        );
        let backups = backups_list(&cfg, &host).expect("backups_list");
        assert!(
            backups.get("result").is_some() || backups.get("data").is_some(),
            "{backups}"
        );
        let host_v = host_info(&cfg, &host).expect("host_info");
        assert!(
            host_v.get("result").is_some() || host_v.get("data").is_some(),
            "{host_v}"
        );
        let check = core_check(&cfg, &host).expect("core_check");
        assert!(
            check.get("result").is_some() || check.get("ok").is_some(),
            "{check}"
        );
        let logs = core_logs(&cfg, &host, Some(20)).expect("core_logs");
        assert_eq!(logs.get("ok"), Some(&json!(true)));
    }
}
