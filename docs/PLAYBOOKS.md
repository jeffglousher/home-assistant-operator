# HA Operator playbook

## Client setup

Run `cargo build --locked --release` from the checkout. On Windows, build
from a Visual Studio developer terminal. Run `ha-operator --version` using
the built executable to confirm which version the client will start.

**Cursor.** Run `cargo xtask install-mcp` from the checkout to update
`~/.cursor/mcp.json`. The installer migrates the old `cursor-ha` entry
and carries forward its configuration directory. For manual setup, run
`cargo xtask mcp-snippet` and merge the generated entry into that file.

**Codex.** Add the following entry to `~/.codex/config.toml`. Use the
absolute release binary path and the directory containing `.env`.

```toml
[mcp_servers.ha-operator]
command = 'C:\src\home-assistant-operator\target\release\ha-operator.exe'
args = ['mcp']

[mcp_servers.ha-operator.env]
HA_OPERATOR_ROOT = 'C:\src\home-assistant-operator'
HA_MCP_MAX_MODE = 'observe'
HA_OPERATOR_STATIC_CATALOG = '1'
HA_ALLOW_DESTRUCTIVE = '0'
```

On other platforms use the absolute path to the built binary without
`.exe`. If you previously registered `cursor-ha`, replace that entry
and update any agent rules that refer to it. Retain your local `.env`
and configuration mirror.

### Session smoke test

1. Start a fresh client session and call `ha_api_ping`. Expect
   `API running.`
2. If you have granted an `admin` ceiling, select `admin` with
   `ha_set_mode`, call `ha_lovelace` with `action: dashboards`, then
   return to `observe`.
3. If you need Supervisor access, run the CLI command `ssh core-info`
   using the release binary.

Use `scripts/validate_mcp_discovery.ps1` for offline mode checks and
`scripts/mcp_smoke.ps1` for live read-only checks with a configured
instance. For independent device-control or community servers, use their
own [setup documentation](COMMUNITY-MCP.md).

## MCP and CLI troubleshooting

- Test connectivity with `ha_api_ping` or the CLI command `api ping`.
  Confirm the binary path and `HA_OPERATOR_ROOT` if startup or auth fails.
  An explicit config root must be an existing directory. The `.env` reader
  supports UTF-8 with or without a byte-order mark and reports the line
  number for an unterminated quoted value.
- A mode error tells you which execution mode to select. A cap error
  means the operator's local `HA_MCP_MAX_MODE` is lower than that request.
- Set `HA_OPERATOR_STATIC_CATALOG=1` and open a fresh session if your
  client caches tool discovery. The startup catalog includes tools
  through the configured ceiling. Calls still check the selected mode.
- To isolate a transport, use these CLI commands from the configuration
  directory. `api check-config` checks YAML on disk.
  `ws lovelace dashboards` tests WebSocket. `ssh core-info` tests Supervisor.

## SSH and file deployment

Create an OpenSSH alias named `ha` for a host that can access `/config` and
run the Supervisor CLI. Verify the host key and noninteractive SSH access.
MCP uses this alias. The CLI can also accept an explicit host selector.

In `~/.ssh/config`, set the hostname and username for your SSH endpoint.
Set `Port` if your SSH service uses a port other than 22.

```sshconfig
Host ha
    HostName homeassistant.local
    User YOUR_SSH_USER
```

Use a dedicated private directory for `HA_CONFIG_MIRROR`. Review changes in
your local tree and save a rollback copy before uploading. The preview
below lists the local files and destination.

```sh
ha-operator push ./my_package.yaml packages/my_package.yaml --dry-run
```

Run that command with the release binary path if you haven't installed it
on your PATH. After reviewing the preview, make the authorized upload.
A directory upload copies the directory's contents into the named
destination. Run `ha-operator api check-config` and check for
`result: "valid"` before applying. Choose a targeted reload when supported
and verify the affected resource through its API.

`ha-operator validate --apply none` checks without applying changes.
A validation dry run checks the configuration currently on the host.
The combined validator can upload files first, check them, and skip
applying after upload or validation failure. An invalid result leaves
uploaded files on disk for you to correct or restore from your rollback
copy. Bare `validate` defaults to a reload after successful validation,
so specify `--apply none` whenever you only want a check.

## Privileged commands

`HA_MCP_MAX_MODE` is the maximum access you give the MCP client. A client
can request any mode through its ceiling using `ha_set_mode`.

Raw REST writes, arbitrary service calls, raw WebSocket commands, and
destructive Supervisor commands require `HA_ALLOW_DESTRUCTIVE=1` and
`--confirm` on the CLI. In MCP they require `dest` mode and
`confirm: true` as well as the same environment opt-in. Forced uploads
also require `dest` mode in MCP. Other tools enforce their action-specific
confirmation checks.
