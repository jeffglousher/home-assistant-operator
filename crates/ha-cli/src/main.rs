//! Agentic Home Assistant operator CLI.
//!
//! On open with no subcommand, prints a machine-readable capability manifest
//! (MCP-style tool list) to stdout so agents can discover what to call.

mod api;
mod caps;
mod config;
mod jobs;
mod json_arg;
mod mcp;
mod mode;
mod safety;
mod ssh_bin;
mod ssh_ha;
mod sync;
mod validate;
mod ws;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "ha",
    about = "Cursor↔HA operator CLI (REST, FS, SSH, WS, validate, MCP)",
    long_about = "Agent-first CLI. With no subcommand, prints a JSON capability \
manifest (tools + schemas) to stdout — same discovery surface as MCP tools/list. \
Run `ha mcp` for a full JSON-RPC MCP stdio server. DEST ops need \
HA_ALLOW_DESTRUCTIVE=1 and --confirm. See docs/PLAYBOOKS.md.",
    version,
    disable_help_subcommand = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print capability manifest (default when no subcommand).
    #[command(visible_alias = "describe", visible_alias = "tools")]
    Capabilities,

    /// Home Assistant REST helpers.
    Api {
        #[command(subcommand)]
        action: ApiCmd,
    },

    /// YAML / integration reload helpers.
    Reload {
        #[command(subcommand)]
        action: ReloadCmd,
    },

    /// REST Core restart (DEST).
    Restart {
        #[arg(long)]
        confirm: bool,
    },

    /// Pull /config into local gitignored mirror.
    Sync {
        #[arg(long, env = "HA_CONFIG_MIRROR")]
        mirror: Option<PathBuf>,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
    },

    /// Read-only remote listing under /config via SSH.
    #[command(name = "ls-config")]
    LsConfig {
        #[arg(default_value = ".")]
        path: String,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
    },

    /// Copy a local file or directory contents to /config/<remote> over SSH.
    Push {
        local: PathBuf,
        /// Path relative to /config.
        remote: String,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        confirm: bool,
    },

    /// Deploy custom_components/<domain> (or HACS-from-tree).
    Deploy {
        #[command(subcommand)]
        action: DeployCmd,
    },

    /// Supervisor `ha` CLI over SSH.
    #[command(name = "ssh", visible_alias = "supervisor")]
    Ssh {
        #[command(subcommand)]
        action: SshCmd,
    },

    /// WebSocket admin helpers.
    Ws {
        #[command(subcommand)]
        action: WsCmd,
    },

    /// End-to-end validate loop (G31).
    Validate {
        /// Apply mode: none | reload | restart
        #[arg(long, default_value = "reload")]
        apply: String,
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        push_local: Option<PathBuf>,
        #[arg(long)]
        push_remote: Option<String>,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        push_dry_run: bool,
        #[arg(long)]
        push_force: bool,
        #[arg(long, default_value_t = 60)]
        poll_secs: u64,
        #[arg(long, default_value_t = 2000)]
        poll_interval_ms: u64,
    },

    /// Speak MCP JSON-RPC over stdio (initialize → tools/list broadcast).
    Mcp,
}

