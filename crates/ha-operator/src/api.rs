//! Home Assistant REST client (Tier B) — ureq 3.
//!
//! Shared REST operations for the CLI, MCP server, and configuration validator.

#![allow(dead_code)] // pub helpers consumed by I1 / validate; unused until wired

use crate::config::Config;
use crate::safety;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::time::Duration;

const TIMEOUT_SECS: u64 = 20;

pub(crate) fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(TIMEOUT_SECS)))
        // We inspect status ourselves so 4xx bodies can be included in errors.
        .http_status_as_error(false)
        .max_redirects(0)
        .build();
    config.into()
}

fn normalize_path(path: &str) -> String {
    if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

fn auth_header(token: &str) -> String {
    format!("Bearer {token}")
}

/// Parse a successful HTTP body as JSON, or wrap non-JSON / empty as [`Value`].
fn body_to_value(body: &str) -> Result<Value> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Ok(Value::Null);
    }
    match serde_json::from_str(trimmed) {
        Ok(v) => Ok(v),
        Err(_) => Ok(Value::String(trimmed.to_string())),
    }
}

fn map_http_err(err: anyhow::Error, token: &str) -> anyhow::Error {
    anyhow::Error::msg(safety::redact_token(
        &safety::redact_secrets(&err.to_string()),
        token,
    ))
}

pub fn get_paths(cfg: &Config, paths: &[String]) -> Result<Value> {
    let mut results = Vec::new();
    for path in paths {
        let data = get_json(cfg, path)?;
        let path = normalize_path(path);
        results.push(json!({
            "path": path,
            "ok": true,
            "data": data,
        }));
    }
    Ok(json!({
        "ok": true,
        "results": results,
    }))
}

pub fn get_json(cfg: &Config, path: &str) -> Result<Value> {
    let token = cfg.require_token()?;
    let path = normalize_path(path);
    let url = format!("{}{path}", cfg.ha_url);

    let mut resp = agent()
        .get(&url)
        .header("Authorization", auth_header(token))
        .header("Content-Type", "application/json")
        .call()
        .with_context(|| format!("GET {url}"))
        .map_err(|e| map_http_err(e, token))?;

    let status = resp.status();
    let body = resp
        .body_mut()
        .read_to_string()
        .with_context(|| format!("reading body from {url}"))
        .map_err(|e| map_http_err(e, token))?;

    if !status.is_success() {
        bail!(
            "{}",
            safety::redact_token(&format!("HTTP {status} for {url}: {body}"), token)
        );
    }
    body_to_value(&body)
}

/// POST JSON to an HA REST path. `body` may be `None` (empty object) for endpoints that need no data.
pub fn post_json(cfg: &Config, path: &str, body: Option<&Value>) -> Result<Value> {
    let token = cfg.require_token()?;
    let path = normalize_path(path);
    let url = format!("{}{path}", cfg.ha_url);
    let payload = body.cloned().unwrap_or_else(|| json!({}));

    let mut resp = agent()
        .post(&url)
        .header("Authorization", auth_header(token))
        .header("Content-Type", "application/json")
        .send_json(&payload)
        .with_context(|| format!("POST {url}"))
        .map_err(|e| map_http_err(e, token))?;

    let status = resp.status();
    let body = resp
        .body_mut()
        .read_to_string()
        .with_context(|| format!("reading body from {url}"))
        .map_err(|e| map_http_err(e, token))?;

    if !status.is_success() {
        bail!(
            "{}",
            safety::redact_token(&format!("HTTP {status} for {url}: {body}"), token)
        );
    }
    body_to_value(&body)
}

/// Call an arbitrary HA service: `POST /api/services/{domain}/{service}`.
pub fn call_service(
    cfg: &Config,
    domain: &str,
    service: &str,
    data: Option<&Value>,
) -> Result<Value> {
    let path = format!("/api/services/{domain}/{service}");
    post_json(cfg, &path, data)
}

/// `POST /api/config/core/check_config` — validate configuration.yaml (G07).
pub fn check_config(cfg: &Config) -> Result<Value> {
    post_json(cfg, "/api/config/core/check_config", None)
}

/// `POST /api/template` — render a Jinja2 template (G08). Response is often plain text.
pub fn template(cfg: &Config, template_str: &str) -> Result<Value> {
    let body = json!({ "template": template_str });
    post_json(cfg, "/api/template", Some(&body))
}

