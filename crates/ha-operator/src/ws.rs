//! Home Assistant WebSocket client for administration and diagnostics.
//!
//! Connects to `ws(s)://…/api/websocket`, authenticates with the long-lived
//! access token, and exposes registry / entries / logs / repairs / lovelace /
//! blueprints / auth / supervisor helpers. Public entry points are sync
//! `block_on` wrappers returning [`serde_json::Value`]. DEST ops call
//! [`crate::safety::require_destructive`].

#![allow(dead_code)]

use crate::config::Config;
use crate::safety::{redact_secrets, redact_token, require_destructive};
use anyhow::{anyhow, bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Map, Value};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::runtime::Runtime;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{protocol::Message, Error as WsError},
    MaybeTlsStream, WebSocketStream,
};
use url::Url;

/// Identify this transport in capability checks.
pub const TRACK: &str = "ws";

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Authenticated HA WebSocket session (async).
pub struct HaWs {
    ws: WsStream,
    next_id: u64,
    token: String,
}

impl HaWs {
    /// Connect to `/api/websocket` derived from `HA_URL` and authenticate.
    pub async fn connect(cfg: &Config) -> Result<Self> {
        let token = cfg.require_token()?.to_string();
        let ws_url = http_to_ws_url(&cfg.ha_url)?;
        let (mut ws, _) = connect_async(ws_url.as_str())
            .await
            .map_err(|e| map_ws_err(&token, e))?;

        let hello = recv_json(&mut ws, &token).await?;
        if hello.get("type").and_then(|v| v.as_str()) != Some("auth_required") {
            bail!(
                "ws: expected auth_required, got {}",
                redact_token(&hello.to_string(), &token)
            );
        }

        send_json(
            &mut ws,
            &json!({
                "type": "auth",
                "access_token": token,
            }),
            &token,
        )
        .await?;

        let auth = recv_json(&mut ws, &token).await?;
        match auth.get("type").and_then(|v| v.as_str()) {
            Some("auth_ok") => {}
            Some("auth_invalid") => {
                let msg = auth
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("invalid token");
                bail!("ws: auth_invalid: {msg}");
            }
            _ => bail!(
                "ws: unexpected auth response: {}",
                redact_token(&auth.to_string(), &token)
            ),
        }

        Ok(Self {
            ws,
            next_id: 1,
            token,
        })
    }