#[derive(Debug, Subcommand)]
enum ApiCmd {
    Get {
        #[arg(default_values = ["/api/", "/api/config"])]
        paths: Vec<String>,
    },
    Ping,
    Post {
        path: String,
        /// JSON body (default `{}`). `@path` or `-` also accepted.
        #[arg(long)]
        body: Option<String>,
        /// Read body from a file (PowerShell-safe; prefer this over inline JSON).
        #[arg(long)]
        body_file: Option<PathBuf>,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "call-service")]
    CallService {
        domain: String,
        service: String,
        #[arg(long)]
        data: Option<String>,
        /// Read service data from a file (PowerShell-safe).
        #[arg(long)]
        data_file: Option<PathBuf>,
        #[arg(long)]
        confirm: bool,
    },
    /// Compact entity list from GET /api/states (prefer over `api get /api/states`).
    States {
        /// Match entity_id prefix, e.g. `cover.living`.
        #[arg(long)]
        prefix: Option<String>,
        /// Domain only, e.g. `cover`.
        #[arg(long)]
        domain: Option<String>,
        /// Substring on entity_id or friendly name.
        #[arg(long)]
        contains: Option<String>,
        /// Max rows returned (0 = unlimited). Default 200.
        #[arg(long, default_value_t = 200)]
        limit: usize,
    },
    #[command(name = "check-config")]
    CheckConfig,
    Template {
        template: String,
    },
    #[command(name = "error-log")]
    ErrorLog,
    History {
        #[arg(long)]
        start: Option<String>,
        #[arg(long)]
        filter_entity_id: Option<String>,
        #[arg(long)]
        end_time: Option<String>,
        #[arg(long)]
        significant_changes_only: bool,
        #[arg(long)]
        minimal_response: bool,
    },
    Logbook {
        #[arg(long)]
        start: Option<String>,
        #[arg(long)]
        entity: Option<String>,
        #[arg(long)]
        end_time: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum ReloadCmd {
    All,
    Domain {
        domain: String,
    },
    #[command(name = "core-config")]
    CoreConfig,
    Automations,
    Scripts,
    Scenes,
    Groups,
    Template,
    #[command(name = "config-entry")]
    ConfigEntry {
        entry_id: String,
    },
}

#[derive(Debug, Subcommand)]
enum DeployCmd {
    Component {
        src: PathBuf,
        domain: String,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        confirm: bool,
    },
    Hacs {
        src: PathBuf,
        domain: String,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum SshCmd {
    #[command(name = "core-info")]
    CoreInfo {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
    },
    #[command(name = "core-logs")]
    CoreLogs {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        lines: Option<u32>,
    },
    #[command(name = "core-check")]
    CoreCheck {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
    },
    #[command(name = "core-restart")]
    CoreRestart {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "core-update")]
    CoreUpdate {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "host-info")]
    HostInfo {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
    },
    #[command(name = "host-reboot")]
    HostReboot {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "os-update")]
    OsUpdate {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "addons-list")]
    AddonsList {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
    },
    #[command(name = "addons-info")]
    AddonsInfo {
        slug: String,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
    },
    #[command(name = "addons")]
    Addons {
        action: AddonAction,
        slug: String,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "backups-list")]
    BackupsList {
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
    },
    #[command(name = "backups-new")]
    BackupsNew {
        #[arg(long)]
        name: Option<String>,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "backups-restore")]
    BackupsRestore {
        slug: String,
        #[arg(long, env = "HA_SSH_HOST_ALIAS", default_value = "ha")]
        ssh_host: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AddonAction {
    Start,
    Stop,
    Restart,
    Update,
    Install,
    Uninstall,
}

#[derive(Debug, Subcommand)]
enum WsCmd {
    Send {
        /// WS command type, e.g. config/entity_registry/list
        typ: String,
        /// JSON fields object (default `{}`). `@path` or `-` also accepted.
        #[arg(long, default_value = "{}")]
        fields: String,
        /// Read fields from a file (PowerShell-safe; prefer this over inline JSON).
        #[arg(long)]
        fields_file: Option<PathBuf>,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "entity-registry")]
    EntityRegistry {
        #[command(subcommand)]
        action: EntityRegCmd,
    },
    #[command(name = "device-registry")]
    DeviceRegistry {
        #[command(subcommand)]
        action: DeviceRegCmd,
    },
    #[command(name = "area-registry")]
    AreaRegistry {
        #[command(subcommand)]
        action: AreaRegCmd,
    },
    #[command(name = "label-registry")]
    LabelRegistry {
        #[command(subcommand)]
        action: LabelRegCmd,
    },
    #[command(name = "floor-registry")]
    FloorRegistry {
        #[command(subcommand)]
        action: FloorRegCmd,
    },
    #[command(name = "config-entries")]
    ConfigEntries {
        #[command(subcommand)]
        action: ConfigEntriesCmd,
    },
    #[command(name = "config-flow")]
    ConfigFlow {
        #[command(subcommand)]
        action: ConfigFlowCmd,
    },
    #[command(name = "system-log")]
    SystemLog,
    Repairs {
        #[command(subcommand)]
        action: RepairsCmd,
    },
    Lovelace {
        #[command(subcommand)]
        action: LovelaceCmd,
    },
    Blueprints {
        #[command(subcommand)]
        action: BlueprintsCmd,
    },
    Auth {
        #[command(subcommand)]
        action: AuthCmd,
    },
    #[command(name = "supervisor-api")]
    SupervisorApi { endpoint: String },
    #[command(name = "assist-expose")]
    AssistExpose {
        #[command(subcommand)]
        action: AssistCmd,
    },
}

