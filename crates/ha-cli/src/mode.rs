//! MCP tool visibility modes — tools appear/disappear by operational context.

use std::collections::HashSet;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Read-only observe + meta (safest default).
    #[default]
    Observe,
    /// Observe + config change / validate / reload (no DEST).
    Config,
    /// Config + registries, flows, lovelace, blueprints, SSH RO.
    Admin,
    /// Admin + DEST (restart, backups restore, host update, auth mutate).
    Dest,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "observe" | "ro" | "read" => Some(Self::Observe),
            "config" | "cfg" => Some(Self::Config),
            "admin" => Some(Self::Admin),
            "dest" | "destructive" => Some(Self::Dest),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Observe => "observe",
            Self::Config => "config",
            Self::Admin => "admin",
            Self::Dest => "dest",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Observe => {
                "Read-only: live GET, logs, and remote directory listings."
            }
            Self::Config => {
                "Config edits: sync, push, deploy, check_config, template, reload, and validate."
            }
            Self::Admin => {
                "Admin: registries, config entries/flows, lovelace, blueprints, and SSH diagnostics."
            }
            Self::Dest => {
                "Destructive: restart, SSH DEST, backup restore, auth mutate, registry deletes. Requires HA_ALLOW_DESTRUCTIVE=1 + confirm."
            }
        }
    }

    /// Minimum mode required for a tool. Meta tools always allowed at Observe+.
    pub fn required_for(tool: &str) -> Self {
        if META.contains(tool) {
            return Self::Observe;
        }
        if DEST_TOOLS.contains(tool) {
            return Self::Dest;
        }
        if ADMIN_TOOLS.contains(tool) {
            return Self::Admin;
        }
        if OBSERVE_TOOLS.contains(tool) {
            return Self::Observe;
        }
        if CONFIG_TOOLS.contains(tool) {
            return Self::Config;
        }
        Self::Admin
    }

    pub fn allows(self, tool: &str) -> bool {
        self.rank() >= Self::required_for(tool).rank()
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Observe => 0,
            Self::Config => 1,
            Self::Admin => 2,
            Self::Dest => 3,
        }
    }

    pub fn all() -> &'static [Mode] {
        &[Self::Observe, Self::Config, Self::Admin, Self::Dest]
    }
}

fn set(names: &[&'static str]) -> HashSet<&'static str> {
    names.iter().copied().collect()
}

static META: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    set(&[
        "ha_set_mode",
        "ha_job_status",
        "ha_job_await",
        "ha_job_list",
        "ha_api_ping",
    ])
});

static OBSERVE_TOOLS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    set(&[
        "ha_api_get",
        "ha_states",
        "ha_error_log",
        "ha_history",
        "ha_logbook",
        "ha_ls_config",
        "ha_system_log",
        "ha_supervisor_api",
        // list/get actions; mutate still gated inside tool + DEST mode for deletes
    ])
});

static CONFIG_TOOLS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    set(&[
        "ha_sync_config",
        "ha_check_config",
        "ha_template",
        "ha_reload",
        "ha_push_path",
        "ha_deploy_component",
        "ha_deploy_hacs",
        "ha_validate",
    ])
});

static ADMIN_TOOLS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    set(&[
        "ha_repairs",
        "ha_assist_expose",
        "ha_entity_registry",
        "ha_device_registry",
        "ha_area_registry",
        "ha_label_registry",
        "ha_floor_registry",
        "ha_config_entries",
        "ha_ssh_ro",
        "ha_config_flow",
        "ha_lovelace",
        "ha_blueprints",
        "ha_auth",
    ])
});

static DEST_TOOLS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    set(&[
        "ha_restart",
        "ha_ssh_dest",
        "ha_api_post",
        "ha_call_service",
        "ha_ws_send",
    ])
});
