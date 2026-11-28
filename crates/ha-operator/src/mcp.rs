//! Official `rmcp` stdio MCP server (newline-delimited JSON per MCP transport spec).

use crate::api;
use crate::config::Config;
use crate::json_arg;
use crate::jobs::{self, JobStore};
use crate::mode::Mode;
use crate::safety;
use crate::ssh_ha;
use crate::sync::{self, FsPushOpts};
use crate::validate::{self, ApplyMode, ValidateOpts};
use crate::ws;
use anyhow::Result;
use rmcp::{
    ErrorData as McpError, RoleServer, ServerHandler, ServiceExt,
    handler::server::{
        router::{prompt::PromptRouter, tool::ToolRouter},
        wrapper::Parameters,
    },
    model::*,
    prompt, prompt_handler, prompt_router, schemars,
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

fn cfg() -> Result<&'static Config, McpError> {
    static CFG: OnceLock<Config> = OnceLock::new();
    if let Some(c) = CFG.get() {
        return Ok(c);
    }
    let loaded = Config::load().map_err(|e| McpError::internal_error(e.to_string(), None))?;
    let _ = CFG.set(loaded);
    Ok(CFG.get().expect("config just set"))
}

fn text_ok(text: String) -> Result<CallToolResult, McpError> {
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn text_err(err: impl std::fmt::Display) -> Result<CallToolResult, McpError> {
    Ok(CallToolResult::error(vec![ContentBlock::text(format!(
        "Error: {err}"
    ))]))
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|e| e.to_string())
}

fn map_err_string(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}

fn parse_obj(raw: Option<&str>) -> Result<Value, String> {
    json_arg::parse_obj(raw).map_err(|e| format!("{e:#}"))
}

