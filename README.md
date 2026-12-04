# HA Operator

Deploy Home Assistant configuration from your workstation. Review changes in
Git, preview which files will go to `/config`, upload over SSH, and check the
configuration before you reload or restart. The same Rust CLI can serve those
operations to a coding agent over MCP.

Use HA Operator when you maintain YAML or custom integrations locally, or when
you need Supervisor diagnostics over an existing OpenSSH connection.

## Quick start

Install stable Rust. On Windows, install Visual Studio Build Tools with the C++
workload and use a Developer PowerShell. For file transfers, install OpenSSH
and make `tar` available on the workstation and the SSH host.

Clone this repository. Copy `.env.example` to `.env` in the checkout and set
`HA_URL`. In Home Assistant, open your profile's Security page and create
a long-lived access token. Save it locally as `HA_TOKEN`. The CLI uses plain
HTTP and WebSocket, so use a trusted network or a local tunnel.
[Home Assistant authentication](https://www.home-assistant.io/docs/authentication/#managing-account-access)

```sh
cargo build --locked --release
./target/release/ha-operator api ping
./target/release/ha-operator api check-config
```

On Windows, use `.\target\release\ha-operator.exe` in place of
`./target/release/ha-operator`. The ping verifies connection and authentication.
The config check reports whether the current YAML passes validation.

For file deployment and Supervisor commands, configure an OpenSSH alias
named `ha`. Test it with `ha-operator ssh core-info`, using the binary path
above. The [deployment playbook](docs/PLAYBOOKS.md#ssh-and-file-deployment)
covers dry runs, validation, and verification.

## Connect an agent

Register the release executable with the argument `mcp` and
`HA_OPERATOR_ROOT` set to the directory containing `.env`. The
[client setup](docs/PLAYBOOKS.md#client-setup) has Cursor and Codex examples.

The server starts in `observe`. Set `HA_MCP_MAX_MODE` to `config` for
deployment or `admin` for dashboard, integration, and Supervisor tools.
Agents select the required mode with `ha_set_mode`. Raw writes and
destructive operations have explicit confirmation checks. See
[access modes and privileged commands](docs/PLAYBOOKS.md#privileged-commands)
and the [machine-readable tool catalog](docs/capabilities.json).

## How it fits with other Home Assistant tools

I started this project to maintain Home Assistant from my desktop and
discovered community HA-MCP later. Both projects cover some of the same
administrative work. HA Operator focuses on a workstation CLI, file
deployment over OpenSSH, and a check-and-apply workflow that agents can also
run. See [which tool to use](docs/COMMUNITY-MCP.md) for device control and
general-purpose Home Assistant management.

[Operator playbook](docs/PLAYBOOKS.md) · [Agent instructions](AGENTS.md) ·
[Architecture](docs/ARCHITECTURE.md) · [MIT license](LICENSE)