    /// Send a command object (must include `type`; `id` is assigned).
    pub async fn send_command(&mut self, mut cmd: Value) -> Result<Value> {
        let obj = cmd
            .as_object_mut()
            .ok_or_else(|| anyhow!("ws: command must be a JSON object"))?;
        if !obj.contains_key("type") {
            bail!("ws: command missing type");
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        obj.insert("id".into(), json!(id));

        send_json(&mut self.ws, &cmd, &self.token).await?;

        loop {
            let msg = recv_json(&mut self.ws, &self.token).await?;
            let msg_type = msg.get("type").and_then(|v| v.as_str()).unwrap_or("");
            // Skip event/pong-style traffic until our result arrives.
            if msg_type == "event" || msg_type == "pong" {
                continue;
            }
            let msg_id = msg.get("id").and_then(|v| v.as_u64());
            if msg_id != Some(id) {
                continue;
            }
            if msg_type != "result" {
                bail!(
                    "ws: unexpected reply type {msg_type}: {}",
                    redact_token(&msg.to_string(), &self.token)
                );
            }
            if msg.get("success").and_then(|v| v.as_bool()) != Some(true) {
                let err = msg.get("error").cloned().unwrap_or(Value::Null);
                let code = err
                    .get("code")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let message = err
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("command failed");
                bail!("ws: command failed ({code}): {message}");
            }
            return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    /// Convenience: `type` + optional fields merged into the command.
    pub async fn call(&mut self, typ: &str, fields: Value) -> Result<Value> {
        let mut cmd = match fields {
            Value::Null => Map::new(),
            Value::Object(m) => m,
            other => bail!("ws: fields must be object or null, got {other}"),
        };
        cmd.insert("type".into(), json!(typ));
        self.send_command(Value::Object(cmd)).await
    }
}

// --- sync entry points -------------------------------------------------------

fn block_on<F, T>(f: F) -> Result<T>
where
    F: std::future::Future<Output = Result<T>> + Send + 'static,
    T: Send + 'static,
{
    // rmcp tool handlers already run on tokio. Nesting `Runtime::block_on` on the
    // same worker deadlocks (MCP WS tools hang). Always drive WS on a fresh runtime,
    // and when already inside tokio, do that on a dedicated OS thread.
    if tokio::runtime::Handle::try_current().is_ok() {
        let joined = std::thread::spawn(move || {
            let rt = Runtime::new().context("ws: create tokio runtime")?;
            rt.block_on(f)
        })
        .join()
        .map_err(|_| anyhow::anyhow!("ws: blocking worker panicked"))?;
        return joined;
    }
    let rt = Runtime::new().context("ws: create tokio runtime")?;
    rt.block_on(f)
}

/// Authenticate and send one command (connect → auth → command → close).
pub fn send_command(cfg: &Config, typ: &str, fields: Value) -> Result<Value> {
    let cfg = cfg.clone();
    let typ = typ.to_string();
    block_on(async move {
        let mut ws = HaWs::connect(&cfg).await?;
        ws.call(&typ, fields).await
    })
}

/// Run an async closure against a live authenticated session.
pub fn with_connection<F, Fut>(cfg: &Config, f: F) -> Result<Value>
where
    F: FnOnce(HaWs) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Result<Value>> + Send + 'static,
{
    let cfg = cfg.clone();
    block_on(async move {
        let ws = HaWs::connect(&cfg).await?;
        f(ws).await
    })
}

// --- entity registry (G16) ---------------------------------------------------

pub fn entity_registry_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "config/entity_registry/list", json!({}))
}

pub fn entity_registry_get(cfg: &Config, entity_id: &str) -> Result<Value> {
    send_command(
        cfg,
        "config/entity_registry/get",
        json!({ "entity_id": entity_id }),
    )
}

pub fn entity_registry_update(cfg: &Config, entity_id: &str, updates: Value) -> Result<Value> {
    let mut fields = match updates {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("entity_registry_update: updates must be object"),
    };
    fields.insert("entity_id".into(), json!(entity_id));
    send_command(cfg, "config/entity_registry/update", Value::Object(fields))
}

pub fn entity_registry_remove(cfg: &Config, entity_id: &str, confirm: bool) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "config/entity_registry/remove",
        json!({ "entity_id": entity_id }),
    )
}

// --- device / area / label / floor (G17) -------------------------------------

pub fn device_registry_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "config/device_registry/list", json!({}))
}

pub fn device_registry_update(cfg: &Config, device_id: &str, updates: Value) -> Result<Value> {
    let mut fields = match updates {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("device_registry_update: updates must be object"),
    };
    fields.insert("device_id".into(), json!(device_id));
    send_command(cfg, "config/device_registry/update", Value::Object(fields))
}

pub fn device_registry_remove(cfg: &Config, device_id: &str, confirm: bool) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "config/device_registry/remove",
        json!({ "device_id": device_id }),
    )
}

pub fn area_registry_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "config/area_registry/list", json!({}))
}

pub fn area_registry_create(cfg: &Config, name: &str, extras: Value) -> Result<Value> {
    let mut fields = match extras {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("area_registry_create: extras must be object"),
    };
    fields.insert("name".into(), json!(name));
    send_command(cfg, "config/area_registry/create", Value::Object(fields))
}

pub fn area_registry_update(cfg: &Config, area_id: &str, updates: Value) -> Result<Value> {
    let mut fields = match updates {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("area_registry_update: updates must be object"),
    };
    fields.insert("area_id".into(), json!(area_id));
    send_command(cfg, "config/area_registry/update", Value::Object(fields))
}

pub fn area_registry_delete(cfg: &Config, area_id: &str, confirm: bool) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "config/area_registry/delete",
        json!({ "area_id": area_id }),
    )
}

pub fn label_registry_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "config/label_registry/list", json!({}))
}

pub fn label_registry_create(cfg: &Config, name: &str, extras: Value) -> Result<Value> {
    let mut fields = match extras {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("label_registry_create: extras must be object"),
    };
    fields.insert("name".into(), json!(name));
    send_command(cfg, "config/label_registry/create", Value::Object(fields))
}

pub fn label_registry_update(cfg: &Config, label_id: &str, updates: Value) -> Result<Value> {
    let mut fields = match updates {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("label_registry_update: updates must be object"),
    };
    fields.insert("label_id".into(), json!(label_id));
    send_command(cfg, "config/label_registry/update", Value::Object(fields))
}

pub fn label_registry_delete(cfg: &Config, label_id: &str, confirm: bool) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "config/label_registry/delete",
        json!({ "label_id": label_id }),
    )
}

