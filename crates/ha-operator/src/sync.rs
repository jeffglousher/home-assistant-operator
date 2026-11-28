//! Config mirror sync, remote listing, and push/deploy via SSH/SCP.
//!
//! Install or update a custom integration from a local source tree in
//! `/config/custom_components/<domain>/`.

use crate::config::Config;
use crate::safety::{assert_safe_rel_path, require_destructive};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

const EXCLUDES: &[&str] = &[
    "home-assistant_v2.db",
    "home-assistant_v2.db-shm",
    "home-assistant_v2.db-wal",
    "zigbee.db",
    "zigbee.db-shm",
    "zigbee.db-wal",
    ".cache",
    "deps",
];

/// Options for [`push_path`], [`deploy_component`], and related helpers.
#[derive(Debug, Clone, Default)]
pub struct FsPushOpts {
    /// Plan only: return JSON of what would transfer; do not run scp/ssh.
    pub dry_run: bool,
    /// Required (with [`Self::confirm`]) to push protected paths
    /// (`.storage`, `secrets.yaml`, DB excludes).
    pub force: bool,
    /// Explicit operator confirmation for DEST / forced protected pushes.
    pub confirm: bool,
}

pub fn pull_config(cfg: &Config, ssh_host: &str, mirror: &Path) -> Result<Value> {
    crate::ssh_bin::validate_host(ssh_host)?;
    fs::create_dir_all(mirror).with_context(|| format!("mkdir {}", mirror.display()))?;

    sync_tar_ssh(cfg, ssh_host, mirror)?;
    let method = "ssh+tar";

    let entries: Vec<_> = fs::read_dir(mirror)
        .with_context(|| format!("read {}", mirror.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();

    let custom: Vec<_> = fs::read_dir(mirror.join("custom_components"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();

    Ok(json!({
        "ok": true,
        "method": method,
        "mirror": mirror,
        "entries": entries,
        "custom_components": custom,
    }))
}

pub fn ls_config(cfg: &Config, ssh_host: &str, rel: &str) -> Result<Value> {
    let rel = rel.trim_start_matches('/');
    crate::safety::assert_safe_rel_path(rel)?;
    let remote = if rel.is_empty() || rel == "." {
        "/config/".to_string()
    } else {
        format!("/config/{rel}")
    };

    let output = ssh_cmd(cfg, ssh_host)?
        .arg(format!(
            "ls -la -- {}",
            crate::ssh_bin::shell_quote(&remote)
        ))
        .output()
        .context("running ssh ls")?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        bail!("ssh ls failed: {err}");
    }
    let listing = String::from_utf8_lossy(&output.stdout).to_string();
    Ok(json!({
        "ok": true,
        "path": remote,
        "listing": listing,
    }))
}

/// Copy a local file or the contents of a directory to `/config/<remote_rel>`.
///
/// Blocks `.storage`, `secrets.yaml`, and DB excludes unless
/// `opts.force && opts.confirm` and `HA_ALLOW_DESTRUCTIVE=1`.
pub fn push_path(
    cfg: &Config,
    ssh_host: &str,
    local: &Path,
    remote_rel: &str,
    opts: &FsPushOpts,
) -> Result<Value> {
    let remote_rel = normalize_rel(remote_rel)?;
    assert_safe_rel_path(&remote_rel)?;
    gate_protected_push(cfg, &remote_rel, opts)?;

    let source =
        fs::symlink_metadata(local).with_context(|| format!("reading {}", local.display()))?;
    if !source.is_file() && !source.is_dir() {
        bail!(
            "refusing to upload a symlink or special file: {}",
            local.display()
        );
    }

    let remote = format!("/config/{remote_rel}");
    let is_dir = source.is_dir();
    let files = if is_dir {
        list_relative_files(local, &|entry| {
            gate_protected_push(cfg, &format!("{remote_rel}/{entry}"), opts)
        })?
    } else {
        let name = local
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| remote_rel.clone());
        gate_protected_push(cfg, &format!("{remote_rel}/{name}"), opts)?;
        vec![name]
    };
    let method = if is_dir { "ssh+tar" } else { "scp" };

    if opts.dry_run {
        return Ok(json!({
            "ok": true,
            "dry_run": true,
            "action": "push_path",
            "local": local,
            "remote": remote,
            "is_dir": is_dir,
            "method": method,
            "files": files,
            "file_count": files.len(),
        }));
    }

    ensure_remote_parent(cfg, ssh_host, &remote_rel, is_dir)?;
    if is_dir {
        upload_tree(cfg, ssh_host, local, &remote)?;
    } else {
        scp_upload(cfg, ssh_host, local, &remote)?;
    }

    Ok(json!({
        "ok": true,
        "dry_run": false,
        "action": "push_path",
        "local": local,
        "remote": remote,
        "is_dir": is_dir,
        "method": method,
        "files": files,
        "file_count": files.len(),
    }))
}

/// Deploy a custom component source tree to
/// `/config/custom_components/<domain>/` over SSH.
pub fn deploy_component(
    cfg: &Config,
    ssh_host: &str,
    src_dir: &Path,
    domain: &str,
    opts: &FsPushOpts,
) -> Result<Value> {
    let domain = validate_domain(domain)?;
    if !src_dir.is_dir() {
        bail!("component source is not a directory: {}", src_dir.display());
    }
    let remote_rel = format!("custom_components/{domain}");
    let mut result = push_path(cfg, ssh_host, src_dir, &remote_rel, opts)?;
    result["action"] = json!("deploy_component");
    result["domain"] = json!(domain);
    Ok(result)
}

/// G29 helper: deploy a locally checked-out HACS (or any) integration tree.
///
/// This is **not** a HACS API client — download/clone the repo first, then call
/// this (same implementation as [`deploy_component`]).
pub fn deploy_hacs_from_tree(
    cfg: &Config,
    ssh_host: &str,
    src_dir: &Path,
    domain: &str,
    opts: &FsPushOpts,
) -> Result<Value> {
    let mut value = deploy_component(cfg, ssh_host, src_dir, domain, opts)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("action".into(), json!("deploy_hacs_from_tree"));
        obj.insert(
            "hacs".into(),
            json!({
                "api": false,
                "mode": "deploy_from_tree",
                "note": "Deploys the source tree into custom_components/<domain>"
            }),
        );
    }
    Ok(value)
}

/// Return whether `rel` (relative to `/config`) is blocked without force+confirm.
pub fn protected_reason(rel: &str) -> Option<&'static str> {
    let rel = rel.trim().trim_start_matches('/').replace('\\', "/");
    if rel.is_empty() || rel == "." {
        return None;
    }

    let lower = rel.to_ascii_lowercase();
    let parts: Vec<&str> = lower
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();

    if parts.contains(&".storage") {
        return Some(".storage must not be hand-edited/pushed without force+confirm");
    }
    if parts.contains(&"secrets.yaml")
        || lower.ends_with("/secrets.yaml")
        || lower == "secrets.yaml"
    {
        return Some("secrets.yaml blocked without force+confirm");
    }
    if let Some(base) = parts.last() {
        if EXCLUDES.iter().any(|ex| ex.eq_ignore_ascii_case(base)) {
            return Some("database/cache exclude blocked without force+confirm");
        }
    }
    None
}

