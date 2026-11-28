# HA Operator playbooks

The CLI and MCP use the same REST, WebSocket, and SSH implementations.
Use the local client configuration to control how much access an agent can
request. See [agent instructions](../AGENTS.md) for the operating rules.

## MCP and CLI troubleshooting

1. Confirm that the client launches the release binary directly with the
   argument `mcp`. Cursor reads user entries from `~/.cursor/mcp.json`.
   Codex reads user entries from `~/.codex/config.toml`.
2. Use `HA_OPERATOR_ROOT` to point at the directory that holds your local
   `.env`. Test REST first with `ha_api_ping` or `ha-operator api ping`.
3. If a tool reports a mode error, select the required mode with `ha_set_mode`
   when authorized. Check `HA_MCP_MAX_MODE` if the client cannot select it.
4. A client that caches its initial catalog can use `HA_OPERATOR_STATIC_CATALOG=1`
   and a fresh session. Static discovery shows tools through the configured
   ceiling. The current mode still governs execution.
5. If discovery fails, use the CLI in the same configuration directory.
   `api check-config` checks YAML on disk. `ws lovelace dashboards`
   tests WebSocket. `ssh core-info` tests Supervisor.

### Windows T3 setup

Build from Visual Studio's developer PowerShell or its native tools prompt.

```powershell
cargo build --locked --release
$env:HA_OPERATOR_ROOT = (Get-Location).Path
& .\target\release\ha-operator.exe api ping
```

**Cursor.** Run `cargo xtask install-mcp` from the checkout, or generate a
JSON entry with `cargo xtask mcp-snippet`. The installer migrates the old
`cursor-ha` key when present and preserves unrelated entries. In
`mcpServers.ha-operator.env`, set `HA_MCP_MAX_MODE` to the access needed.

**Codex.** Use the following in your user config. Update the paths and
choose an appropriate mode ceiling.

```toml
[mcp_servers.ha-operator]
command = 'C:\src\home-assistant-operator\target\release\ha-operator.exe'
args = ['mcp']

[mcp_servers.ha-operator.env]
HA_OPERATOR_ROOT = 'C:\src\home-assistant-operator'
HA_MCP_MAX_MODE = 'admin'
HA_OPERATOR_STATIC_CATALOG = '1'
HA_ALLOW_DESTRUCTIVE = '0'
```

A different OS uses the absolute path to the release binary and config directory.
Use the same environment keys in its stdio client registration.

For device control, configure the official [Home Assistant MCP Server](https://www.home-assistant.io/integrations/mcp_server/)
as `ha-assist`. To add routine read tools, install [community HA-MCP](COMMUNITY-MCP.md)
as `ha-community-read`. These servers have their own credentials and permissions.

### Session smoke test

1. Call `ha_api_ping` on `ha-operator`. Expect `API running.`
2. If configured, call `ha_get_state` on `ha-community-read` with an existing
   entity ID. Call `GetLiveContext` on `ha-assist` for exposed devices.
3. When the connection permits `admin`, select it with `ha_set_mode`.
   Call `ha_lovelace` with `action: dashboards`. Return to `observe`.
4. If the desktop needs Supervisor access, run `ha-operator ssh core-info`.

Use `scripts/validate_mcp_discovery.ps1` for offline discovery and execution
checks. Use `scripts/mcp_smoke.ps1` for a live REST and WebSocket smoke test
on a configured instance. It checks the on-disk YAML without applying it.

## SSH and file deployment

Set up OpenSSH locally with an alias named `ha` for the SSH host that can
access `/config` and run the Home Assistant Supervisor CLI. Verify the host
key and test noninteractive authentication. The MCP SSH tools use this
operator-selected alias. The CLI also supports explicit host selection.

Set `HA_CONFIG_MIRROR` to a private local directory used for configuration
snapshots. The MCP sync tool uses that local mirror. It writes files there,
so keep the mirror dedicated to Home Assistant data.

1. Work from a local draft or mirror and save a rollback copy.
2. Run the relevant upload or deployment with `--dry-run`. Confirm the
   source files and destination under `/config`.
3. Upload and wait for the result. Directory uploads place the contents of
   the source directory at the named destination.
4. Run `ha-operator api check-config` and require `result: "valid"`.
5. Apply a targeted reload when supported. A Core restart requires explicit
   destructive approval.
6. Verify the resource through the corresponding API. Read Core and system
   logs if verification fails.

`ha-operator validate --apply none` checks files already on the server.
The combined validator checks after a successful upload and skips apply
after a failed upload, invalid check, or dry run.

Use the Home Assistant UI to manage Assist exposure when the WebSocket
operation is unavailable. Verify through `GetLiveContext`. Keep internal
storage and secrets out of routine deployment and use supported APIs for
configuration records.

## Privileged commands

Raw REST writes, arbitrary service calls, raw WebSocket commands, and
destructive Supervisor operations require `HA_ALLOW_DESTRUCTIVE=1` and
`--confirm` on the CLI, or `dest` mode and `confirm: true` in MCP. Forced
file uploads in MCP also require `dest` mode. Other administrative tools
apply their specific action checks.

Use a dedicated tool when it supports the operation. For example,
`ha-operator ws lovelace dashboards` lists dashboards without a raw
WebSocket command.