pub fn floor_registry_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "config/floor_registry/list", json!({}))
}

pub fn floor_registry_create(cfg: &Config, name: &str, extras: Value) -> Result<Value> {
    let mut fields = match extras {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("floor_registry_create: extras must be object"),
    };
    fields.insert("name".into(), json!(name));
    send_command(cfg, "config/floor_registry/create", Value::Object(fields))
}

pub fn floor_registry_update(cfg: &Config, floor_id: &str, updates: Value) -> Result<Value> {
    let mut fields = match updates {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("floor_registry_update: updates must be object"),
    };
    fields.insert("floor_id".into(), json!(floor_id));
    send_command(cfg, "config/floor_registry/update", Value::Object(fields))
}

pub fn floor_registry_delete(cfg: &Config, floor_id: &str, confirm: bool) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "config/floor_registry/delete",
        json!({ "floor_id": floor_id }),
    )
}

// --- config entries + flows (G18) --------------------------------------------

pub fn config_entries_get(cfg: &Config, domain: Option<&str>) -> Result<Value> {
    let fields = match domain {
        Some(d) => json!({ "domain": d }),
        None => json!({}),
    };
    send_command(cfg, "config_entries/get", fields)
}

pub fn config_entries_get_single(cfg: &Config, entry_id: &str) -> Result<Value> {
    send_command(
        cfg,
        "config_entries/get_single",
        json!({ "entry_id": entry_id }),
    )
}

pub fn config_entries_update(cfg: &Config, entry_id: &str, updates: Value) -> Result<Value> {
    let mut fields = match updates {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("config_entries_update: updates must be object"),
    };
    fields.insert("entry_id".into(), json!(entry_id));
    send_command(cfg, "config_entries/update", Value::Object(fields))
}

pub fn config_entries_disable(
    cfg: &Config,
    entry_id: &str,
    disabled_by: Option<&str>,
    confirm: bool,
) -> Result<Value> {
    // Disabling an integration is DEST (can break devices).
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "config_entries/disable",
        json!({
            "entry_id": entry_id,
            "disabled_by": disabled_by,
        }),
    )
}

/// List non-user-initiated in-progress config flows (WS).
pub fn config_entries_flow_progress(cfg: &Config) -> Result<Value> {
    send_command(cfg, "config_entries/flow/progress", json!({}))
}

/// Start a config flow (REST `/api/config/config_entries/flow`).
pub fn config_entries_flow_create(cfg: &Config, handler: &str, extras: Value) -> Result<Value> {
    let mut body = match extras {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("config_entries_flow_create: extras must be object"),
    };
    body.insert("handler".into(), json!(handler));
    rest_post_json(cfg, "/api/config/config_entries/flow", Value::Object(body))
}

/// Continue / poll a config flow step (REST).
pub fn config_entries_flow_step(
    cfg: &Config,
    flow_id: &str,
    data: Option<Value>,
) -> Result<Value> {
    let path = format!("/api/config/config_entries/flow/{flow_id}");
    match data {
        None => rest_get_json(cfg, &path),
        Some(Value::Null) => rest_post_json(cfg, &path, json!({})),
        Some(v) => rest_post_json(cfg, &path, v),
    }
}

// --- system log + repairs (G13b, G24) ----------------------------------------

pub fn system_log_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "system_log/list", json!({}))
}

pub fn repairs_list_issues(cfg: &Config) -> Result<Value> {
    send_command(cfg, "repairs/list_issues", json!({}))
}

pub fn repairs_ignore_issue(
    cfg: &Config,
    domain: &str,
    issue_id: &str,
    confirm: bool,
) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "repairs/ignore_issue",
        json!({ "domain": domain, "issue_id": issue_id }),
    )
}

// --- lovelace (G20) ----------------------------------------------------------

pub fn lovelace_dashboards_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "lovelace/dashboards/list", json!({}))
}

/// Create dashboard metadata only (not DEST). Panel YAML still needs `config/save`.
pub fn lovelace_dashboards_create(
    cfg: &Config,
    url_path: &str,
    title: &str,
    icon: Option<&str>,
    require_admin: bool,
    show_in_sidebar: bool,
    mode: Option<&str>,
) -> Result<Value> {
    let mut fields = Map::new();
    fields.insert("url_path".into(), json!(url_path));
    fields.insert("title".into(), json!(title));
    fields.insert("require_admin".into(), json!(require_admin));
    fields.insert("show_in_sidebar".into(), json!(show_in_sidebar));
    if let Some(i) = icon {
        if !i.is_empty() {
            fields.insert("icon".into(), json!(i));
        }
    }
    if let Some(m) = mode {
        if !m.is_empty() {
            fields.insert("mode".into(), json!(m));
        }
    }
    send_command(cfg, "lovelace/dashboards/create", Value::Object(fields))
}