fn gate_protected_push(cfg: &Config, remote_rel: &str, opts: &FsPushOpts) -> Result<()> {
    let Some(reason) = protected_reason(remote_rel) else {
        return Ok(());
    };
    if !(opts.force && opts.confirm) {
        bail!(
            "refused push of protected path '{remote_rel}': {reason} \
             (pass force+confirm and HA_ALLOW_DESTRUCTIVE=1 to override)"
        );
    }
    // Protected overrides are DEST-class (G22/G23).
    require_destructive(cfg, true)?;
    Ok(())
}

fn normalize_rel(rel: &str) -> Result<String> {
    let rel = rel.trim().trim_start_matches('/').replace('\\', "/");
    assert_safe_rel_path(&rel)?;
    if rel.is_empty() || rel == "." {
        bail!("remote_rel must be a path under /config (not empty or '.')");
    }
    Ok(rel)
}

fn validate_domain(domain: &str) -> Result<&str> {
    let domain = domain.trim();
    if domain.is_empty() {
        bail!("domain must not be empty");
    }
    if domain.contains('/') || domain.contains('\\') || domain.contains("..") {
        bail!("domain must be a single path segment, got: {domain}");
    }
    if domain.starts_with('.') {
        bail!("domain must not start with '.': {domain}");
    }
    for ch in domain.chars() {
        if !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-') {
            bail!("domain has invalid character '{ch}' in: {domain}");
        }
    }
    Ok(domain)
}