fn default_ssh_host() -> String {
    "ha".into()
}
fn default_paths() -> Vec<String> {
    vec!["/api/".into(), "/api/config".into()]
}
fn default_ls_path() -> String {
    ".".into()
}
fn default_apply() -> String {
    "reload".into()
}
fn default_true_fields() -> String {
    "{}".into()
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ApiGetArgs {
    #[serde(default = "default_paths")]
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct StatesArgs {
    pub prefix: Option<String>,
    pub domain: Option<String>,
    pub contains: Option<String>,
    /// Max rows (0 = unlimited). Default 200.
    #[serde(default = "default_states_limit")]
    pub limit: usize,
}

fn default_states_limit() -> usize {
    200
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ApiPostArgs {
    #[serde(default)]
    pub confirm: bool,
    pub path: String,
    /// JSON object string (optional).
    pub body: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CallServiceArgs {
    #[serde(default)]
    pub confirm: bool,
    pub domain: String,
    pub service: String,
    pub data: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TemplateArgs {
    pub template: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReloadArgs {
    /// all | domain | core_config | automations | scripts | scenes | groups | template | config_entry
    pub mode: String,
    pub domain: Option<String>,
    pub entry_id: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ConfirmArgs {
    #[serde(default)]
    pub confirm: bool,
    /// When false (default), enqueue as a background job and return `{job_id,status,done,result}` immediately.
    #[serde(default)]
    pub wait: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SetModeArgs {
    /// observe | config | admin | dest
    pub mode: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct JobIdArgs {
    pub job_id: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct JobAwaitArgs {
    pub job_id: String,
    #[serde(default = "default_job_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default = "default_job_poll_ms")]
    pub poll_ms: u64,
}

fn default_job_timeout_ms() -> u64 {
    120_000
}
fn default_job_poll_ms() -> u64 {
    500
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct HistoryArgs {
    pub start: Option<String>,
    pub filter_entity_id: Option<String>,
    pub end_time: Option<String>,
    #[serde(default)]
    pub significant_changes_only: bool,
    #[serde(default)]
    pub minimal_response: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LogbookArgs {
    pub start: Option<String>,
    pub entity: Option<String>,
    pub end_time: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SyncArgs {
    #[serde(default = "default_ssh_host")]
    pub ssh_host: String,
    /// When false (default), enqueue as a background job and return `{job_id,status,done,result}` immediately.
    #[serde(default)]
    pub wait: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LsConfigArgs {
    #[serde(default = "default_ls_path")]
    pub path: String,
    #[serde(default = "default_ssh_host")]
    pub ssh_host: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PushArgs {
    pub local: String,
    pub remote: String,
    #[serde(default = "default_ssh_host")]
    pub ssh_host: String,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub confirm: bool,
    /// When false (default), enqueue as a background job and return `{job_id,status,done,result}` immediately.
    #[serde(default)]
    pub wait: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct DeployArgs {
    pub src: String,
    pub domain: String,
    #[serde(default = "default_ssh_host")]
    pub ssh_host: String,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub confirm: bool,
    /// When false (default), enqueue as a background job and return `{job_id,status,done,result}` immediately.
    #[serde(default)]
    pub wait: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SshRoArgs {
    /// core_info | core_logs | core_check | host_info | addons_list | addons_info | backups_list
    pub action: String,
    #[serde(default = "default_ssh_host")]
    pub ssh_host: String,
    pub slug: Option<String>,
    pub lines: Option<u32>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SshDestArgs {
    /// core_restart | core_update | host_reboot | os_update | backups_new | backups_restore |
    /// addons_start|stop|restart|update|install|uninstall
    pub action: String,
    #[serde(default = "default_ssh_host")]
    pub ssh_host: String,
    pub slug: Option<String>,
    pub name: Option<String>,
    #[serde(default)]
    pub confirm: bool,
    /// When false (default), enqueue as a background job and return `{job_id,status,done,result}` immediately.
    #[serde(default)]
    pub wait: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct WsSendArgs {
    #[serde(default)]
    pub confirm: bool,
    pub typ: String,
    #[serde(default = "default_true_fields")]
    pub fields: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RegistryArgs {
    /// list | get | update | remove | create | delete (subset per registry)
    pub action: String,
    pub id: Option<String>,
    pub name: Option<String>,
    pub updates: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ConfigEntriesArgs {
    /// get | get_single | update | disable
    pub action: String,
    pub entry_id: Option<String>,
    pub domain: Option<String>,
    pub updates: Option<String>,
    pub disabled_by: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ConfigFlowArgs {
    /// progress | create | step
    pub action: String,
    pub handler: Option<String>,
    pub flow_id: Option<String>,
    pub extras: Option<String>,
    pub data: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RepairsArgs {
    /// list | ignore
    pub action: String,
    pub domain: Option<String>,
    pub issue_id: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct LovelaceArgs {
    /// dashboards | dashboards_create | config_get | config_save | resources
    pub action: String,
    pub url_path: Option<String>,
    pub title: Option<String>,
    pub icon: Option<String>,
    #[serde(default)]
    pub require_admin: bool,
    #[serde(default = "default_show_in_sidebar")]
    pub show_in_sidebar: bool,
    pub mode: Option<String>,
    pub config: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

fn default_show_in_sidebar() -> bool {
    true
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct BlueprintsArgs {
    /// list | import | save | delete
    pub action: String,
    pub domain: Option<String>,
    pub path: Option<String>,
    pub url: Option<String>,
    pub yaml: Option<String>,
    pub source_url: Option<String>,
    #[serde(default)]
    pub allow_override: bool,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AuthArgs {
    /// list | create | delete | change_password
    pub action: String,
    pub name: Option<String>,
    pub user_id: Option<String>,
    pub password: Option<String>,
    pub extras: Option<String>,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SupervisorApiArgs {
    pub endpoint: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AssistExposeArgs {
    /// list | set
    pub action: String,
    pub assistants: Option<Vec<String>>,
    pub entity_ids: Option<Vec<String>>,
    #[serde(default)]
    pub should_expose: bool,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ValidateArgs {
    #[serde(default = "default_apply")]
    pub apply: String,
    #[serde(default)]
    pub confirm: bool,
    pub push_local: Option<String>,
    pub push_remote: Option<String>,
    #[serde(default = "default_ssh_host")]
    pub ssh_host: String,
    #[serde(default)]
    pub push_dry_run: bool,
    #[serde(default)]
    pub push_force: bool,
    #[serde(default = "default_poll_secs")]
    pub poll_secs: u64,
    #[serde(default = "default_poll_ms")]
    pub poll_interval_ms: u64,
    /// When false (default), enqueue as a background job and return `{job_id,status,done,result}` immediately.
    #[serde(default)]
    pub wait: bool,
}

fn default_poll_secs() -> u64 {
    60
}
fn default_poll_ms() -> u64 {
    2000
}

#[derive(Clone)]
pub struct HaServer {
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
    mode: Arc<RwLock<Mode>>,
    max_mode: Mode,
    static_tools: bool,
    jobs: JobStore,
}

#[tool_router]
impl HaServer {
    fn new(static_tools: bool, max_mode: Mode) -> Self {
        Self {
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
            mode: Arc::new(RwLock::new(Mode::Observe)),
            max_mode,
            static_tools,
            jobs: JobStore::new(),
        }
    }

    fn catalog(&self, mode: Mode) -> Vec<Tool> {
        let discovery_mode = if self.static_tools { self.max_mode } else { mode };
        self.tool_router
            .list_all()
            .into_iter()
            .filter(|tool| discovery_mode.allows(tool.name.as_ref()))
            .collect()
    }

    fn run_job_or_wait(
        &self,
        name: &str,
        wait: bool,
        work: impl FnOnce() -> Result<Value, String> + Send + 'static,
    ) -> Result<CallToolResult, McpError> {
        let job_json = self.jobs.start(name, work);
        if !wait {
            return text_ok(pretty(&job_json));
        }
        let job_id = job_json
            .get("job_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        match self.jobs.await_job(&job_id, default_job_timeout_ms(), default_job_poll_ms()) {
            Ok(job) => {
                if job.status == jobs::JobStatus::Error {
                    text_err(job.error.unwrap_or_else(|| "job failed".into()))
                } else if job.status.is_terminal() {
                    if let Some(result) = job.result {
                        text_ok(pretty(&result))
                    } else {
                        text_ok(pretty(&job.to_json()))
                    }
                } else {
                    // Timed out while still running — return job snapshot.
                    text_ok(pretty(&job.to_json()))
                }
            }
            Err(e) => text_err(e),
        }
    }

    #[tool(
        name = "ha_set_mode",
        description = "Select the execution mode for this session: observe, config, admin, or dest. Sessions start in observe."
    )]
    async fn ha_set_mode(
        &self,
        Parameters(args): Parameters<SetModeArgs>,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let Some(mode) = Mode::parse(&args.mode) else {
            return text_err(format!(
                "unknown mode '{}'; use observe|config|admin|dest",
                args.mode
            ));
        };
        if mode.rank() > self.max_mode.rank() {
            return text_err(format!(
                "The local HA_MCP_MAX_MODE setting limits this connection to '{}'.",
                self.max_mode.as_str()
            ));
        }
        let changed = {
            let mut guard = self.mode.write().unwrap();
            let changed = *guard != mode;
            *guard = mode;
            changed
        };
        if changed && !self.static_tools {
            let _ = context.peer.notify_tool_list_changed().await;
        }
        text_ok(pretty(&json!({
            "ok": true,
            "mode": mode.as_str(),
            "max_mode": self.max_mode.as_str(),
            "description": mode.description(),
            "tool_count": self.catalog(mode).len(),
            "modes": Mode::all().iter().map(|m| json!({
                "mode": m.as_str(),
                "description": m.description(),
            })).collect::<Vec<_>>(),
        })))
    }

    #[tool(
        name = "ha_job_status",
        description = "Get status of a background job started by a long tool with wait=false. Returns {job_id,status,done,result,error}."
    )]
    async fn ha_job_status(
        &self,
        Parameters(args): Parameters<JobIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        match self.jobs.get(&args.job_id) {
            Some(job) => text_ok(pretty(&job.to_json())),
            None => text_err(format!("unknown job_id: {}", args.job_id)),
        }
    }

    #[tool(
        name = "ha_job_await",
        description = "Block until a background job is done/error or timeout_ms elapses. Defaults: timeout_ms=120000, poll_ms=500. Returns {job_id,status,done,result,error}."
    )]
    async fn ha_job_await(
        &self,
        Parameters(args): Parameters<JobAwaitArgs>,
    ) -> Result<CallToolResult, McpError> {
        match self
            .jobs
            .await_job(&args.job_id, args.timeout_ms, args.poll_ms)
        {
            Ok(job) => text_ok(pretty(&job.to_json())),
            Err(e) => text_err(e),
        }
    }

    #[tool(
        name = "ha_job_list",
        description = "List in-process background jobs (newest first). Each entry: {job_id,status,done,result,error}."
    )]
    async fn ha_job_list(&self) -> Result<CallToolResult, McpError> {
        let jobs: Vec<Value> = self.jobs.list().iter().map(|j| j.to_json()).collect();
        text_ok(pretty(&json!({ "ok": true, "jobs": jobs })))
    }

    #[tool(name = "ha_api_ping", description = "Check Home Assistant connectivity and authentication with GET /api/.")]
    async fn ha_api_ping(&self) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match api::get_json(cfg, "/api/") {
            Ok(data) => text_ok(pretty(&json!({ "ok": true, "data": data }))),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_api_get",
        description = "GET one or more Home Assistant REST paths using HA_URL/HA_TOKEN from .env"
    )]
    async fn ha_api_get(
        &self,
        Parameters(args): Parameters<ApiGetArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match api::get_paths(cfg, &args.paths) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_states",
        description = "Compact GET /api/states (entity_id, state, name). Filter with prefix/domain/contains. Default limit 200. Prefer this over ha_api_get /api/states."
    )]
    async fn ha_states(
        &self,
        Parameters(args): Parameters<StatesArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match api::list_states(
            cfg,
            &api::StatesFilter {
                prefix: args.prefix.as_deref(),
                domain: args.domain.as_deref(),
                contains: args.contains.as_deref(),
                limit: if args.limit == 0 {
                    None
                } else {
                    Some(args.limit)
                },
            },
        ) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(name = "ha_api_post", description = "POST JSON to a Home Assistant REST path. Requires dest mode, HA_ALLOW_DESTRUCTIVE=1, and confirm: true.")]
    async fn ha_api_post(
        &self,
        Parameters(args): Parameters<ApiPostArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        if let Err(error) = safety::require_destructive(cfg, args.confirm) {
            return text_err(error);
        }
        let body = match parse_obj(args.body.as_deref()) {
            Ok(v) => v,
            Err(e) => return text_err(e),
        };
        match api::post_json(cfg, &args.path, Some(&body)) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_call_service",
        description = "Call a Home Assistant service with an optional JSON payload. Requires dest mode, HA_ALLOW_DESTRUCTIVE=1, and confirm: true."
    )]
    async fn ha_call_service(
        &self,
        Parameters(args): Parameters<CallServiceArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        if let Err(error) = safety::require_destructive(cfg, args.confirm) {
            return text_err(error);
        }
        let data = match args.data.as_deref() {
            None => None,
            Some(s) => match parse_obj(Some(s)) {
                Ok(v) => Some(v),
                Err(e) => return text_err(e),
            },
        };
        match api::call_service(cfg, &args.domain, &args.service, data.as_ref()) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_check_config",
        description = "Validate the YAML on disk and return the validation result without reloading Home Assistant."
    )]
    async fn ha_check_config(&self) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match api::check_config(cfg) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(name = "ha_template", description = "Render a Jinja template using Home Assistant's current state.")]
    async fn ha_template(
        &self,
        Parameters(args): Parameters<TemplateArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match api::template(cfg, &args.template) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_reload",
        description = "Reload configuration or a specific integration entry. mode=all|domain|core_config|automations|scripts|scenes|groups|template|config_entry"
    )]
    async fn ha_reload(
        &self,
        Parameters(args): Parameters<ReloadArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.mode.as_str() {
            "all" => api::reload_all(cfg),
            "domain" => match args.domain.as_deref() {
                Some(d) => api::reload_domain(cfg, d),
                None => return text_err("reload mode=domain requires domain"),
            },
            "core_config" => api::reload_core_config(cfg),
            "automations" => api::reload_automations(cfg),
            "scripts" => api::reload_scripts(cfg),
            "scenes" => api::reload_scenes(cfg),
            "groups" => api::reload_groups(cfg),
            "template" => api::reload_template(cfg),
            "config_entry" => match args.entry_id.as_deref() {
                Some(id) => api::reload_config_entry(cfg, id),
                None => return text_err("reload mode=config_entry requires entry_id"),
            },
            other => return text_err(format!("unknown reload mode '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_restart",
        description = "Restart Home Assistant Core. Requires dest mode, HA_ALLOW_DESTRUCTIVE=1, and confirm: true. Returns a job unless wait is true."
    )]
    async fn ha_restart(
        &self,
        Parameters(args): Parameters<ConfirmArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let confirm = args.confirm;
        self.run_job_or_wait("ha_restart", args.wait, move || {
            api::restart(cfg, confirm).map_err(map_err_string)
        })
    }

    #[tool(name = "ha_error_log", description = "Read the Home Assistant Core error log.")]
    async fn ha_error_log(&self) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match api::error_log(cfg) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(name = "ha_history", description = "Read entity state history for a time range.")]
    async fn ha_history(
        &self,
        Parameters(args): Parameters<HistoryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match api::history(
            cfg,
            args.start.as_deref(),
            args.filter_entity_id.as_deref(),
            args.end_time.as_deref(),
            if args.significant_changes_only {
                Some(true)
            } else {
                None
            },
            if args.minimal_response {
                Some(true)
            } else {
                None
            },
        ) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(name = "ha_logbook", description = "Read logbook entries for a time range.")]
    async fn ha_logbook(
        &self,
        Parameters(args): Parameters<LogbookArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match api::logbook(
            cfg,
            args.start.as_deref(),
            args.entity.as_deref(),
            args.end_time.as_deref(),
        ) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_sync_config",
        description = "Download /config over SSH into the local operator's configured mirror. Returns a job unless wait is true."
    )]
    async fn ha_sync_config(
        &self,
        Parameters(args): Parameters<SyncArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let mirror = cfg.mirror_dir();
        let ssh_host = args.ssh_host;
        self.run_job_or_wait("ha_sync_config", args.wait, move || {
            sync::pull_config(cfg, &ssh_host, &mirror).map_err(map_err_string)
        })
    }

    #[tool(
        name = "ha_ls_config",
        description = "Read-only list of a path under remote /config via SSH"
    )]
    async fn ha_ls_config(
        &self,
        Parameters(args): Parameters<LsConfigArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match sync::ls_config(cfg, &args.ssh_host, &args.path) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_push_path",
        description = "Upload a local file or the contents of a directory under /config over SSH. Use dry_run to preview. Protected paths require force, dest mode, HA_ALLOW_DESTRUCTIVE=1, and confirmation. Returns a job unless wait is true."
    )]
    async fn ha_push_path(
        &self,
        Parameters(args): Parameters<PushArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let opts = FsPushOpts {
            dry_run: args.dry_run,
            force: args.force,
            confirm: args.confirm,
        };
        let ssh_host = args.ssh_host;
        let local = PathBuf::from(&args.local);
        let remote = args.remote;
        self.run_job_or_wait("ha_push_path", args.wait, move || {
            sync::push_path(cfg, &ssh_host, local.as_path(), &remote, &opts)
                .map_err(map_err_string)
        })
    }

    #[tool(
        name = "ha_deploy_component",
        description = "Upload a custom component to custom_components/<domain>. Use dry_run to preview. Returns a job unless wait is true. See the deploy_component prompt for validation."
    )]
    async fn ha_deploy_component(
        &self,
        Parameters(args): Parameters<DeployArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let opts = FsPushOpts {
            dry_run: args.dry_run,
            force: args.force,
            confirm: args.confirm,
        };
        let ssh_host = args.ssh_host;
        let src = PathBuf::from(&args.src);
        let domain = args.domain;
        self.run_job_or_wait("ha_deploy_component", args.wait, move || {
            sync::deploy_component(cfg, &ssh_host, src.as_path(), &domain, &opts)
                .map_err(map_err_string)
        })
    }

    #[tool(
        name = "ha_deploy_hacs",
        description = "Upload an integration from a local checkout to custom_components/<domain> over SSH. Returns a job unless wait is true."
    )]
    async fn ha_deploy_hacs(
        &self,
        Parameters(args): Parameters<DeployArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let opts = FsPushOpts {
            dry_run: args.dry_run,
            force: args.force,
            confirm: args.confirm,
        };
        let ssh_host = args.ssh_host;
        let src = PathBuf::from(&args.src);
        let domain = args.domain;
        self.run_job_or_wait("ha_deploy_hacs", args.wait, move || {
            sync::deploy_hacs_from_tree(cfg, &ssh_host, src.as_path(), &domain, &opts)
                .map_err(map_err_string)
        })
    }

    #[tool(
        name = "ha_ssh_ro",
        description = "Read Supervisor information over SSH. action=core_info|core_logs|core_check|host_info|addons_list|addons_info|backups_list"
    )]
    async fn ha_ssh_ro(
        &self,
        Parameters(args): Parameters<SshRoArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "core_info" => ssh_ha::core_info(cfg, &args.ssh_host),
            "core_logs" => ssh_ha::core_logs(cfg, &args.ssh_host, args.lines),
            "core_check" => ssh_ha::core_check(cfg, &args.ssh_host),
            "host_info" => ssh_ha::host_info(cfg, &args.ssh_host),
            "addons_list" => ssh_ha::addons_list(cfg, &args.ssh_host),
            "addons_info" => match args.slug.as_deref() {
                Some(s) => ssh_ha::addons_info(cfg, &args.ssh_host, s),
                None => return text_err("addons_info requires slug"),
            },
            "backups_list" => ssh_ha::backups_list(cfg, &args.ssh_host),
            other => return text_err(format!("unknown ssh ro action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_ssh_dest",
        description = "Run an allowlisted destructive Supervisor command over SSH. Requires dest mode, HA_ALLOW_DESTRUCTIVE=1, and confirm: true. Returns a job unless wait is true."
    )]
    async fn ha_ssh_dest(
        &self,
        Parameters(args): Parameters<SshDestArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let host = args.ssh_host.clone();
        let c = args.confirm;
        let action = args.action.clone();
        let slug = args.slug.clone();
        let name = args.name.clone();

        // Validate action/args before enqueue so bad requests fail fast.
        match action.as_str() {
            "core_restart" | "core_update" | "host_reboot" | "os_update" | "backups_new" => {}
            "backups_restore" | "addons_start" | "addons_stop" | "addons_restart"
            | "addons_update" | "addons_install" | "addons_uninstall" => {
                if slug.is_none() {
                    return text_err(format!("{action} requires slug"));
                }
            }
            other => return text_err(format!("unknown ssh dest action '{other}'")),
        }

        self.run_job_or_wait("ha_ssh_dest", args.wait, move || {
            let out = match action.as_str() {
                "core_restart" => ssh_ha::core_restart(cfg, &host, c),
                "core_update" => ssh_ha::core_update(cfg, &host, c),
                "host_reboot" => ssh_ha::host_reboot(cfg, &host, c),
                "os_update" => ssh_ha::os_update(cfg, &host, c),
                "backups_new" => ssh_ha::backups_new(cfg, &host, name.as_deref(), c),
                "backups_restore" => {
                    ssh_ha::backups_restore(cfg, &host, slug.as_deref().unwrap(), c)
                }
                "addons_start" => ssh_ha::addons_start(cfg, &host, slug.as_deref().unwrap(), c),
                "addons_stop" => ssh_ha::addons_stop(cfg, &host, slug.as_deref().unwrap(), c),
                "addons_restart" => {
                    ssh_ha::addons_restart(cfg, &host, slug.as_deref().unwrap(), c)
                }
                "addons_update" => ssh_ha::addons_update(cfg, &host, slug.as_deref().unwrap(), c),
                "addons_install" => {
                    ssh_ha::addons_install(cfg, &host, slug.as_deref().unwrap(), c)
                }
                "addons_uninstall" => {
                    ssh_ha::addons_uninstall(cfg, &host, slug.as_deref().unwrap(), c)
                }
                other => return Err(format!("unknown ssh dest action '{other}'")),
            };
            out.map_err(map_err_string)
        })
    }

    #[tool(
        name = "ha_ws_send",
        description = "Send a raw Home Assistant WebSocket command. Requires dest mode, HA_ALLOW_DESTRUCTIVE=1, and confirm: true. Prefer a dedicated tool for supported operations."
    )]
    async fn ha_ws_send(
        &self,
        Parameters(args): Parameters<WsSendArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        if let Err(error) = safety::require_destructive(cfg, args.confirm) {
            return text_err(error);
        }
        let fields = match parse_obj(Some(&args.fields)) {
            Ok(v) => v,
            Err(e) => return text_err(e),
        };
        match ws::send_command(cfg, &args.typ, fields) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_entity_registry",
        description = "List, look up, update, or remove entities in the entity registry. Removal requires destructive authorization and confirmation."
    )]
    async fn ha_entity_registry(
        &self,
        Parameters(args): Parameters<RegistryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => ws::entity_registry_list(cfg),
            "get" => match args.id.as_deref() {
                Some(id) => ws::entity_registry_get(cfg, id),
                None => return text_err("get requires id=entity_id"),
            },
            "update" => match args.id.as_deref() {
                Some(id) => {
                    let u = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::entity_registry_update(cfg, id, u)
                }
                None => return text_err("update requires id"),
            },
            "remove" => match args.id.as_deref() {
                Some(id) => ws::entity_registry_remove(cfg, id, args.confirm),
                None => return text_err("remove requires id"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_device_registry",
        description = "List, update, or remove devices in the device registry. Removal requires destructive authorization and confirmation."
    )]
    async fn ha_device_registry(
        &self,
        Parameters(args): Parameters<RegistryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => ws::device_registry_list(cfg),
            "update" => match args.id.as_deref() {
                Some(id) => {
                    let u = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::device_registry_update(cfg, id, u)
                }
                None => return text_err("update requires id=device_id"),
            },
            "remove" => match args.id.as_deref() {
                Some(id) => ws::device_registry_remove(cfg, id, args.confirm),
                None => return text_err("remove requires id"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_area_registry",
        description = "Manage areas in the Home Assistant registry. action=list|create|update|delete"
    )]
    async fn ha_area_registry(
        &self,
        Parameters(args): Parameters<RegistryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => ws::area_registry_list(cfg),
            "create" => match args.name.as_deref() {
                Some(n) => {
                    let extras = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::area_registry_create(cfg, n, extras)
                }
                None => return text_err("create requires name"),
            },
            "update" => match args.id.as_deref() {
                Some(id) => {
                    let u = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::area_registry_update(cfg, id, u)
                }
                None => return text_err("update requires id"),
            },
            "delete" => match args.id.as_deref() {
                Some(id) => ws::area_registry_delete(cfg, id, args.confirm),
                None => return text_err("delete requires id"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_label_registry",
        description = "Manage labels in the Home Assistant registry. action=list|create|update|delete"
    )]
    async fn ha_label_registry(
        &self,
        Parameters(args): Parameters<RegistryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => ws::label_registry_list(cfg),
            "create" => match args.name.as_deref() {
                Some(n) => {
                    let extras = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::label_registry_create(cfg, n, extras)
                }
                None => return text_err("create requires name"),
            },
            "update" => match args.id.as_deref() {
                Some(id) => {
                    let u = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::label_registry_update(cfg, id, u)
                }
                None => return text_err("update requires id"),
            },
            "delete" => match args.id.as_deref() {
                Some(id) => ws::label_registry_delete(cfg, id, args.confirm),
                None => return text_err("delete requires id"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_floor_registry",
        description = "Manage floors in the Home Assistant registry. action=list|create|update|delete"
    )]
    async fn ha_floor_registry(
        &self,
        Parameters(args): Parameters<RegistryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => ws::floor_registry_list(cfg),
            "create" => match args.name.as_deref() {
                Some(n) => {
                    let extras = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::floor_registry_create(cfg, n, extras)
                }
                None => return text_err("create requires name"),
            },
            "update" => match args.id.as_deref() {
                Some(id) => {
                    let u = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::floor_registry_update(cfg, id, u)
                }
                None => return text_err("update requires id"),
            },
            "delete" => match args.id.as_deref() {
                Some(id) => ws::floor_registry_delete(cfg, id, args.confirm),
                None => return text_err("delete requires id"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_config_entries",
        description = "Inspect or change integration entries. action=get|get_single|update|disable. Disabling requires destructive authorization and confirmation."
    )]
    async fn ha_config_entries(
        &self,
        Parameters(args): Parameters<ConfigEntriesArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "get" => ws::config_entries_get(cfg, args.domain.as_deref()),
            "get_single" => match args.entry_id.as_deref() {
                Some(id) => ws::config_entries_get_single(cfg, id),
                None => return text_err("get_single requires entry_id"),
            },
            "update" => match args.entry_id.as_deref() {
                Some(id) => {
                    let u = match parse_obj(args.updates.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::config_entries_update(cfg, id, u)
                }
                None => return text_err("update requires entry_id"),
            },
            "disable" => match args.entry_id.as_deref() {
                Some(id) => {
                    ws::config_entries_disable(cfg, id, args.disabled_by.as_deref(), args.confirm)
                }
                None => return text_err("disable requires entry_id"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_config_flow",
        description = "Inspect, start, or advance an integration setup flow. action=progress|create|step"
    )]
    async fn ha_config_flow(
        &self,
        Parameters(args): Parameters<ConfigFlowArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "progress" => ws::config_entries_flow_progress(cfg),
            "create" => match args.handler.as_deref() {
                Some(h) => {
                    let extras = match parse_obj(args.extras.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::config_entries_flow_create(cfg, h, extras)
                }
                None => return text_err("create requires handler"),
            },
            "step" => match args.flow_id.as_deref() {
                Some(id) => {
                    let data = match args.data.as_deref() {
                        None => None,
                        Some(s) => match parse_obj(Some(s)) {
                            Ok(v) => Some(v),
                            Err(e) => return text_err(e),
                        },
                    };
                    ws::config_entries_flow_step(cfg, id, data)
                }
                None => return text_err("step requires flow_id"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(name = "ha_system_log", description = "Read Home Assistant's structured system log over WebSocket.")]
    async fn ha_system_log(&self) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match ws::system_log_list(cfg) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_repairs",
        description = "List or ignore Repairs issues. Ignoring requires destructive authorization and confirmation."
    )]
    async fn ha_repairs(
        &self,
        Parameters(args): Parameters<RepairsArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => ws::repairs_list_issues(cfg),
            "ignore" => match (args.domain.as_deref(), args.issue_id.as_deref()) {
                (Some(d), Some(i)) => ws::repairs_ignore_issue(cfg, d, i, args.confirm),
                _ => return text_err("ignore requires domain + issue_id"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_lovelace",
        description = "List or manage Lovelace dashboards, configuration, and resources. action=dashboards|dashboards_create|config_get|config_save|resources"
    )]
    async fn ha_lovelace(
        &self,
        Parameters(args): Parameters<LovelaceArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "dashboards" => ws::lovelace_dashboards_list(cfg),
            "dashboards_create" => match (args.url_path.as_deref(), args.title.as_deref()) {
                (Some(path), Some(title)) => ws::lovelace_dashboards_create(
                    cfg,
                    path,
                    title,
                    args.icon.as_deref(),
                    args.require_admin,
                    args.show_in_sidebar,
                    args.mode.as_deref(),
                ),
                _ => return text_err("dashboards_create requires url_path + title"),
            },
            "config_get" => ws::lovelace_config_get(cfg, args.url_path.as_deref()),
            "config_save" => match args.config.as_deref() {
                Some(c) => {
                    let config = match parse_obj(Some(c)) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::lovelace_config_save(cfg, config, args.url_path.as_deref(), args.confirm)
                }
                None => return text_err("config_save requires config JSON"),
            },
            "resources" => ws::lovelace_resources_list(cfg),
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_blueprints",
        description = "Manage Home Assistant blueprints. action=list|import|save|delete. Saving or deleting requires destructive authorization and confirmation."
    )]
    async fn ha_blueprints(
        &self,
        Parameters(args): Parameters<BlueprintsArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => match args.domain.as_deref() {
                Some(d) => ws::blueprints_list(cfg, d),
                None => return text_err("list requires domain"),
            },
            "import" => match args.url.as_deref() {
                Some(u) => ws::blueprints_import(cfg, u),
                None => return text_err("import requires url"),
            },
            "save" => match (args.domain.as_deref(), args.path.as_deref(), args.yaml.as_deref()) {
                (Some(d), Some(p), Some(y)) => ws::blueprints_save(
                    cfg,
                    d,
                    p,
                    y,
                    args.source_url.as_deref(),
                    args.allow_override,
                    args.confirm,
                ),
                _ => return text_err("save requires domain, path, yaml"),
            },
            "delete" => match (args.domain.as_deref(), args.path.as_deref()) {
                (Some(d), Some(p)) => ws::blueprints_delete(cfg, d, p, args.confirm),
                _ => return text_err("delete requires domain + path"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_auth",
        description = "Manage Home Assistant users. action=list|create|delete|change_password. Changes require destructive authorization and confirmation."
    )]
    async fn ha_auth(
        &self,
        Parameters(args): Parameters<AuthArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => ws::auth_list(cfg),
            "create" => match args.name.as_deref() {
                Some(n) => {
                    let extras = match parse_obj(args.extras.as_deref()) {
                        Ok(v) => v,
                        Err(e) => return text_err(e),
                    };
                    ws::auth_create(cfg, n, extras, args.confirm)
                }
                None => return text_err("create requires name"),
            },
            "delete" => match args.user_id.as_deref() {
                Some(id) => ws::auth_delete(cfg, id, args.confirm),
                None => return text_err("delete requires user_id"),
            },
            "change_password" => match (args.user_id.as_deref(), args.password.as_deref()) {
                (Some(id), Some(pw)) => ws::auth_change_password(cfg, id, pw, args.confirm),
                _ => return text_err("change_password requires user_id + password"),
            },
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_supervisor_api",
        description = "Read a Supervisor API path through Home Assistant's WebSocket proxy. The endpoint must start with /."
    )]
    async fn ha_supervisor_api(
        &self,
        Parameters(args): Parameters<SupervisorApiArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        match ws::supervisor_api_get(cfg, &args.endpoint) {
            Ok(out) => text_ok(pretty(&out)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_assist_expose",
        description = "List or change which entities an assistant can access. action=list|set. See docs/PLAYBOOKS.md if the API is unavailable."
    )]
    async fn ha_assist_expose(
        &self,
        Parameters(args): Parameters<AssistExposeArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let out = match args.action.as_str() {
            "list" => ws::assist_expose_list(cfg),
            "set" => {
                let assistants = args.assistants.unwrap_or_default();
                let entities = args.entity_ids.unwrap_or_default();
                let a: Vec<&str> = assistants.iter().map(String::as_str).collect();
                let e: Vec<&str> = entities.iter().map(String::as_str).collect();
                ws::assist_expose_entities(cfg, &a, &e, args.should_expose)
            }
            other => return text_err(format!("unknown action '{other}'")),
        };
        match out {
            Ok(v) => text_ok(pretty(&v)),
            Err(e) => text_err(format!("{e:#}")),
        }
    }

    #[tool(
        name = "ha_validate",
        description = "Optionally upload files, validate the YAML, then reload or restart only as requested. Restart requires dest mode and destructive confirmation. A dry run skips applying changes. Returns a job unless wait is true."
    )]
    async fn ha_validate(
        &self,
        Parameters(args): Parameters<ValidateArgs>,
    ) -> Result<CallToolResult, McpError> {
        let cfg = cfg()?;
        let apply = match validate::parse_apply(&args.apply) {
            Ok(a) => a,
            Err(e) => return text_err(format!("{e:#}")),
        };
        if args.push_local.is_some() != args.push_remote.is_some() {
            return text_err("push_local and push_remote must be used together");
        }
        if apply == ApplyMode::Restart
            && !args.push_dry_run
            && *self.mode.read().unwrap() != Mode::Dest
        {
            return text_err("Restart requires dest mode. If authorized, call ha_set_mode with mode 'dest' before retrying.");
        }
        let opts = ValidateOpts {
            apply,
            confirm: args.confirm,
            push_local: args.push_local.map(PathBuf::from),
            push_remote: args.push_remote,
            ssh_host: args.ssh_host,
            push_dry_run: args.push_dry_run,
            push_force: args.push_force,
            poll_secs: args.poll_secs,
            poll_interval_ms: args.poll_interval_ms,
        };
        self.run_job_or_wait("ha_validate", args.wait, move || {
            validate::run(cfg, &opts).map_err(map_err_string)
        })
    }
}

#[prompt_router]
impl HaServer {
    #[prompt(
        name = "validate_loop",
        description = "Review, upload, validate, apply, and verify a configuration change."
    )]
    async fn validate_loop(&self) -> Vec<PromptMessage> {
        vec![PromptMessage::new_text(
            Role::User,
            "Follow the Home Assistant validate loop (docs/PLAYBOOKS.md G31):\n\
1. Edit configuration locally and review the diff.\n\
2. ha_set_mode config (or higher).\n\
3. Push with ha_push_path (or ha_deploy_*), wait=true or poll ha_job_*.\n\
4. ha_check_config — fix errors before applying.\n\
5. ha_reload (YAML) or ha_restart (DEST: mode dest + HA_ALLOW_DESTRUCTIVE=1 + confirm).\n\
6. Verify with HA GetLiveContext / ha_states / ha_api_get / ha_error_log / ha_system_log.\n\
Prefer ha_validate for the automated check→apply→poll→logs path.",
        )]
    }

    #[prompt(
        name = "deploy_component",
        description = "Prepare, deploy, and verify a custom component."
    )]
    async fn deploy_component(&self) -> Vec<PromptMessage> {
        vec![PromptMessage::new_text(
            Role::User,
            "Deploy a Home Assistant custom component carefully:\n\
1. Prefer a Supervisor backup before overwriting live custom_components.\n\
2. ha_set_mode config (dest if restart via ha_restart/ha_ssh_dest).\n\
3. ha_deploy_component or ha_deploy_hacs with dry_run first; then real push (job wait=false OK).\n\
4. ha_check_config; then Core restart (DEST policy: HA_ALLOW_DESTRUCTIVE=1 + confirm:true).\n\
5. Verify entities via GetLiveContext / REST; check ha_error_log and ha_system_log.\n\
Never hand-edit .storage; never casually push secrets.yaml.",
        )]
    }

    #[prompt(
        name = "choose_mode",
        description = "When to use observe vs config vs admin vs dest MCP modes"
    )]
    async fn choose_mode(&self) -> Vec<PromptMessage> {
        vec![PromptMessage::new_text(
            Role::User,
            "Use ha_set_mode to select the execution mode:\n\
- observe (default): REST reads, logs, and remote directory listings.\n\
- config: mirror sync, deployment, configuration validation, templates, and reloads.\n\
- admin: registries, integration flows, dashboards, blueprints, user settings, and SSH diagnostics.\n\
- dest: restart, destructive Supervisor commands, raw REST writes, service calls, and raw WebSocket commands. These require HA_ALLOW_DESTRUCTIVE=1 and explicit confirmation.\n\
The operator sets the maximum mode in HA_MCP_MAX_MODE. Static discovery lists tools through that maximum at startup.",
        )]
    }
}

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for HaServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .enable_prompts()
                .build(),
        )
        .with_server_info(Implementation::new("ha-operator", env!("CARGO_PKG_VERSION")))
        .with_instructions(
            "HA Operator manages Home Assistant configuration, dashboards, registries, and Supervisor over REST, WebSocket, and SSH.\n\
Execution starts in observe. Call ha_set_mode before tools that require config, admin or dest. HA_MCP_MAX_MODE caps the connection. HA_OPERATOR_STATIC_CATALOG=1 lists tools through that maximum at startup.\n\
Long tools (sync/push/deploy/restart/validate/ssh_dest) default to wait=false and return a job {job_id,status,done,result}; use ha_job_status / ha_job_await / ha_job_list.\n\
Restart, destructive Supervisor commands, raw REST writes, arbitrary service calls, and raw WebSocket commands require dest mode, HA_ALLOW_DESTRUCTIVE=1, and confirm:true.\n\
Use the validate_loop, deploy_component, and choose_mode prompts or see docs/PLAYBOOKS.md.\n\
Set HA_OPERATOR_ROOT to the checkout containing the local .env. Start diagnostics with ha_api_ping."
                .to_string(),
        )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let mode = *self.mode.read().unwrap();
        Ok(ListToolsResult {
            tools: self.catalog(mode),
            next_cursor: None,
            meta: None,
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let mode = *self.mode.read().unwrap();
        if !mode.allows(&request.name) && self.tool_router.get(&request.name).is_some() {
            let required = Mode::required_for(&request.name).as_str();
            return text_err(format!(
                "Tool '{}' requires mode '{required}'. Current mode is '{}'. If authorized, call ha_set_mode with mode '{required}' before retrying.",
                request.name,
                mode.as_str(),
            ));
        }
        if let Some(arguments) = &request.arguments {
            if arguments
                .get("ssh_host")
                .is_some_and(|host| host.as_str() != Some("ha"))
            {
                return text_err("MCP uses the operator's OpenSSH alias 'ha'.");
            }
            let force_key = match request.name.as_ref() {
                "ha_push_path" | "ha_deploy_component" | "ha_deploy_hacs" => Some("force"),
                "ha_validate" => Some("push_force"),
                _ => None,
            };
            if mode != Mode::Dest
                && force_key.and_then(|key| arguments.get(key)) == Some(&Value::Bool(true))
            {
                return text_err("Forcing a file upload requires dest mode.");
            }
        }
        let tcc = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        self.tool_router.call(tcc).await
    }
}

pub(crate) fn available_tools() -> Vec<Tool> {
    HaServer::tool_router().list_all()
}

/// Run MCP over stdio (NDJSON). Blocks until stdin closes.
pub async fn serve_stdio() -> Result<()> {
    cfg().map_err(|error| anyhow::anyhow!("loading Home Assistant settings: {error:?}"))?;
    let setting = std::env::var("HA_MCP_MAX_MODE").unwrap_or_else(|_| "observe".into());
    let max_mode = Mode::parse(&setting).ok_or_else(|| {
        anyhow::anyhow!("HA_MCP_MAX_MODE must be observe, config, admin, or dest")
    })?;
    let static_tools = std::env::var("HA_OPERATOR_STATIC_CATALOG")
        .or_else(|_| std::env::var("CURSOR_HA_MCP_STATIC_TOOLS"))
        .is_ok_and(|value| value == "1");
    let service = HaServer::new(static_tools, max_mode)
        .serve(stdio())
        .await
        .map_err(|e| anyhow::anyhow!("rmcp stdio serve failed: {e:?}"))?;
    service
        .waiting()
        .await
        .map_err(|e| anyhow::anyhow!("rmcp waiting failed: {e:?}"))?;
    Ok(())
}