pub fn lovelace_config_get(cfg: &Config, url_path: Option<&str>) -> Result<Value> {
    let fields = match url_path {
        Some(p) => json!({ "url_path": p }),
        None => json!({}),
    };
    send_command(cfg, "lovelace/config", fields)
}

pub fn lovelace_config_save(
    cfg: &Config,
    config: Value,
    url_path: Option<&str>,
    confirm: bool,
) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    let mut fields = Map::new();
    fields.insert("config".into(), config);
    if let Some(p) = url_path {
        fields.insert("url_path".into(), json!(p));
    }
    send_command(cfg, "lovelace/config/save", Value::Object(fields))
}

pub fn lovelace_resources_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "lovelace/resources", json!({}))
}

// --- blueprints (G21) --------------------------------------------------------

pub fn blueprints_list(cfg: &Config, domain: &str) -> Result<Value> {
    send_command(cfg, "blueprint/list", json!({ "domain": domain }))
}

pub fn blueprints_import(cfg: &Config, url: &str) -> Result<Value> {
    send_command(cfg, "blueprint/import", json!({ "url": url }))
}

pub fn blueprints_save(
    cfg: &Config,
    domain: &str,
    path: &str,
    yaml: &str,
    source_url: Option<&str>,
    allow_override: bool,
    confirm: bool,
) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    let mut fields = json!({
        "domain": domain,
        "path": path,
        "yaml": yaml,
        "allow_override": allow_override,
    });
    if let Some(u) = source_url {
        fields
            .as_object_mut()
            .unwrap()
            .insert("source_url".into(), json!(u));
    }
    send_command(cfg, "blueprint/save", fields)
}

pub fn blueprints_delete(cfg: &Config, domain: &str, path: &str, confirm: bool) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "blueprint/delete",
        json!({ "domain": domain, "path": path }),
    )
}

// --- auth (G32) --------------------------------------------------------------

pub fn auth_list(cfg: &Config) -> Result<Value> {
    send_command(cfg, "config/auth/list", json!({}))
}

pub fn auth_create(cfg: &Config, name: &str, extras: Value, confirm: bool) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    let mut fields = match extras {
        Value::Object(m) => m,
        Value::Null => Map::new(),
        _ => bail!("auth_create: extras must be object"),
    };
    fields.insert("name".into(), json!(name));
    send_command(cfg, "config/auth/create", Value::Object(fields))
}

pub fn auth_delete(cfg: &Config, user_id: &str, confirm: bool) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(cfg, "config/auth/delete", json!({ "user_id": user_id }))
}

pub fn auth_change_password(
    cfg: &Config,
    user_id: &str,
    password: &str,
    confirm: bool,
) -> Result<Value> {
    require_destructive(cfg, confirm)?;
    send_command(
        cfg,
        "config/auth_provider/homeassistant/admin_change_password",
        json!({ "user_id": user_id, "password": password }),
    )
}

// --- supervisor RO (via WS proxy) --------------------------------------------

pub fn supervisor_api_get(cfg: &Config, endpoint: &str) -> Result<Value> {
    if !endpoint.starts_with('/') {
        bail!("supervisor_api_get: endpoint must start with '/', got {endpoint}");
    }
    send_command(
        cfg,
        "supervisor/api",
        json!({
            "endpoint": endpoint,
            "method": "get",
            "timeout": null,
        }),
    )
}

pub fn supervisor_core_info(cfg: &Config) -> Result<Value> {
    supervisor_api_get(cfg, "/core/info")
}

pub fn supervisor_host_info(cfg: &Config) -> Result<Value> {
    supervisor_api_get(cfg, "/host/info")
}

// --- Assist expose (G30) -----------------------------------------------------

/// List Assist / voice-assistant exposure settings.
///
/// Returns a clear error if Core does not support the command.
pub fn assist_expose_list(cfg: &Config) -> Result<Value> {
    match send_command(cfg, "homeassistant/expose_entity/list", json!({})) {
        Ok(v) => Ok(v),
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("unknown_command") || msg.contains("not_found") {
                bail!(
                    "assist expose unsupported by this Core (homeassistant/expose_entity/list): {msg}"
                );
            }
            Err(e)
        }
    }
}

