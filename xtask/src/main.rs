//! cargo xtask — build / install / check helpers for cursor-ha.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[derive(Debug, Parser)]
#[command(name = "xtask", about = "cursor-ha maintenance tasks")]
struct Cli {
    #[command(subcommand)]
    command: Task,
}

#[derive(Debug, Subcommand)]
enum Task {
    /// Build ha-cli (release by default).
    Build {
        #[arg(long)]
        debug: bool,
    },
    /// Build and install `ha` into ~/.cargo/bin (or --root).
    Install,
    /// Run clippy + capability smoke print.
    Check,
    /// Print recommended Cursor MCP snippet for `ha mcp`.
    McpSnippet,
    /// Build release `ha.exe` and merge `cursor-ha` into user-level Cursor MCP.
    InstallMcp,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("xtask error: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Task::Build { debug } => {
            let mut args = vec!["build", "-p", "ha-cli"];
            if !debug {
                args.push("--release");
            }
            cargo(&args)?;
            println!(
                "built: target/{}/ha{}",
                if debug { "debug" } else { "release" },
                exe_suffix()
            );
            Ok(())
        }
        Task::Install => {
            cargo(&["install", "--path", "crates/ha-cli", "--force"])?;
            println!("installed `ha` — try: ha");
            Ok(())
        }
        Task::Check => {
            cargo(&["clippy", "-p", "ha-cli", "--", "-D", "warnings"])?;
            cargo(&["build", "-p", "ha-cli"])?;
            let status = Command::new(format!("target/debug/ha{}", exe_suffix()))
                .status()
                .context("running ha capabilities")?;
            if !status.success() {
                anyhow::bail!("ha capabilities failed");
            }
            Ok(())
        }
        Task::McpSnippet => {
            let root = repo_root()?;
            let launcher = root.join("scripts").join("ha-mcp.cmd");
            println!(
                r#"{{
  "mcpServers": {{
    "cursor-ha": {{
      "command": "{}",
      "args": [],
      "env": {{
        "CURSOR_HA_ROOT": "{}"
      }}
    }}
  }}
}}"#,
                launcher.display().to_string().replace('\\', "\\\\"),
                root.display().to_string().replace('\\', "\\\\")
            );
            println!(
                "\n# User-level file: {}\\mcp.json",
                user_cursor_dir()?.display()
            );
            println!(
                "# Loads HA_URL/HA_TOKEN from {}/.env (no token in mcp.json)",
                root.display()
            );
            println!("# Write it with: cargo xtask install-mcp");
            Ok(())
        }
        Task::InstallMcp => {
            cargo(&["build", "-p", "ha-cli", "--release"])?;
            let path = write_user_mcp()?;
            println!(
                "install-mcp OK: wrote cursor-ha into {} (other servers left unchanged)",
                path.display()
            );
            println!("Reload the cursor-ha MCP server in Cursor Settings → MCP.");
            Ok(())
        }
    }
}

fn repo_root() -> Result<PathBuf> {
    let mut dir = std::env::current_dir().context("current_dir")?;
    if dir.join("crates").join("ha-cli").is_dir() {
        return Ok(dir);
    }
    // xtask is run from repo root by cargo; walk up if needed.
    for _ in 0..4 {
        if dir.join("crates").join("ha-cli").is_dir() {
            return Ok(dir);
        }
        if !dir.pop() {
            break;
        }
    }
    anyhow::bail!(
        "could not find cursor-ha repo root from {}",
        std::env::current_dir()?.display()
    );
}

fn user_cursor_dir() -> Result<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .context("USERPROFILE/HOME not set")?;
    Ok(PathBuf::from(home).join(".cursor"))
}

fn write_user_mcp() -> Result<PathBuf> {
    let root = repo_root()?;
    let launcher = root.join("scripts").join("ha-mcp.cmd");
    if !launcher.is_file() {
        anyhow::bail!("missing {}", launcher.display());
    }
    let dir = user_cursor_dir()?;
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = dir.join("mcp.json");
    let mut doc = if path.is_file() {
        let raw =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str::<Value>(&raw)
            .with_context(|| format!("parsing {}", path.display()))?
    } else {
        json!({ "mcpServers": {} })
    };
    let names = {
        let servers = doc
            .as_object_mut()
            .context("mcp.json root must be an object")?
            .entry("mcpServers")
            .or_insert_with(|| json!({}));
        let servers = servers
            .as_object_mut()
            .context("mcpServers must be an object")?;
        servers.insert(
            "cursor-ha".into(),
            json!({
                "command": launcher,
                "args": [],
                "env": {
                    "CURSOR_HA_ROOT": root
                }
            }),
        );
        servers.keys().cloned().collect::<Vec<_>>()
    };
    fs::write(&path, serde_json::to_string_pretty(&doc)? + "\n")
        .with_context(|| format!("writing {}", path.display()))?;
    println!("mcp servers present: {}", names.join(", "));
    Ok(path)
}

fn cargo(args: &[&str]) -> Result<()> {
    let status = Command::new("cargo")
        .args(args)
        .status()
        .context("spawning cargo")?;
    if !status.success() {
        anyhow::bail!("cargo {} failed", args.join(" "));
    }
    Ok(())
}

fn exe_suffix() -> &'static str {
    if cfg!(windows) {
        ".exe"
    } else {
        ""
    }
}