/// `homeassistant.reload_all` (G09).
pub fn reload_all(cfg: &Config) -> Result<Value> {
    call_service(cfg, "homeassistant", "reload_all", None)
}

/// Call `{domain}.reload` (YAML domain reload helper) (G09).
pub fn reload_domain(cfg: &Config, domain: &str) -> Result<Value> {
    call_service(cfg, domain, "reload", None)
}

/// Common YAML reload helpers (G09).
pub fn reload_core_config(cfg: &Config) -> Result<Value> {
    call_service(cfg, "homeassistant", "reload_core_config", None)
}

pub fn reload_automations(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "automation")
}

pub fn reload_scripts(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "script")
}

pub fn reload_scenes(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "scene")
}

pub fn reload_groups(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "group")
}

pub fn reload_template(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "template")
}

pub fn reload_input_boolean(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "input_boolean")
}

pub fn reload_input_number(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "input_number")
}

pub fn reload_input_select(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "input_select")
}

pub fn reload_input_text(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "input_text")
}

pub fn reload_input_datetime(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "input_datetime")
}

pub fn reload_input_button(cfg: &Config) -> Result<Value> {
    reload_domain(cfg, "input_button")
}

/// `homeassistant.reload_config_entry` (G19).
pub fn reload_config_entry(cfg: &Config, entry_id: &str) -> Result<Value> {
    let data = json!({ "entry_id": entry_id });
    call_service(cfg, "homeassistant", "reload_config_entry", Some(&data))
}

/// Fetch Core logs (G13a).
///
/// Tries `GET /api/error_log` first (standalone / managed log file). On HA OS /
/// Supervised installs that endpoint is often unregistered (404); falls back to
/// `GET /api/hassio/core/logs`. Returns `{ "source", "log" }` (log is plaintext).
pub fn error_log(cfg: &Config) -> Result<Value> {
    match get_text(cfg, "/api/error_log") {
        Ok(log) => Ok(json!({ "source": "error_log", "log": log })),
        Err(primary) => match get_text(cfg, "/api/hassio/core/logs") {
            Ok(log) => Ok(json!({
                "source": "hassio/core/logs",
                "log": log,
                "note": "GET /api/error_log unavailable; used Supervisor fallback",
            })),
            Err(fallback) => {
                bail!("error_log failed: primary={primary}; fallback={fallback}");
            }
        },
    }
}

/// GET that always returns the response body as a string (JSON or plaintext).
fn get_text(cfg: &Config, path: &str) -> Result<String> {
    let token = cfg.require_token()?;
    let path = normalize_path(path);
    let url = format!("{}{path}", cfg.ha_url);

    let mut resp = agent()
        .get(&url)
        .header("Authorization", auth_header(token))
        .header("Content-Type", "application/json")
        .call()
        .with_context(|| format!("GET {url}"))
        .map_err(|e| map_http_err(e, token))?;

    let status = resp.status();
    let body = resp
        .body_mut()
        .read_to_string()
        .with_context(|| format!("reading body from {url}"))
        .map_err(|e| map_http_err(e, token))?;

    if !status.is_success() {
        bail!(
            "{}",
            safety::redact_token(&format!("HTTP {status} for {url}: {body}"), token)
        );
    }
    Ok(body)
}

/// `GET /api/history/period[/{start}]` (G14).
///
/// `start` is an optional ISO-8601 timestamp. Optional query params mirror HA docs.
pub fn history(
    cfg: &Config,
    start: Option<&str>,
    filter_entity_id: Option<&str>,
    end_time: Option<&str>,
    significant_changes_only: Option<bool>,
    minimal_response: Option<bool>,
) -> Result<Value> {
    let mut path = match start {
        Some(ts) if !ts.is_empty() => format!("/api/history/period/{ts}"),
        _ => "/api/history/period".to_string(),
    };
    let mut q: Vec<String> = Vec::new();
    if let Some(eid) = filter_entity_id {
        if !eid.is_empty() {
            q.push(format!("filter_entity_id={}", urlencoding_lite(eid)));
        }
    }
    if let Some(et) = end_time {
        if !et.is_empty() {
            q.push(format!("end_time={}", urlencoding_lite(et)));
        }
    }
    if let Some(true) = significant_changes_only {
        q.push("significant_changes_only=1".into());
    }
    if let Some(true) = minimal_response {
        q.push("minimal_response".into());
    }
    if !q.is_empty() {
        path.push('?');
        path.push_str(&q.join("&"));
    }
    get_json(cfg, &path)
}

