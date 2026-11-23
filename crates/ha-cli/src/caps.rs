//! Capability manifest — MCP-shaped tool list for agent discovery.

use serde_json::{json, Value};

pub fn manifest() -> Value {
    json!({
        "protocol": "cursor-ha/v1",
        "name": "ha",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Cursor↔Home Assistant operator bridge (REST, FS, SSH, WS, validate)",
        "instructions": "Invoke via CLI (`ha <cmd>`) or MCP stdio (`ha mcp`). All outputs are JSON. Prefer read-only first. DEST = HA_ALLOW_DESTRUCTIVE=1 AND --confirm / confirm:true. Playbooks: docs/PLAYBOOKS.md (G22/G23/G29/G30/G31). DEST policy: AGENTS.md.",
        "tools": tools(),
        "cli": {
            "capabilities": "ha",
            "api": "ha api get|ping|post|call-service|states|check-config|template|error-log|history|logbook",
            "reload": "ha reload all|domain|core-config|automations|scripts|scenes|groups|template|config-entry",
            "restart": "ha restart --confirm",
            "sync": "ha sync [--mirror PATH]",
            "ls_config": "ha ls-config [RELPATH]",
            "push": "ha push LOCAL REMOTE [--dry-run] [--force --confirm]",
            "deploy": "ha deploy component|hacs SRC DOMAIN",
            "ssh": "ha ssh core-info|core-logs|core-check|core-restart|…|addons|backups-*|host-*|os-update",
            "ws": "ha ws send|entity-registry|device-registry|area-registry|…|assist-expose",
            "validate": "ha validate [--apply none|reload|restart] [--confirm]",
            "mcp": "ha mcp"
        }
    })
}

fn tool(name: &str, description: &str, schema: Value, cli: &str) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": schema,
        "cli": cli
    })
}

fn empty_schema() -> Value {
    json!({ "type": "object", "properties": {} })
}

