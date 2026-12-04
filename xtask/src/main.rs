//! Build and register HA Operator.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

const OPERATOR: &str = "ha-operator";
const LEGACY_SERVER: &str = "cursor-ha";
const ROOT_ENV: &str = "HA_OPERATOR_ROOT";
const STATIC_CATALOG_ENV: &str = "HA_OPERATOR_STATIC_CATALOG";

#[derive(Debug, Parser)]
#[command(name = "xtask", about = "HA Operator maintenance tasks")]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Debug, Subcommand)]
enum Task {
    /// Build HA Operator in release mode by default.
    Build {
        #[arg(long)]
        debug: bool,
    },
    /// Install ha-operator into Cargo's bin directory.
    Install,
    /// Run Clippy and print the CLI capability manifest.
    Check,
    /// Print a Cursor MCP configuration object as JSON.
    McpSnippet,
    /// Build HA Operator and register it in Cursor's user MCP configuration.
    InstallMcp,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("xtask: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let task = Cli::parse().command;
    let root = repo_root()?;
    let release = binary_path(&root, "release");
    match task {
        Task::Build { debug } => {
            let mut args = vec!["build", "--locked", "-p", OPERATOR];
            if !debug {
                args.push("--release");
            }
            cargo(&root, &args)?;
            println!(
                "Built {}",
                binary_path(&root, if debug { "debug" } else { "release" }).display()
            );
        }
        Task::Install => {
            cargo(
                &root,
                &[
                    "install",
                    "--locked",
                    "--force",
                    "--path",
                    "crates/ha-operator",
                ],
            )?;
            println!("Run ha-operator --help to get started.");
        }
        Task::Check => {
            cargo(
                &root,
                &["clippy", "--locked", "-p", OPERATOR, "--", "-D", "warnings"],
            )?;
            cargo(&root, &["build", "--locked", "-p", OPERATOR])?;
            let status = Command::new(binary_path(&root, "debug"))
                .arg("capabilities")
                .status()
                .context("running ha-operator capabilities")?;
            if !status.success() {
                bail!("ha-operator capabilities failed");
            }
        }
        Task::McpSnippet => {
            let mut doc = json!({});
            update_cursor_mcp(&mut doc, &release, &root)?;
            println!("{}", serde_json::to_string_pretty(&doc)?);
        }
        Task::InstallMcp => {
            cargo(&root, &["build", "--locked", "-p", OPERATOR, "--release"])?;
            let path = write_cursor_mcp(&root, &release)?;
            println!(
                "Registered {OPERATOR} in {}. Reload MCP in Cursor.",
                path.display()
            );
        }
    }
    Ok(())
}

fn repo_root() -> Result<PathBuf> {
    let current = std::env::current_dir().context("finding current directory")?;
    current
        .ancestors()
        .find(|path| path.join("crates/ha-operator/Cargo.toml").is_file())
        .map(Path::to_path_buf)
        .with_context(|| format!("no HA Operator checkout above {}", current.display()))
}

fn binary_path(root: &Path, profile: &str) -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target"));
    root.join(target)
        .join(profile)
        .join(format!("{OPERATOR}{}", std::env::consts::EXE_SUFFIX))
}