fn list_relative_files(root: &Path, validate: &impl Fn(&str) -> Result<()>) -> Result<Vec<String>> {
    let mut out = Vec::new();
    fn walk(
        dir: &Path,
        prefix: &Path,
        validate: &impl Fn(&str) -> Result<()>,
        out: &mut Vec<String>,
    ) -> Result<()> {
        for entry in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
            let entry = entry?;
            let path = entry.path();
            let rel = prefix.join(entry.file_name());
            let name = rel.to_string_lossy().replace('\\', "/");
            validate(&name)?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(&path, &rel, validate, out)?;
            } else if kind.is_file() {
                out.push(name);
            } else {
                bail!(
                    "refusing to upload a symlink or special file: {}",
                    path.display()
                );
            }
        }
        Ok(())
    }
    walk(root, Path::new(""), validate, &mut out)?;
    out.sort();
    Ok(out)
}

fn ensure_remote_parent(
    cfg: &Config,
    ssh_host: &str,
    remote_rel: &str,
    is_dir: bool,
) -> Result<()> {
    let parent = if is_dir {
        Path::new(remote_rel)
    } else {
        Path::new(remote_rel)
            .parent()
            .unwrap_or_else(|| Path::new(""))
    };
    let parent_s = parent.to_string_lossy().replace('\\', "/");
    if parent_s.is_empty() || parent_s == "." {
        return Ok(());
    }
    ensure_remote_dir(cfg, ssh_host, &parent_s)
}

fn ensure_remote_dir(cfg: &Config, ssh_host: &str, remote_rel: &str) -> Result<()> {
    assert_safe_rel_path(remote_rel)?;
    let remote = format!("/config/{remote_rel}");
    let script = format!("mkdir -p -- {}", crate::ssh_bin::shell_quote(&remote));
    let output = ssh_cmd(cfg, ssh_host)?
        .arg(&script)
        .output()
        .context("ssh mkdir -p")?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        bail!("ssh mkdir failed: {err}");
    }
    Ok(())
}

fn scp_upload(cfg: &Config, ssh_host: &str, local: &Path, remote_abs: &str) -> Result<()> {
    let dest = format!("{}:{remote_abs}", ssh_destination(cfg, ssh_host));
    let output = scp_cmd(cfg, ssh_host)?
        .arg("--")
        .arg(std::path::absolute(local)?)
        .arg(dest)
        .output()
        .context("spawning scp")?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        bail!("scp failed: {err}");
    }
    Ok(())
}

fn upload_tree(cfg: &Config, ssh_host: &str, local: &Path, remote: &str) -> Result<()> {
    let mut ssh = ssh_cmd(cfg, ssh_host)?;
    let mut archive = Command::new("tar")
        .args(["-cf", "-", "."])
        .current_dir(local)
        .stdout(Stdio::piped())
        .spawn()
        .context("creating upload archive")?;
    let status = ssh
        .arg(format!(
            "tar -xf - -C {}",
            crate::ssh_bin::shell_quote(remote)
        ))
        .stdin(archive.stdout.take().context("tar stdout")?)
        .stdout(Stdio::null())
        .status();
    let archive_status = archive.wait().context("waiting for local tar")?;
    let status = status.context("uploading directory over SSH")?;
    if !status.success() || !archive_status.success() {
        bail!("directory upload failed (ssh: {status}, tar: {archive_status})");
    }
    Ok(())
}

fn sync_tar_ssh(cfg: &Config, ssh_host: &str, mirror: &Path) -> Result<()> {
    let mut remote = String::from("tar -C /config -cf -");
    for ex in EXCLUDES {
        remote.push_str(" --exclude=");
        remote.push_str(ex);
    }
    remote.push_str(" .");

    let mut child = ssh_cmd(cfg, ssh_host)?
        .arg(&remote)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .context("spawning ssh tar")?;

    let extract = Command::new("tar")
        .args(["-xf", "-"])
        .stdin(child.stdout.take().context("ssh stdout")?)
        .stdout(Stdio::null())
        .current_dir(mirror)
        .status();
    let status = child.wait().context("waiting for remote tar")?;
    let extract = extract.context("extracting the configuration snapshot")?;
    if !extract.success() || !status.success() {
        bail!("configuration snapshot failed (ssh: {status}, tar: {extract})");
    }
    Ok(())
}

fn ssh_destination(cfg: &Config, ssh_host: &str) -> String {
    if ssh_host == "ha" {
        "ha".to_string()
    } else if let Some(user) = &cfg.ha_ssh_user {
        format!("{user}@{ssh_host}")
    } else {
        ssh_host.to_string()
    }
}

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
    cmd.arg(ssh_destination(cfg, ssh_host));
    Ok(cmd)
}