pub fn tools() -> Value {
    json!([
        tool(
            "ha_api_get",
            "GET one or more HA REST paths.",
            json!({
                "type": "object",
                "properties": {
                    "paths": { "type": "array", "items": { "type": "string" }, "default": ["/api/", "/api/config"] }
                }
            }),
            "ha api get [paths...]"
        ),
        tool(
            "ha_states",
            "Compact GET /api/states (entity_id, state, name).",
            json!({
                "type": "object",
                "properties": {
                    "prefix": { "type": "string" },
                    "domain": { "type": "string" },
                    "contains": { "type": "string" },
                    "limit": { "type": "integer", "default": 200 }
                }
            }),
            "ha api states [--prefix] [--domain] [--contains] [--limit]"
        ),
        tool(
            "ha_api_ping",
            "GET /api/ health check.",
            empty_schema(),
            "ha api ping"
        ),
        tool(
            "ha_api_post",
            "POST JSON to an HA REST path.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "body": { "type": "string", "description": "JSON object string" }
                },
                "required": ["path"]
            }),
            "ha api post PATH [--body JSON|--body-file PATH]"
        ),
        tool(
            "ha_call_service",
            "Call arbitrary HA service (G06).",
            json!({
                "type": "object",
                "properties": {
                    "domain": { "type": "string" },
                    "service": { "type": "string" },
                    "data": { "type": "string" }
                },
                "required": ["domain", "service"]
            }),
            "ha api call-service DOMAIN SERVICE [--data JSON|--data-file PATH]"
        ),
        tool(
            "ha_check_config",
            "POST check_config (G07).",
            empty_schema(),
            "ha api check-config"
        ),
        tool(
            "ha_template",
            "Render Jinja2 template (G08).",
            json!({
                "type": "object",
                "properties": { "template": { "type": "string" } },
                "required": ["template"]
            }),
            "ha api template TEMPLATE"
        ),
        tool(
            "ha_reload",
            "Reload YAML / config entry (G09/G19).",
            json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string" },
                    "domain": { "type": "string" },
                    "entry_id": { "type": "string" }
                },
                "required": ["mode"]
            }),
            "ha reload …"
        ),
        tool(
            "ha_restart",
            "REST Core restart DEST (G10).",
            json!({
                "type": "object",
                "properties": { "confirm": { "type": "boolean", "default": false } }
            }),
            "ha restart --confirm"
        ),
        tool(
            "ha_error_log",
            "REST error/system logs (G13a).",
            empty_schema(),
            "ha api error-log"
        ),
        tool(
            "ha_history",
            "History period (G14).",
            json!({
                "type": "object",
                "properties": {
                    "start": { "type": "string" },
                    "filter_entity_id": { "type": "string" },
                    "end_time": { "type": "string" },
                    "significant_changes_only": { "type": "boolean" },
                    "minimal_response": { "type": "boolean" }
                }
            }),
            "ha api history"
        ),
        tool(
            "ha_logbook",
            "Logbook (G14).",
            json!({
                "type": "object",
                "properties": {
                    "start": { "type": "string" },
                    "entity": { "type": "string" },
                    "end_time": { "type": "string" }
                }
            }),
            "ha api logbook"
        ),
        tool(
            "ha_sync_config",
            "Pull /config mirror.",
            json!({
                "type": "object",
                "properties": {
                    "mirror": { "type": "string" },
                    "ssh_host": { "type": "string", "default": "ha" }
                }
            }),
            "ha sync"
        ),
        tool(
            "ha_ls_config",
            "List remote /config path.",
            json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "default": "." },
                    "ssh_host": { "type": "string", "default": "ha" }
                }
            }),
            "ha ls-config"
        ),
        tool(
            "ha_push_path",
            "Push path to /config (G11).",
            json!({
                "type": "object",
                "properties": {
                    "local": { "type": "string" },
                    "remote": { "type": "string" },
                    "ssh_host": { "type": "string" },
                    "dry_run": { "type": "boolean" },
                    "force": { "type": "boolean" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["local", "remote"]
            }),
            "ha push LOCAL REMOTE"
        ),
        tool(
            "ha_deploy_component",
            "Deploy custom_components/<domain> (G12).",
            json!({
                "type": "object",
                "properties": {
                    "src": { "type": "string" },
                    "domain": { "type": "string" },
                    "ssh_host": { "type": "string" },
                    "dry_run": { "type": "boolean" },
                    "force": { "type": "boolean" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["src", "domain"]
            }),
            "ha deploy component SRC DOMAIN"
        ),
        tool(
            "ha_deploy_hacs",
            "HACS-from-tree FS deploy (G29).",
            json!({
                "type": "object",
                "properties": {
                    "src": { "type": "string" },
                    "domain": { "type": "string" },
                    "ssh_host": { "type": "string" },
                    "dry_run": { "type": "boolean" },
                    "force": { "type": "boolean" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["src", "domain"]
            }),
            "ha deploy hacs SRC DOMAIN"
        ),
        tool(
            "ha_ssh_ro",
            "SSH Supervisor RO (G25–G27).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "ssh_host": { "type": "string" },
                    "slug": { "type": "string" },
                    "lines": { "type": "integer" }
                },
                "required": ["action"]
            }),
            "ha ssh core-info|…"
        ),
        tool(
            "ha_ssh_dest",
            "SSH Supervisor DEST (G10/G26–G28). confirm required.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "ssh_host": { "type": "string" },
                    "slug": { "type": "string" },
                    "name": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ssh core-restart --confirm|…"
        ),
        tool(
            "ha_ws_send",
            "Raw WS admin command (G15).",
            json!({
                "type": "object",
                "properties": {
                    "typ": { "type": "string" },
                    "fields": { "type": "string", "default": "{}" }
                },
                "required": ["typ"]
            }),
            "ha ws send TYPE [--fields JSON|--fields-file PATH]"
        ),
        tool(
            "ha_entity_registry",
            "Entity registry (G16).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "id": { "type": "string" },
                    "updates": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws entity-registry …"
        ),
        tool(
            "ha_device_registry",
            "Device registry (G17).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "id": { "type": "string" },
                    "updates": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws device-registry …"
        ),
        tool(
            "ha_area_registry",
            "Area registry (G17).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "id": { "type": "string" },
                    "name": { "type": "string" },
                    "updates": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws area-registry …"
        ),
        tool(
            "ha_label_registry",
            "Label registry (G17).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "id": { "type": "string" },
                    "name": { "type": "string" },
                    "updates": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws label-registry …"
        ),
        tool(
            "ha_floor_registry",
            "Floor registry (G17).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "id": { "type": "string" },
                    "name": { "type": "string" },
                    "updates": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws floor-registry …"
        ),
        tool(
            "ha_config_entries",
            "Config entries (G18).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "entry_id": { "type": "string" },
                    "domain": { "type": "string" },
                    "updates": { "type": "string" },
                    "disabled_by": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws config-entries …"
        ),
        tool(
            "ha_config_flow",
            "Config flows (G18).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "handler": { "type": "string" },
                    "flow_id": { "type": "string" },
                    "extras": { "type": "string" },
                    "data": { "type": "string" }
                },
                "required": ["action"]
            }),
            "ha ws config-flow …"
        ),
        tool(
            "ha_system_log",
            "WS system_log/list (G13b).",
            empty_schema(),
            "ha ws system-log"
        ),
        tool(
            "ha_repairs",
            "Repairs issues (G24).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "domain": { "type": "string" },
                    "issue_id": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws repairs …"
        ),
        tool(
            "ha_lovelace",
            "Lovelace (G20). action=dashboards|dashboards_create|config_get|config_save|resources",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "url_path": { "type": "string" },
                    "title": { "type": "string" },
                    "icon": { "type": "string" },
                    "require_admin": { "type": "boolean" },
                    "show_in_sidebar": { "type": "boolean" },
                    "mode": { "type": "string" },
                    "config": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws lovelace dashboards|dashboards-create|config-get|config-save|resources"
        ),
        tool(
            "ha_blueprints",
            "Blueprints (G21).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "domain": { "type": "string" },
                    "path": { "type": "string" },
                    "url": { "type": "string" },
                    "yaml": { "type": "string" },
                    "source_url": { "type": "string" },
                    "allow_override": { "type": "boolean" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws blueprints …"
        ),
        tool(
            "ha_auth",
            "Auth/user admin (G32).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "name": { "type": "string" },
                    "user_id": { "type": "string" },
                    "password": { "type": "string" },
                    "extras": { "type": "string" },
                    "confirm": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws auth …"
        ),
        tool(
            "ha_supervisor_api",
            "Supervisor API GET via WS.",
            json!({
                "type": "object",
                "properties": { "endpoint": { "type": "string" } },
                "required": ["endpoint"]
            }),
            "ha ws supervisor-api /core/info"
        ),
        tool(
            "ha_assist_expose",
            "Assist exposure (G30).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string" },
                    "assistants": { "type": "array", "items": { "type": "string" } },
                    "entity_ids": { "type": "array", "items": { "type": "string" } },
                    "should_expose": { "type": "boolean" }
                },
                "required": ["action"]
            }),
            "ha ws assist-expose …"
        ),
        tool(
            "ha_validate",
            "End-to-end validate loop (G31). Returns {ok, steps[], gap_ids[]}.",
            json!({
                "type": "object",
                "properties": {
                    "apply": { "type": "string", "default": "reload" },
                    "confirm": { "type": "boolean" },
                    "push_local": { "type": "string" },
                    "push_remote": { "type": "string" },
                    "ssh_host": { "type": "string" },
                    "push_dry_run": { "type": "boolean" },
                    "push_force": { "type": "boolean" },
                    "poll_secs": { "type": "integer", "default": 60 },
                    "poll_interval_ms": { "type": "integer", "default": 2000 }
                }
            }),
            "ha validate [--apply none|reload|restart]"
        )
    ])
}

pub fn print_capabilities() {
    println!("{}", serde_json::to_string_pretty(&manifest()).unwrap());
}
