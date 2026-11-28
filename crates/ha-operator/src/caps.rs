//! Machine-readable CLI and MCP capability manifest.

use crate::{mcp, mode::Mode};
use serde_json::{json, Value};

pub fn manifest() -> Value {
    let mut tools = mcp::available_tools();
    tools.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    let tools: Vec<Value> = tools
        .into_iter()
        .map(|tool| {
            let name = tool.name.as_ref();
            let mut entry = serde_json::to_value(&tool).expect("serializable MCP tool");
            entry["requiredMode"] = json!(Mode::required_for(name).as_str());
            if let Some(command) = cli_example(name) {
                entry["cli"] = json!(command);
            }
            entry
        })
        .collect();

    json!({
        // Legacy identifier for consumers of the original manifest.
        "protocol": "cursor-ha/v1",
        "name": "ha-operator",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Home Assistant administration over REST, WebSocket, and SSH",
        "instructions": "Use ha-operator --help for the CLI or ha-operator mcp for stdio. This manifest describes all tools. Installed MCP connections list tools by mode and HA_MCP_MAX_MODE.",
        "tools": tools,
        "cli": {
            "capabilities": "ha-operator capabilities",
            "api": "ha-operator api get|ping|post|call-service|states|check-config|template|error-log|history|logbook",
            "reload": "ha-operator reload all|domain|core-config|automations|scripts|scenes|groups|template|config-entry",
            "restart": "ha-operator restart --confirm",
            "sync": "ha-operator sync [--mirror PATH]",
            "ls_config": "ha-operator ls-config [RELPATH]",
            "push": "ha-operator push LOCAL REMOTE [--dry-run] [--force --confirm]",
            "deploy": "ha-operator deploy component|hacs SRC DOMAIN",
            "ssh": "ha-operator ssh core-info|core-logs|core-check|core-restart|…|addons|backups-*|host-*|os-update",
            "ws": "ha-operator ws send|entity-registry|device-registry|area-registry|…|assist-expose",
            "validate": "ha-operator validate [--apply none|reload|restart] [--confirm]",
            "mcp": "ha-operator mcp"
        }
    })
}

fn cli_example(tool_name: &str) -> Option<&'static str> {
    match tool_name {
        "ha_api_get" => Some("ha-operator api get [paths...]"),
        "ha_states" => Some("ha-operator api states [--prefix] [--domain] [--contains] [--limit]"),
        "ha_api_ping" => Some("ha-operator api ping"),
        "ha_api_post" => Some("ha-operator api post PATH [--body JSON|--body-file PATH] --confirm"),
        "ha_call_service" => Some("ha-operator api call-service DOMAIN SERVICE [--data JSON|--data-file PATH] --confirm"),
        "ha_check_config" => Some("ha-operator api check-config"),
        "ha_template" => Some("ha-operator api template TEMPLATE"),
        "ha_reload" => Some("ha-operator reload …"),
        "ha_restart" => Some("ha-operator restart --confirm"),
        "ha_error_log" => Some("ha-operator api error-log"),
        "ha_history" => Some("ha-operator api history"),
        "ha_logbook" => Some("ha-operator api logbook"),
        "ha_sync_config" => Some("ha-operator sync"),
        "ha_ls_config" => Some("ha-operator ls-config"),
        "ha_push_path" => Some("ha-operator push LOCAL REMOTE"),
        "ha_deploy_component" => Some("ha-operator deploy component SRC DOMAIN"),
        "ha_deploy_hacs" => Some("ha-operator deploy hacs SRC DOMAIN"),
        "ha_ssh_ro" => Some("ha-operator ssh core-info|…"),
        "ha_ssh_dest" => Some("ha-operator ssh core-restart --confirm|…"),
        "ha_ws_send" => Some("ha-operator ws send TYPE [--fields JSON|--fields-file PATH] --confirm"),
        "ha_entity_registry" => Some("ha-operator ws entity-registry …"),
        "ha_device_registry" => Some("ha-operator ws device-registry …"),
        "ha_area_registry" => Some("ha-operator ws area-registry …"),
        "ha_label_registry" => Some("ha-operator ws label-registry …"),
        "ha_floor_registry" => Some("ha-operator ws floor-registry …"),
        "ha_config_entries" => Some("ha-operator ws config-entries …"),
        "ha_config_flow" => Some("ha-operator ws config-flow …"),
        "ha_system_log" => Some("ha-operator ws system-log"),
        "ha_repairs" => Some("ha-operator ws repairs …"),
        "ha_lovelace" => Some("ha-operator ws lovelace dashboards|dashboards-create|config-get|config-save|resources"),
        "ha_blueprints" => Some("ha-operator ws blueprints …"),
        "ha_auth" => Some("ha-operator ws auth …"),
        "ha_supervisor_api" => Some("ha-operator ws supervisor-api /core/info"),
        "ha_assist_expose" => Some("ha-operator ws assist-expose …"),
        "ha_validate" => Some("ha-operator validate [--apply none|reload|restart]"),
        _ => None,
    }
}

pub fn print_capabilities() {
    println!("{}", serde_json::to_string_pretty(&manifest()).unwrap());
}