#[derive(Debug, Subcommand)]
enum EntityRegCmd {
    List,
    Get {
        entity_id: String,
    },
    Update {
        entity_id: String,
        #[arg(long, default_value = "{}")]
        updates: String,
    },
    Remove {
        entity_id: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum DeviceRegCmd {
    List,
    Update {
        device_id: String,
        #[arg(long, default_value = "{}")]
        updates: String,
    },
    Remove {
        device_id: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AreaRegCmd {
    List,
    Create {
        name: String,
        #[arg(long, default_value = "{}")]
        extras: String,
    },
    Update {
        area_id: String,
        #[arg(long, default_value = "{}")]
        updates: String,
    },
    Delete {
        area_id: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum LabelRegCmd {
    List,
    Create {
        name: String,
        #[arg(long, default_value = "{}")]
        extras: String,
    },
    Update {
        label_id: String,
        #[arg(long, default_value = "{}")]
        updates: String,
    },
    Delete {
        label_id: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum FloorRegCmd {
    List,
    Create {
        name: String,
        #[arg(long, default_value = "{}")]
        extras: String,
    },
    Update {
        floor_id: String,
        #[arg(long, default_value = "{}")]
        updates: String,
    },
    Delete {
        floor_id: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigEntriesCmd {
    Get {
        #[arg(long)]
        domain: Option<String>,
    },
    #[command(name = "get-single")]
    GetSingle { entry_id: String },
    Update {
        entry_id: String,
        #[arg(long, default_value = "{}")]
        updates: String,
    },
    Disable {
        entry_id: String,
        #[arg(long)]
        disabled_by: Option<String>,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigFlowCmd {
    Progress,
    Create {
        handler: String,
        #[arg(long, default_value = "{}")]
        extras: String,
    },
    Step {
        flow_id: String,
        #[arg(long)]
        data: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum RepairsCmd {
    List,
    Ignore {
        domain: String,
        issue_id: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum LovelaceCmd {
    Dashboards,
    #[command(name = "dashboards-create")]
    DashboardsCreate {
        #[arg(long)]
        url_path: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        icon: Option<String>,
        #[arg(long)]
        require_admin: bool,
        /// Hide from the sidebar (default: show).
        #[arg(long)]
        hide_sidebar: bool,
        /// `storage` (default on HA) or `yaml`.
        #[arg(long)]
        mode: Option<String>,
    },
    #[command(name = "config-get")]
    ConfigGet {
        #[arg(long)]
        url_path: Option<String>,
    },
    #[command(name = "config-save")]
    ConfigSave {
        #[arg(long)]
        config: Option<String>,
        /// Read Lovelace config JSON from a file (PowerShell-safe).
        #[arg(long)]
        config_file: Option<PathBuf>,
        #[arg(long)]
        url_path: Option<String>,
        #[arg(long)]
        confirm: bool,
    },
    Resources,
}

#[derive(Debug, Subcommand)]
enum BlueprintsCmd {
    List {
        domain: String,
    },
    Import {
        url: String,
    },
    Save {
        domain: String,
        path: String,
        #[arg(long)]
        yaml: String,
        #[arg(long)]
        source_url: Option<String>,
        #[arg(long)]
        allow_override: bool,
        #[arg(long)]
        confirm: bool,
    },
    Delete {
        domain: String,
        path: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AuthCmd {
    List,
    Create {
        name: String,
        #[arg(long, default_value = "{}")]
        extras: String,
        #[arg(long)]
        confirm: bool,
    },
    Delete {
        user_id: String,
        #[arg(long)]
        confirm: bool,
    },
    #[command(name = "change-password")]
    ChangePassword {
        user_id: String,
        password: String,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Debug, Subcommand)]
enum AssistCmd {
    List,
    Set {
        #[arg(long, value_delimiter = ',')]
        assistants: Vec<String>,
        #[arg(long, value_delimiter = ',')]
        entity_ids: Vec<String>,
        #[arg(long)]
        expose: bool,
    },
}

fn main() {
    if let Err(err) = run() {
        let payload = json!({
            "ok": false,
            "error": format!("{err:#}"),
        });
        eprintln!("{payload}");
        std::process::exit(1);
    }
}

fn parse_json_opt(s: Option<&str>) -> Result<Option<Value>> {
    json_arg::parse_json_opt(s)
}

fn parse_json(s: &str) -> Result<Value> {
    json_arg::parse_json(s)
}

fn print_json(v: &Value) -> Result<()> {
    println!("{}", json_arg::to_ascii_pretty(v)?);
    Ok(())
}

fn push_opts(dry_run: bool, force: bool, confirm: bool) -> sync::FsPushOpts {
    sync::FsPushOpts {
        dry_run,
        force,
        confirm,
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();

    match cli.command.unwrap_or(Command::Capabilities) {
        Command::Capabilities => {
            caps::print_capabilities();
            Ok(())
        }
        Command::Api { action } => {
            let cfg = config::Config::load().context("loading .env / environment")?;
            let out = match action {
                ApiCmd::Get { paths } => api::get_paths(&cfg, &paths)?,
                ApiCmd::Ping => api::get_paths(&cfg, &["/api/".into()])?,
                ApiCmd::Post {
                    path,
                    body,
                    body_file,
                    confirm,
                } => {
                    safety::require_destructive(&cfg, confirm)?;
                    let body = json_arg::parse_json_opt_arg(body.as_deref(), body_file.as_deref())?;
                    api::post_json(&cfg, &path, body.as_ref())?
                }
                ApiCmd::CallService {
                    domain,
                    service,
                    data,
                    data_file,
                    confirm,
                } => {
                    safety::require_destructive(&cfg, confirm)?;
                    let data = json_arg::parse_json_opt_arg(data.as_deref(), data_file.as_deref())?;
                    api::call_service(&cfg, &domain, &service, data.as_ref())?
                }
                ApiCmd::States {
                    prefix,
                    domain,
                    contains,
                    limit,
                } => api::list_states(
                    &cfg,
                    &api::StatesFilter {
                        prefix: prefix.as_deref(),
                        domain: domain.as_deref(),
                        contains: contains.as_deref(),
                        limit: if limit == 0 { None } else { Some(limit) },
                    },
                )?,
                ApiCmd::CheckConfig => api::check_config(&cfg)?,
                ApiCmd::Template { template } => api::template(&cfg, &template)?,
                ApiCmd::ErrorLog => api::error_log(&cfg)?,
                ApiCmd::History {
                    start,
                    filter_entity_id,
                    end_time,
                    significant_changes_only,
                    minimal_response,
                } => api::history(
                    &cfg,
                    start.as_deref(),
                    filter_entity_id.as_deref(),
                    end_time.as_deref(),
                    if significant_changes_only {
                        Some(true)
                    } else {
                        None
                    },
                    if minimal_response { Some(true) } else { None },
                )?,
                ApiCmd::Logbook {
                    start,
                    entity,
                    end_time,
                } => api::logbook(
                    &cfg,
                    start.as_deref(),
                    entity.as_deref(),
                    end_time.as_deref(),
                )?,
            };
            print_json(&out)
        }
        Command::Reload { action } => {
            let cfg = config::Config::load().context("loading .env / environment")?;
            let out = match action {
                ReloadCmd::All => api::reload_all(&cfg)?,
                ReloadCmd::Domain { domain } => api::reload_domain(&cfg, &domain)?,
                ReloadCmd::CoreConfig => api::reload_core_config(&cfg)?,
                ReloadCmd::Automations => api::reload_automations(&cfg)?,
                ReloadCmd::Scripts => api::reload_scripts(&cfg)?,
                ReloadCmd::Scenes => api::reload_scenes(&cfg)?,
                ReloadCmd::Groups => api::reload_groups(&cfg)?,
                ReloadCmd::Template => api::reload_template(&cfg)?,
                ReloadCmd::ConfigEntry { entry_id } => api::reload_config_entry(&cfg, &entry_id)?,
            };
            print_json(&out)
        }
        Command::Restart { confirm } => {
            let cfg = config::Config::load().context("loading .env / environment")?;
            print_json(&api::restart(&cfg, confirm)?)
        }
        Command::Sync { mirror, ssh_host } => {
            let cfg = config::Config::load().context("loading .env / environment")?;
            let mirror = mirror.unwrap_or_else(|| cfg.mirror_dir());
            print_json(&sync::pull_config(&cfg, &ssh_host, &mirror)?)
        }
        Command::LsConfig { path, ssh_host } => {
            let cfg = config::Config::load().context("loading .env / environment")?;
            print_json(&sync::ls_config(&cfg, &ssh_host, &path)?)
        }
        Command::Push {
            local,
            remote,
            ssh_host,
            dry_run,
            force,
            confirm,
        } => {
            let cfg = config::Config::load().context("loading .env / environment")?;
            let opts = push_opts(dry_run, force, confirm);
            print_json(&sync::push_path(&cfg, &ssh_host, &local, &remote, &opts)?)
        }
        Command::Deploy { action } => {
            let cfg = config::Config::load().context("loading .env / environment")?;
            let out = match action {
                DeployCmd::Component {
                    src,
                    domain,
                    ssh_host,
                    dry_run,
                    force,
                    confirm,
                } => {
                    let opts = push_opts(dry_run, force, confirm);
                    sync::deploy_component(&cfg, &ssh_host, &src, &domain, &opts)?
                }
                DeployCmd::Hacs {
                    src,
                    domain,
                    ssh_host,
                    dry_run,
                    force,
                    confirm,
                } => {
                    let opts = push_opts(dry_run, force, confirm);
                    sync::deploy_hacs_from_tree(&cfg, &ssh_host, &src, &domain, &opts)?
                }
            };
            print_json(&out)
        }
        Command::Ssh { action } => run_ssh(action),
        Command::Ws { action } => run_ws(action),
        Command::Validate {
            apply,
            confirm,
            push_local,
            push_remote,
            ssh_host,
            push_dry_run,
            push_force,
            poll_secs,
            poll_interval_ms,
        } => {
            let cfg = config::Config::load().context("loading .env / environment")?;
            if push_local.is_some() != push_remote.is_some() {
                bail!("validate: --push-local and --push-remote must be used together");
            }
            let opts = validate::ValidateOpts {
                apply: validate::parse_apply(&apply)?,
                confirm,
                push_local,
                push_remote,
                ssh_host,
                push_dry_run,
                push_force,
                poll_secs,
                poll_interval_ms,
            };
            let out = validate::run(&cfg, &opts)?;
            let ok = out.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            print_json(&out)?;
            if !ok {
                std::process::exit(1);
            }
            Ok(())
        }
        Command::Mcp => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .context("tokio runtime")?;
            rt.block_on(mcp::serve_stdio())
        }
    }
}

fn run_ssh(action: SshCmd) -> Result<()> {
    let cfg = config::Config::load().context("loading .env / environment")?;
    let out = match action {
        SshCmd::CoreInfo { ssh_host } => ssh_ha::core_info(&cfg, &ssh_host)?,
        SshCmd::CoreLogs { ssh_host, lines } => ssh_ha::core_logs(&cfg, &ssh_host, lines)?,
        SshCmd::CoreCheck { ssh_host } => ssh_ha::core_check(&cfg, &ssh_host)?,
        SshCmd::CoreRestart { ssh_host, confirm } => {
            ssh_ha::core_restart(&cfg, &ssh_host, confirm)?
        }
        SshCmd::CoreUpdate { ssh_host, confirm } => ssh_ha::core_update(&cfg, &ssh_host, confirm)?,
        SshCmd::HostInfo { ssh_host } => ssh_ha::host_info(&cfg, &ssh_host)?,
        SshCmd::HostReboot { ssh_host, confirm } => ssh_ha::host_reboot(&cfg, &ssh_host, confirm)?,
        SshCmd::OsUpdate { ssh_host, confirm } => ssh_ha::os_update(&cfg, &ssh_host, confirm)?,
        SshCmd::AddonsList { ssh_host } => ssh_ha::addons_list(&cfg, &ssh_host)?,
        SshCmd::AddonsInfo { slug, ssh_host } => ssh_ha::addons_info(&cfg, &ssh_host, &slug)?,
        SshCmd::Addons {
            action,
            slug,
            ssh_host,
            confirm,
        } => match action {
            AddonAction::Start => ssh_ha::addons_start(&cfg, &ssh_host, &slug, confirm)?,
            AddonAction::Stop => ssh_ha::addons_stop(&cfg, &ssh_host, &slug, confirm)?,
            AddonAction::Restart => ssh_ha::addons_restart(&cfg, &ssh_host, &slug, confirm)?,
            AddonAction::Update => ssh_ha::addons_update(&cfg, &ssh_host, &slug, confirm)?,
            AddonAction::Install => ssh_ha::addons_install(&cfg, &ssh_host, &slug, confirm)?,
            AddonAction::Uninstall => ssh_ha::addons_uninstall(&cfg, &ssh_host, &slug, confirm)?,
        },
        SshCmd::BackupsList { ssh_host } => ssh_ha::backups_list(&cfg, &ssh_host)?,
        SshCmd::BackupsNew {
            name,
            ssh_host,
            confirm,
        } => ssh_ha::backups_new(&cfg, &ssh_host, name.as_deref(), confirm)?,
        SshCmd::BackupsRestore {
            slug,
            ssh_host,
            confirm,
        } => ssh_ha::backups_restore(&cfg, &ssh_host, &slug, confirm)?,
    };
    print_json(&out)
}

fn run_ws(action: WsCmd) -> Result<()> {
    let cfg = config::Config::load().context("loading .env / environment")?;
    let out = match action {
        WsCmd::Send {
            typ,
            fields,
            fields_file,
            confirm,
        } => {
            safety::require_destructive(&cfg, confirm)?;
            ws::send_command(
                &cfg,
                &typ,
                json_arg::parse_json_arg(&fields, fields_file.as_deref())?,
            )?
        }
        WsCmd::EntityRegistry { action } => match action {
            EntityRegCmd::List => ws::entity_registry_list(&cfg)?,
            EntityRegCmd::Get { entity_id } => ws::entity_registry_get(&cfg, &entity_id)?,
            EntityRegCmd::Update { entity_id, updates } => {
                ws::entity_registry_update(&cfg, &entity_id, parse_json(&updates)?)?
            }
            EntityRegCmd::Remove { entity_id, confirm } => {
                ws::entity_registry_remove(&cfg, &entity_id, confirm)?
            }
        },
        WsCmd::DeviceRegistry { action } => match action {
            DeviceRegCmd::List => ws::device_registry_list(&cfg)?,
            DeviceRegCmd::Update { device_id, updates } => {
                ws::device_registry_update(&cfg, &device_id, parse_json(&updates)?)?
            }
            DeviceRegCmd::Remove { device_id, confirm } => {
                ws::device_registry_remove(&cfg, &device_id, confirm)?
            }
        },
        WsCmd::AreaRegistry { action } => match action {
            AreaRegCmd::List => ws::area_registry_list(&cfg)?,
            AreaRegCmd::Create { name, extras } => {
                ws::area_registry_create(&cfg, &name, parse_json(&extras)?)?
            }
            AreaRegCmd::Update { area_id, updates } => {
                ws::area_registry_update(&cfg, &area_id, parse_json(&updates)?)?
            }
            AreaRegCmd::Delete { area_id, confirm } => {
                ws::area_registry_delete(&cfg, &area_id, confirm)?
            }
        },
        WsCmd::LabelRegistry { action } => match action {
            LabelRegCmd::List => ws::label_registry_list(&cfg)?,
            LabelRegCmd::Create { name, extras } => {
                ws::label_registry_create(&cfg, &name, parse_json(&extras)?)?
            }
            LabelRegCmd::Update { label_id, updates } => {
                ws::label_registry_update(&cfg, &label_id, parse_json(&updates)?)?
            }
            LabelRegCmd::Delete { label_id, confirm } => {
                ws::label_registry_delete(&cfg, &label_id, confirm)?
            }
        },
        WsCmd::FloorRegistry { action } => match action {
            FloorRegCmd::List => ws::floor_registry_list(&cfg)?,
            FloorRegCmd::Create { name, extras } => {
                ws::floor_registry_create(&cfg, &name, parse_json(&extras)?)?
            }
            FloorRegCmd::Update { floor_id, updates } => {
                ws::floor_registry_update(&cfg, &floor_id, parse_json(&updates)?)?
            }
            FloorRegCmd::Delete { floor_id, confirm } => {
                ws::floor_registry_delete(&cfg, &floor_id, confirm)?
            }
        },
        WsCmd::ConfigEntries { action } => match action {
            ConfigEntriesCmd::Get { domain } => ws::config_entries_get(&cfg, domain.as_deref())?,
            ConfigEntriesCmd::GetSingle { entry_id } => {
                ws::config_entries_get_single(&cfg, &entry_id)?
            }
            ConfigEntriesCmd::Update { entry_id, updates } => {
                ws::config_entries_update(&cfg, &entry_id, parse_json(&updates)?)?
            }
            ConfigEntriesCmd::Disable {
                entry_id,
                disabled_by,
                confirm,
            } => ws::config_entries_disable(&cfg, &entry_id, disabled_by.as_deref(), confirm)?,
        },
        WsCmd::ConfigFlow { action } => match action {
            ConfigFlowCmd::Progress => ws::config_entries_flow_progress(&cfg)?,
            ConfigFlowCmd::Create { handler, extras } => {
                ws::config_entries_flow_create(&cfg, &handler, parse_json(&extras)?)?
            }
            ConfigFlowCmd::Step { flow_id, data } => {
                let data = parse_json_opt(data.as_deref())?;
                ws::config_entries_flow_step(&cfg, &flow_id, data)?
            }
        },
        WsCmd::SystemLog => ws::system_log_list(&cfg)?,
        WsCmd::Repairs { action } => match action {
            RepairsCmd::List => ws::repairs_list_issues(&cfg)?,
            RepairsCmd::Ignore {
                domain,
                issue_id,
                confirm,
            } => ws::repairs_ignore_issue(&cfg, &domain, &issue_id, confirm)?,
        },
        WsCmd::Lovelace { action } => match action {
            LovelaceCmd::Dashboards => ws::lovelace_dashboards_list(&cfg)?,
            LovelaceCmd::DashboardsCreate {
                url_path,
                title,
                icon,
                require_admin,
                hide_sidebar,
                mode,
            } => ws::lovelace_dashboards_create(
                &cfg,
                &url_path,
                &title,
                icon.as_deref(),
                require_admin,
                !hide_sidebar,
                mode.as_deref(),
            )?,
            LovelaceCmd::ConfigGet { url_path } => {
                ws::lovelace_config_get(&cfg, url_path.as_deref())?
            }
            LovelaceCmd::ConfigSave {
                config,
                config_file,
                url_path,
                confirm,
            } => {
                let config = match json_arg::parse_json_opt_arg(
                    config.as_deref(),
                    config_file.as_deref(),
                )? {
                    Some(v) => v,
                    None => bail!("config-save requires --config JSON or --config-file"),
                };
                ws::lovelace_config_save(&cfg, config, url_path.as_deref(), confirm)?
            }
            LovelaceCmd::Resources => ws::lovelace_resources_list(&cfg)?,
        },
        WsCmd::Blueprints { action } => match action {
            BlueprintsCmd::List { domain } => ws::blueprints_list(&cfg, &domain)?,
            BlueprintsCmd::Import { url } => ws::blueprints_import(&cfg, &url)?,
            BlueprintsCmd::Save {
                domain,
                path,
                yaml,
                source_url,
                allow_override,
                confirm,
            } => ws::blueprints_save(
                &cfg,
                &domain,
                &path,
                &yaml,
                source_url.as_deref(),
                allow_override,
                confirm,
            )?,
            BlueprintsCmd::Delete {
                domain,
                path,
                confirm,
            } => ws::blueprints_delete(&cfg, &domain, &path, confirm)?,
        },
        WsCmd::Auth { action } => match action {
            AuthCmd::List => ws::auth_list(&cfg)?,
            AuthCmd::Create {
                name,
                extras,
                confirm,
            } => ws::auth_create(&cfg, &name, parse_json(&extras)?, confirm)?,
            AuthCmd::Delete { user_id, confirm } => ws::auth_delete(&cfg, &user_id, confirm)?,
            AuthCmd::ChangePassword {
                user_id,
                password,
                confirm,
            } => ws::auth_change_password(&cfg, &user_id, &password, confirm)?,
        },
        WsCmd::SupervisorApi { endpoint } => ws::supervisor_api_get(&cfg, &endpoint)?,
        WsCmd::AssistExpose { action } => match action {
            AssistCmd::List => ws::assist_expose_list(&cfg)?,
            AssistCmd::Set {
                assistants,
                entity_ids,
                expose,
            } => {
                let a: Vec<&str> = assistants.iter().map(String::as_str).collect();
                let e: Vec<&str> = entity_ids.iter().map(String::as_str).collect();
                ws::assist_expose_entities(&cfg, &a, &e, expose)?
            }
        },
    };
    print_json(&out)
}