/// Set Assist exposure for entities (`should_expose`).
pub fn assist_expose_entities(
    cfg: &Config,
    assistants: &[&str],
    entity_ids: &[&str],
    should_expose: bool,
) -> Result<Value> {
    match send_command(
        cfg,
        "homeassistant/expose_entity",
        json!({
            "assistants": assistants,
            "entity_ids": entity_ids,
            "should_expose": should_expose,
        }),
    ) {
        Ok(v) => Ok(v),
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("unknown_command") || msg.contains("not_found") {
                bail!(
                    "assist expose unsupported by this Core (homeassistant/expose_entity): {msg}"
                );
            }
            Err(e)
        }
    }
}

// --- RO smoke aggregate (validate_ws.ps1) ------------------------------------

/// Read-only WS smoke: registries, config entries, system_log, repairs.
/// No DEST deletes.
pub fn validate_readonly(cfg: &Config) -> Result<Value> {
    with_connection(cfg, |mut ws| async move {
        let entities = ws.call("config/entity_registry/list", json!({})).await?;
        let devices = ws.call("config/device_registry/list", json!({})).await?;
        let areas = ws.call("config/area_registry/list", json!({})).await?;
        let labels = ws.call("config/label_registry/list", json!({})).await?;
        let floors = ws.call("config/floor_registry/list", json!({})).await?;
        let entries = ws.call("config_entries/get", json!({})).await?;
        let flows = ws.call("config_entries/flow/progress", json!({})).await?;
        let logs = ws.call("system_log/list", json!({})).await?;
        let repairs = ws.call("repairs/list_issues", json!({})).await?;
        let auth = ws.call("config/auth/list", json!({})).await?;

        let expose = match ws
            .call("homeassistant/expose_entity/list", json!({}))
            .await
        {
            Ok(v) => {
                let n = v
                    .get("exposed_entities")
                    .and_then(|e| e.as_object())
                    .map(|o| o.len())
                    .unwrap_or(0);
                json!({ "ok": true, "exposed_count": n })
            }
            Err(e) => json!({ "ok": false, "error": e.to_string() }),
        };

        Ok(json!({
            "track": TRACK,
            "entity_registry_count": value_len(&entities),
            "device_registry_count": value_len(&devices),
            "area_registry_count": value_len(&areas),
            "label_registry_count": value_len(&labels),
            "floor_registry_count": value_len(&floors),
            "config_entries_count": value_len(&entries),
            "flow_progress_count": value_len(&flows),
            "system_log_count": value_len(&logs),
            "repairs_count": value_len(&repairs),
            "auth_users_count": value_len(&auth),
            "assist_expose": expose,
        }))
    })
}

fn value_len(v: &Value) -> usize {
    match v {
        Value::Array(a) => a.len(),
        Value::Object(o) => {
            if let Some(Value::Array(a)) = o.get("issues") {
                a.len()
            } else if let Some(Value::Array(a)) = o.get("entities") {
                a.len()
            } else {
                o.len()
            }
        }
        _ => 0,
    }
}

// --- URL / IO helpers --------------------------------------------------------

fn http_to_ws_url(ha_url: &str) -> Result<Url> {
    let mut u = Url::parse(ha_url).with_context(|| format!("ws: parse HA_URL {ha_url}"))?;
    match u.scheme() {
        "http" => u.set_scheme("ws").map_err(|_| anyhow!("ws: set scheme ws"))?,
        "https" => u
            .set_scheme("wss")
            .map_err(|_| anyhow!("ws: set scheme wss"))?,
        "ws" | "wss" => {}
        other => bail!("ws: unsupported HA_URL scheme {other}"),
    }
    let path = u.path().trim_end_matches('/');
    if path.is_empty() || path == "/" {
        u.set_path("/api/websocket");
    } else if !path.ends_with("/api/websocket") {
        u.set_path(&format!("{path}/api/websocket"));
    }
    Ok(u)
}

async fn send_json(ws: &mut WsStream, value: &Value, token: &str) -> Result<()> {
    let text = serde_json::to_string(value).context("ws: serialize")?;
    ws.send(Message::Text(text.into()))
        .await
        .map_err(|e| map_ws_err(token, e))?;
    Ok(())
}