/// `GET /api/logbook[/{start}]` (G14).
pub fn logbook(
    cfg: &Config,
    start: Option<&str>,
    entity: Option<&str>,
    end_time: Option<&str>,
) -> Result<Value> {
    let mut path = match start {
        Some(ts) if !ts.is_empty() => format!("/api/logbook/{ts}"),
        _ => "/api/logbook".to_string(),
    };
    let mut q: Vec<String> = Vec::new();
    if let Some(eid) = entity {
        if !eid.is_empty() {
            q.push(format!("entity={}", urlencoding_lite(eid)));
        }
    }
    if let Some(et) = end_time {
        if !et.is_empty() {
            q.push(format!("end_time={}", urlencoding_lite(et)));
        }
    }
    if !q.is_empty() {
        path.push('?');
        path.push_str(&q.join("&"));
    }
    get_json(cfg, &path)
}

/// REST `homeassistant.restart` — DEST-gated (G10b).
pub fn restart(cfg: &Config, confirm: bool) -> Result<Value> {
    safety::require_destructive(cfg, confirm)?;
    call_service(cfg, "homeassistant", "restart", None)
}

/// Filters for compact `GET /api/states` listing.
#[derive(Debug, Clone, Default)]
pub struct StatesFilter<'a> {
    pub prefix: Option<&'a str>,
    pub domain: Option<&'a str>,
    pub contains: Option<&'a str>,
    /// `None` = unlimited. CLI default is 200.
    pub limit: Option<usize>,
}

/// Compact entity list (`entity_id`, `state`, `name`) from `GET /api/states`.
///
/// Full `/api/states` is huge and pretty-printing it crashes Windows cp1252
/// consoles. Prefer this over `ha api get /api/states`.
pub fn list_states(cfg: &Config, filter: &StatesFilter<'_>) -> Result<Value> {
    let raw = get_json(cfg, "/api/states")?;
    filter_states(&raw, filter)
}

pub fn filter_states(raw: &Value, filter: &StatesFilter<'_>) -> Result<Value> {
    let arr = raw
        .as_array()
        .context("GET /api/states was not a JSON array")?;
    let prefix = filter.prefix.unwrap_or("").to_ascii_lowercase();
    let domain = filter.domain.unwrap_or("").to_ascii_lowercase();
    let contains = filter.contains.unwrap_or("").to_ascii_lowercase();

    let mut items = Vec::new();
    let mut matched = 0usize;
    for st in arr {
        let eid = st.get("entity_id").and_then(|v| v.as_str()).unwrap_or("");
        let eid_l = eid.to_ascii_lowercase();
        if !prefix.is_empty() && !eid_l.starts_with(&prefix) {
            continue;
        }
        if !domain.is_empty() {
            let d = eid_l.split('.').next().unwrap_or("");
            if d != domain {
                continue;
            }
        }
        if !contains.is_empty() {
            let name = friendly_name(st).to_ascii_lowercase();
            if !eid_l.contains(&contains) && !name.contains(&contains) {
                continue;
            }
        }
        matched += 1;
        if let Some(limit) = filter.limit {
            if items.len() >= limit {
                continue;
            }
        }
        items.push(json!({
            "entity_id": eid,
            "state": st.get("state").cloned().unwrap_or(Value::Null),
            "name": friendly_name(st),
        }));
    }
    Ok(json!({
        "ok": true,
        "count": items.len(),
        "matched": matched,
        "truncated": filter.limit.map(|l| matched > l).unwrap_or(false),
        "states": items,
    }))
}