fn write_cursor_mcp(root: &Path, binary: &Path) -> Result<PathBuf> {
    if !binary.is_file() {
        bail!("release executable is missing at {}", binary.display());
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .context("USERPROFILE or HOME must be set")?;
    let dir = PathBuf::from(home).join(".cursor");
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = dir.join("mcp.json");
    let mut doc = match fs::read_to_string(&path) {
        Ok(raw) => {
            serde_json::from_str(&raw).with_context(|| format!("parsing {}", path.display()))?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    update_cursor_mcp(&mut doc, binary, root)?;
    let contents = serde_json::to_string_pretty(&doc)? + "\n";
    replace_config(&path, &contents).with_context(|| format!("writing {}", path.display()))?;
    Ok(path)
}

fn replace_config(path: &Path, contents: &str) -> Result<()> {
    let staged = path.with_extension(format!("json.{}.tmp", std::process::id()));
    // Preserve the current file if serialization, writing, or replacement fails.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)?;
    let written = file
        .write_all(contents.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = written.and_then(|_| fs::rename(&staged, path)) {
        let _ = fs::remove_file(&staged);
        return Err(error.into());
    }
    Ok(())
}

fn update_cursor_mcp(doc: &mut Value, binary: &Path, root: &Path) -> Result<()> {
    let servers = doc
        .as_object_mut()
        .context("mcp.json root must be an object")?
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("mcpServers must be an object")?;
    if servers.contains_key(LEGACY_SERVER) && servers.contains_key(OPERATOR) {
        bail!(
            "mcp.json contains both {OPERATOR} and {LEGACY_SERVER}. Reconcile those entries first."
        );
    }

    let mut settings = servers
        .get(OPERATOR)
        .or_else(|| servers.get(LEGACY_SERVER))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let entry = settings
        .as_object_mut()
        .context("HA Operator MCP entry must be an object")?;
    let env = entry
        .entry("env")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .context("HA Operator MCP env must be an object")?;
    let legacy_catalog = env.remove("CURSOR_HA_MCP_STATIC_TOOLS");
    let legacy_root = env.remove("CURSOR_HA_ROOT");
    env.entry(ROOT_ENV)
        .or_insert_with(|| legacy_root.unwrap_or_else(|| json!(root)));
    env.entry(STATIC_CATALOG_ENV)
        .or_insert_with(|| legacy_catalog.unwrap_or_else(|| json!("1")));
    entry.insert("command".into(), json!(binary));
    entry.insert("args".into(), json!(["mcp"]));
    servers.remove(LEGACY_SERVER);
    servers.insert(OPERATOR.into(), settings);
    Ok(())
}

fn cargo(root: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("cargo")
        .current_dir(root)
        .args(args)
        .status()
        .context("starting Cargo")?;
    if !status.success() {
        bail!("cargo {} failed", args.join(" "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_operator_settings_without_changing_other_servers() {
        let mut doc = json!({
            "mcpServers": {
                "cursor-ha": {
                    "command": "old.cmd",
                    "startup_timeout_sec": 10,
                    "env": {"CURSOR_HA_ROOT": "old", "CURSOR_HA_MCP_STATIC_TOOLS": "0", "CUSTOM": "value"}
                },
                "ha-assist": {"command": "mcp-proxy"}
            }
        });
        let binary = Path::new("ha-operator.exe");
        let root = Path::new("new-root");
        update_cursor_mcp(&mut doc, binary, root).unwrap();

        assert_eq!(
            doc["mcpServers"],
            json!({
                "ha-operator": {
                    "command": binary,
                    "args": ["mcp"],
                    "startup_timeout_sec": 10,
                    "env": {"HA_OPERATOR_ROOT": "old", "HA_OPERATOR_STATIC_CATALOG": "0", "CUSTOM": "value"}
                },
                "ha-assist": {"command": "mcp-proxy"}
            })
        );

        let installed = doc.clone();
        update_cursor_mcp(&mut doc, binary, root).unwrap();
        assert_eq!(doc, installed);
    }

    #[test]
    fn registers_fresh_clients_with_static_discovery() {
        let mut doc = json!({});
        let checkout = Path::new("checkout");
        update_cursor_mcp(&mut doc, Path::new("ha-operator.exe"), checkout).unwrap();
        assert_eq!(doc["mcpServers"][OPERATOR]["env"][ROOT_ENV], json!(checkout));
        assert_eq!(doc["mcpServers"][OPERATOR]["env"][STATIC_CATALOG_ENV], "1");
    }

    #[test]
    fn reports_conflicting_names_without_touching_settings() {
        let mut doc = json!({
            "mcpServers": { "cursor-ha": { "command": "old" }, "ha-operator": { "command": "new" } }
        });
        let before = doc.clone();
        assert!(update_cursor_mcp(&mut doc, Path::new("ha-operator.exe"), Path::new(".")).is_err());
        assert_eq!(doc, before);
    }
}