async fn recv_json(ws: &mut WsStream, token: &str) -> Result<Value> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            bail!("ws: timeout waiting for message");
        }
        let next = tokio::time::timeout(remaining, ws.next())
            .await
            .map_err(|_| anyhow!("ws: timeout waiting for message"))?;
        let Some(frame) = next else {
            bail!("ws: connection closed");
        };
        let msg = frame.map_err(|e| map_ws_err(token, e))?;
        match msg {
            Message::Text(t) => {
                return serde_json::from_str(&t).context("ws: parse JSON text");
            }
            Message::Binary(b) => {
                return serde_json::from_slice(&b).context("ws: parse JSON binary");
            }
            Message::Ping(p) => {
                ws.send(Message::Pong(p))
                    .await
                    .map_err(|e| map_ws_err(token, e))?;
            }
            Message::Pong(_) | Message::Frame(_) => {}
            Message::Close(c) => {
                bail!("ws: closed by peer: {c:?}");
            }
        }
    }
}

fn map_ws_err(token: &str, err: WsError) -> anyhow::Error {
    anyhow!("{}", redact_token(&redact_secrets(&err.to_string()), token))
}

fn rest_headers(cfg: &Config) -> Result<(String, String)> {
    let token = cfg.require_token()?.to_string();
    let base = cfg.ha_url.trim_end_matches('/').to_string();
    Ok((base, token))
}

fn rest_get_json(cfg: &Config, path: &str) -> Result<Value> {
    let (base, token) = rest_headers(cfg)?;
    let url = format!("{base}{path}");
    let resp = crate::api::agent()
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| anyhow!("{}", redact_token(&redact_secrets(&e.to_string()), &token)))?;
    let status = resp.status();
    let body: Value = resp
        .into_body()
        .read_json()
        .map_err(|e| anyhow!("ws rest GET {path}: {e}"))?;
    if !status.is_success() {
        bail!(
            "ws rest GET {path}: HTTP {status}: {}",
            redact_token(&body.to_string(), &token)
        );
    }
    Ok(body)
}

fn rest_post_json(cfg: &Config, path: &str, body: Value) -> Result<Value> {
    let (base, token) = rest_headers(cfg)?;
    let url = format!("{base}{path}");
    let resp = crate::api::agent()
        .post(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .send_json(&body)
        .map_err(|e| anyhow!("{}", redact_token(&redact_secrets(&e.to_string()), &token)))?;
    let status = resp.status();
    let out: Value = resp
        .into_body()
        .read_json()
        .map_err(|e| anyhow!("ws rest POST {path}: {e}"))?;
    if !status.is_success() {
        bail!(
            "ws rest POST {path}: HTTP {status}: {}",
            redact_token(&out.to_string(), &token)
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn cfg_dummy() -> Config {
        Config {
            repo_root: PathBuf::from("."),
            ha_url: "http://127.0.0.1:8123".into(),
            ha_token: String::new(),
            ha_ssh_host: None,
            ha_ssh_user: None,
            ha_ssh_port: None,
            ha_ssh_key: None,
            ha_config_mirror: None,
            allow_destructive: false,
        }
    }

    #[test]
    fn http_url_maps_to_ws_api() {
        let u = http_to_ws_url("http://127.0.0.1:8123").unwrap();
        assert_eq!(u.as_str(), "ws://127.0.0.1:8123/api/websocket");
        let u2 = http_to_ws_url("https://example.com:8123/").unwrap();
        assert_eq!(u2.as_str(), "wss://example.com:8123/api/websocket");
    }

    #[test]
    fn dest_remove_refuses_without_flags() {
        let err = entity_registry_remove(&cfg_dummy(), "light.x", false).unwrap_err();
        assert!(
            err.to_string().contains("HA_ALLOW_DESTRUCTIVE")
                || err.to_string().contains("confirm")
                || err.to_string().contains("HA_TOKEN"),
            "{err}"
        );
    }

    /// Live WebSocket check invoked by `scripts/validate_ws.ps1`.
    #[test]
    #[ignore = "requires a reachable Home Assistant instance and token"]
    fn smoke_ws_readonly() {
        let cfg = Config::load().expect("load config");
        assert!(
            !cfg.ha_token.is_empty(),
            "HA_TOKEN required for validate_ws smoke"
        );
        let summary = validate_readonly(&cfg).expect("validate_readonly");
        eprintln!("{}", serde_json::to_string_pretty(&summary).unwrap());
        assert!(summary.get("entity_registry_count").is_some());
        assert!(summary.get("config_entries_count").is_some());
        assert!(summary.get("system_log_count").is_some());
        assert!(summary.get("repairs_count").is_some());
    }
}