fn friendly_name(st: &Value) -> String {
    st.get("attributes")
        .and_then(|a| a.get("friendly_name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// Minimal percent-encoding for query values (RFC 3986 unreserved left alone).
fn urlencoding_lite(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::path::PathBuf;

    fn cfg_dest(allow: bool, token: &str) -> Config {
        Config {
            repo_root: PathBuf::from("."),
            ha_url: "http://127.0.0.1:8123".into(),
            ha_token: token.into(),
            ha_ssh_host: None,
            ha_ssh_user: None,
            ha_ssh_port: None,
            ha_ssh_key: None,
            ha_config_mirror: None,
            allow_destructive: allow,
        }
    }

    fn live_cfg() -> Option<Config> {
        let cfg = Config::load().ok()?;
        if cfg.ha_token.is_empty() {
            return None;
        }
        // Optional hard gate for CI / offline: skip unless HA_REST_LIVE=1 (validate_rest sets it).
        match std::env::var("HA_REST_LIVE") {
            Ok(v)
                if matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                ) =>
            {
                Some(cfg)
            }
            Ok(_) => None,
            Err(_) => Some(cfg), // when unset, attempt live if token present
        }
    }

    #[test]
    fn rest_restart_refuses_without_dest_gate() {
        let err = restart(&cfg_dest(false, "tok"), true).unwrap_err();
        assert!(err.to_string().contains("HA_ALLOW_DESTRUCTIVE"), "{err}");
    }

    #[test]
    fn rest_restart_refuses_without_confirm() {
        let err = restart(&cfg_dest(true, "tok"), false).unwrap_err();
        assert!(err.to_string().contains("confirm"), "{err}");
    }

    #[test]
    fn rest_urlencoding_lite_encodes_specials() {
        assert_eq!(urlencoding_lite("a b"), "a%20b");
        assert_eq!(urlencoding_lite("sensor.temp"), "sensor.temp");
    }

    #[test]
    #[ignore = "requires an explicitly configured Home Assistant instance"]
    fn rest_check_config_live() {
        let Some(cfg) = live_cfg() else {
            eprintln!("skip rest_check_config_live: no HA_TOKEN / HA_REST_LIVE");
            return;
        };
        let v = check_config(&cfg).expect("check_config");
        assert!(
            v.get("result").is_some() || v.get("errors").is_some() || v.is_object(),
            "unexpected check_config payload: {v}"
        );
    }

    #[test]
    #[ignore = "requires an explicitly configured Home Assistant instance"]
    fn rest_template_live() {
        let Some(cfg) = live_cfg() else {
            eprintln!("skip rest_template_live: no HA_TOKEN / HA_REST_LIVE");
            return;
        };
        let v = template(&cfg, "{{ 1 + 1 }}").expect("template");
        match &v {
            Value::String(s) => assert!(s.contains('2'), "got {s}"),
            Value::Number(n) => assert_eq!(n.as_i64(), Some(2)),
            other => {
                // Some HA versions may wrap; accept any successful non-null value mentioning 2.
                let s = other.to_string();
                assert!(s.contains('2'), "unexpected template payload: {other}");
            }
        }
    }

    #[test]
    fn filter_states_prefix_domain_contains_and_limit() {
        let raw = json!([
            {
                "entity_id": "cover.living_one",
                "state": "open",
                "attributes": { "friendly_name": "Living One" }
            },
            {
                "entity_id": "cover.master_two",
                "state": "closed",
                "attributes": { "friendly_name": "Master Two" }
            },
            {
                "entity_id": "light.kitchen",
                "state": "on",
                "attributes": { "friendly_name": "Kitchen" }
            }
        ]);
        let living = filter_states(
            &raw,
            &StatesFilter {
                prefix: Some("cover.living"),
                ..StatesFilter::default()
            },
        )
        .unwrap();
        assert_eq!(living["matched"], 1);
        assert_eq!(living["states"][0]["entity_id"], "cover.living_one");
        assert_eq!(living["states"][0]["name"], "Living One");

        let covers = filter_states(
            &raw,
            &StatesFilter {
                domain: Some("cover"),
                ..StatesFilter::default()
            },
        )
        .unwrap();
        assert_eq!(covers["matched"], 2);

        let by_name = filter_states(
            &raw,
            &StatesFilter {
                contains: Some("master"),
                ..StatesFilter::default()
            },
        )
        .unwrap();
        assert_eq!(by_name["matched"], 1);
        assert_eq!(by_name["states"][0]["entity_id"], "cover.master_two");

        let limited = filter_states(
            &raw,
            &StatesFilter {
                domain: Some("cover"),
                limit: Some(1),
                ..StatesFilter::default()
            },
        )
        .unwrap();
        assert_eq!(limited["count"], 1);
        assert_eq!(limited["matched"], 2);
        assert_eq!(limited["truncated"], true);
    }

    #[test]
    #[ignore = "requires an explicitly configured Home Assistant instance"]
    fn rest_error_log_live() {
        let Some(cfg) = live_cfg() else {
            eprintln!("skip rest_error_log_live: no HA_TOKEN / HA_REST_LIVE");
            return;
        };
        let v = error_log(&cfg).expect("error_log");
        assert!(
            v.get("source").and_then(|s| s.as_str()).is_some(),
            "missing source: {v}"
        );
        assert!(v.get("log").is_some(), "missing log: {v}");
    }
}