fn scp_cmd(cfg: &Config, ssh_host: &str) -> Result<Command> {
    crate::ssh_bin::validate_host(ssh_host)?;
    let mut cmd = crate::ssh_bin::scp();
    // ssh_host alias "ha" relies on ~/.ssh/config for port/key; otherwise use cfg.
    if ssh_host != "ha" {
        if let Some(port) = cfg.ha_ssh_port {
            // OpenSSH scp: -P for port (capital P).
            cmd.arg("-P").arg(port.to_string());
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
    Ok(cmd)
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

    fn opts(dry_run: bool, force: bool, confirm: bool) -> FsPushOpts {
        FsPushOpts {
            dry_run,
            force,
            confirm,
        }
    }

    #[test]
    fn protected_blocks_storage_secrets_dbs() {
        assert!(protected_reason(".storage/core.config_entries").is_some());
        assert!(protected_reason("secrets.yaml").is_some());
        assert!(protected_reason("home-assistant_v2.db").is_some());
        assert!(protected_reason("zigbee.db-wal").is_some());
        assert!(protected_reason("www/probe.txt").is_none());
        assert!(protected_reason("custom_components/foo").is_none());
    }

    #[test]
    fn gate_refuses_protected_without_force_confirm() {
        let err =
            gate_protected_push(&cfg(true), "secrets.yaml", &opts(true, false, false)).unwrap_err();
        assert!(err.to_string().contains("secrets.yaml"), "{err}");

        let err =
            gate_protected_push(&cfg(false), ".storage/x", &opts(true, true, true)).unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("HA_ALLOW_DESTRUCTIVE") || msg.contains("destructive"),
            "{msg}"
        );
    }

    #[test]
    fn gate_allows_protected_with_dest() {
        gate_protected_push(&cfg(true), "secrets.yaml", &opts(true, true, true)).unwrap();
    }

    #[test]
    fn validate_domain_rejects_traversal() {
        assert!(validate_domain("../evil").is_err());
        assert!(validate_domain("a/b").is_err());
        assert!(validate_domain("good_comp").is_ok());
    }

    #[test]
    fn push_path_dry_run_lists_file() {
        let dir = std::env::temp_dir().join(format!("ha-fs-push-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("probe.txt");
        fs::write(&file, b"ha-operator filesystem probe\n").unwrap();

        let v = push_path(
            &cfg(false),
            "ha",
            &file,
            "www/cursor_ha_fs_probe.txt",
            &opts(true, false, false),
        )
        .unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["dry_run"], true);
        assert_eq!(v["action"], "push_path");
        assert_eq!(v["remote"], "/config/www/cursor_ha_fs_probe.txt");
        assert!(!v["files"].as_array().unwrap().is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn deploy_component_dry_run_lists_tree() {
        let dir = std::env::temp_dir().join(format!("ha-fs-comp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("manifest.json"), br#"{"domain":"demo_fs"}"#).unwrap();
        fs::write(dir.join("__init__.py"), b"# demo\n").unwrap();

        let v = deploy_component(
            &cfg(false),
            "ha",
            &dir,
            "demo_fs",
            &opts(true, false, false),
        )
        .unwrap();
        assert_eq!(v["ok"], true);
        assert_eq!(v["dry_run"], true);
        assert_eq!(v["action"], "deploy_component");
        assert_eq!(v["domain"], "demo_fs");
        assert_eq!(v["remote"], "/config/custom_components/demo_fs");
        assert_eq!(v["method"], "ssh+tar");
        let files = v["files"].as_array().unwrap();
        assert!(files.iter().any(|f| f == "__init__.py"));
        assert!(files.iter().any(|f| f == "manifest.json"));

        let h = deploy_hacs_from_tree(
            &cfg(false),
            "ha",
            &dir,
            "demo_fs",
            &opts(true, false, false),
        )
        .unwrap();
        assert_eq!(h["action"], "deploy_hacs_from_tree");
        assert_eq!(h["hacs"]["api"], false);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_protected_dry_run_still_gated() {
        let dir = std::env::temp_dir().join(format!("ha-fs-sec-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("secrets.yaml");
        fs::write(&file, b"x: 1\n").unwrap();

        let err = push_path(
            &cfg(false),
            "ha",
            &file,
            "secrets.yaml",
            &opts(true, false, false),
        )
        .unwrap_err();
        assert!(err.to_string().contains("protected"), "{err}");

        let err = push_path(
            &cfg(false),
            "ha",
            &dir,
            "www/test",
            &opts(true, false, false),
        )
        .unwrap_err();
        assert!(err.to_string().contains("www/test/secrets.yaml"), "{err}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_rejects_empty_and_dot() {
        assert!(normalize_rel("").is_err());
        assert!(normalize_rel(".").is_err());
        assert_eq!(normalize_rel("www/x.txt").unwrap(), "www/x.txt");
    }
}
