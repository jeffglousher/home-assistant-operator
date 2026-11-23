//! End-to-end validate orchestrator (G31).
//!
//! Flow: check_config → optional push → reload|restart → poll `/api/` →
//! error_log + system_log → JSON `{ ok, steps[], gap_ids[] }`.

use crate::api;
use crate::config::Config;
use crate::sync::{self, FsPushOpts};
use crate::ws;
use anyhow::{bail, Result};
use serde_json::{json, Value};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    /// Skip apply (check + poll + logs only).
    None,
    /// `homeassistant.reload_all`.
    ReloadAll,
    /// REST `homeassistant.restart` (DEST — needs confirm).
    Restart,
}

#[derive(Debug, Clone)]
pub struct ValidateOpts {
    pub apply: ApplyMode,
    /// DEST confirm for restart.
    pub confirm: bool,
    /// Optional FS push before apply.
    pub push_local: Option<std::path::PathBuf>,
    pub push_remote: Option<String>,
    pub ssh_host: String,
    pub push_dry_run: bool,
    pub push_force: bool,
    /// How long to wait for `/api/` after apply.
    pub poll_secs: u64,
    pub poll_interval_ms: u64,
}

impl Default for ValidateOpts {
    fn default() -> Self {
        Self {
            apply: ApplyMode::ReloadAll,
            confirm: false,
            push_local: None,
            push_remote: None,
            ssh_host: "ha".into(),
            push_dry_run: false,
            push_force: false,
            poll_secs: 60,
            poll_interval_ms: 2000,
        }
    }
}

fn step(name: &str, ok: bool, detail: Value) -> Value {
    json!({ "name": name, "ok": ok, "detail": detail })
}

fn step_err(name: &str, err: impl std::fmt::Display) -> Value {
    json!({ "name": name, "ok": false, "error": format!("{err:#}") })
}

/// Run the G31 validate loop. Always returns a JSON value (even on soft failures);
/// `ok` is false if any required step failed.
pub fn run(cfg: &Config, opts: &ValidateOpts) -> Result<Value> {
    let mut steps: Vec<Value> = Vec::new();
    let mut gap_ids: Vec<&str> = vec!["G31"];
    let mut all_ok = true;

    // 1) check_config (G07)
    gap_ids.push("G07");
    match api::check_config(cfg) {
        Ok(v) => {
            let result = v
                .get("result")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let ok = result.is_empty() || result == "valid";
            if !ok {
                all_ok = false;
            }
            steps.push(step("check_config", ok, v));
            if !ok {
                // Still collect logs below when possible, but skip apply.
            }
        }
        Err(e) => {
            all_ok = false;
            steps.push(step_err("check_config", e));
        }
    }

    let check_failed = steps.iter().any(|s| {
        s.get("name") == Some(&json!("check_config")) && s.get("ok") == Some(&json!(false))
    });

    // 2) optional push (G11)
    if let (Some(local), Some(remote)) = (&opts.push_local, &opts.push_remote) {
        gap_ids.push("G11");
        let push_opts = FsPushOpts {
            dry_run: opts.push_dry_run,
            force: opts.push_force,
            confirm: opts.confirm,
        };
        match sync::push_path(cfg, &opts.ssh_host, Path::new(local), remote, &push_opts) {
            Ok(v) => steps.push(step("push", true, v)),
            Err(e) => {
                all_ok = false;
                steps.push(step_err("push", e));
            }
        }
    }

    // 3) apply: reload | restart
    if !check_failed {
        match opts.apply {
            ApplyMode::None => {
                steps.push(step(
                    "apply",
                    true,
                    json!({ "mode": "none", "skipped": true }),
                ));
            }
            ApplyMode::ReloadAll => {
                gap_ids.push("G09");
                match api::reload_all(cfg) {
                    Ok(v) => steps.push(step("reload_all", true, v)),
                    Err(e) => {
                        all_ok = false;
                        steps.push(step_err("reload_all", e));
                    }
                }
            }
            ApplyMode::Restart => {
                gap_ids.push("G10");
                match api::restart(cfg, opts.confirm) {
                    Ok(v) => steps.push(step("restart", true, v)),
                    Err(e) => {
                        all_ok = false;
                        steps.push(step_err("restart", e));
                    }
                }
            }
        }
    } else {
        steps.push(step(
            "apply",
            false,
            json!({ "skipped": true, "reason": "check_config failed" }),
        ));
    }

    // 4) poll /api/
    gap_ids.push("G03");
    let poll = poll_api(cfg, opts.poll_secs, opts.poll_interval_ms);
    let poll_ok = poll.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    if !poll_ok {
        all_ok = false;
    }
    steps.push(step("poll_api", poll_ok, poll));

    // 5) error_log + system_log (G13)
    gap_ids.push("G13");
    match api::error_log(cfg) {
        Ok(v) => steps.push(step("error_log", true, v)),
        Err(e) => {
            // Logs are best-effort after apply; mark soft failure.
            all_ok = false;
            steps.push(step_err("error_log", e));
        }
    }
    match ws::system_log_list(cfg) {
        Ok(v) => steps.push(step("system_log", true, v)),
        Err(e) => {
            all_ok = false;
            steps.push(step_err("system_log", e));
        }
    }

    // Dedup gap ids while preserving order
    let mut seen = std::collections::HashSet::new();
    let gap_ids: Vec<&str> = gap_ids.into_iter().filter(|g| seen.insert(*g)).collect();

    Ok(json!({
        "ok": all_ok,
        "steps": steps,
        "gap_ids": gap_ids,
    }))
}

fn poll_api(cfg: &Config, timeout_secs: u64, interval_ms: u64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(1));
    let interval = Duration::from_millis(interval_ms.max(200));
    let mut attempts = 0u32;
    let mut last_err = String::new();

    while Instant::now() < deadline {
        attempts += 1;
        match api::get_json(cfg, "/api/") {
            Ok(v) => {
                return json!({
                    "ok": true,
                    "attempts": attempts,
                    "data": v,
                });
            }
            Err(e) => {
                last_err = format!("{e:#}");
                thread::sleep(interval);
            }
        }
    }

    json!({
        "ok": false,
        "attempts": attempts,
        "error": last_err,
        "timeout_secs": timeout_secs,
    })
}

/// Parse apply mode from CLI/MCP strings.
pub fn parse_apply(s: &str) -> Result<ApplyMode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "none" | "skip" | "check-only" | "check_only" => Ok(ApplyMode::None),
        "reload" | "reload_all" | "reload-all" => Ok(ApplyMode::ReloadAll),
        "restart" => Ok(ApplyMode::Restart),
        other => bail!("unknown apply mode '{other}' (use none|reload|restart)"),
    }
}
