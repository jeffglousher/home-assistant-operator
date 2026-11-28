# HA Operator

HA Operator is a desktop CLI and local MCP server for administering a Home
Assistant instance you manage. It provides a single local entry point for
configuration checks and deployments, dashboard and integration administration,
and allowlisted Supervisor commands over SSH.

## Why it exists

I started HA Operator before I knew about the community HA-MCP project. I wanted
to administer my Home Assistant installation from my desktop, including
configuration files, validation, and Supervisor diagnostics. Owning the desktop
CLI and bridge gives me a way to close gaps as I encounter them.

Today I use three complementary servers in Cursor and Codex.

| Server ID | Use it for |
|-----------|------------|
| `ha-assist` | Live device context and authorized device control through Home Assistant's official Assist tools |
| `ha-community-read` | Routine entity lookup, dashboard inspection, and automation traces through [community HA-MCP](https://github.com/homeassistant-ai/ha-mcp) in read-only mode |
| `ha-operator` | Authorized administration, reviewed file deployment, configuration validation, Supervisor diagnostics, and fallback reads |

HA Operator is an independent project. The two other servers are optional.
See the [community setup and contribution notes](docs/COMMUNITY-MCP.md).

## Build and connect

Install stable Rust. On Windows, install Visual Studio Build Tools with the
C++ workload and build from a developer terminal. SSH and file operations
also need OpenSSH. Directory transfers use `tar` locally and on the HA host.

```sh
cargo build --locked --release
```

1. Copy `.env.example` to `.env`, set `HA_URL`, and add a Home Assistant
   access token for the API actions the desktop needs. Keep this file local.
2. Run `ha-operator api ping` from the checkout using the release binary.
   If you need SSH, set up the `ha` alias and run `ha-operator ssh core-info`.
3. Register MCP with the absolute binary path, the `mcp` argument, and
   `HA_OPERATOR_ROOT` pointing to the checkout containing `.env`. Get the
   client examples and smoke test from the [setup playbook](docs/PLAYBOOKS.md#mcp-and-cli-troubleshooting).

The Rust transports currently use plain HTTP and WebSocket. Use a trusted
network or a local tunnel. Check the target and its permissions before
delegating tool access.

## Capabilities and permissions

Run `ha-operator --help` for CLI commands. Run `ha-operator capabilities` for
the full machine-readable catalog. The [published JSON](docs/capabilities.json)
contains the same catalog for this release. It uses the MCP server's tool definitions
and includes the minimum execution mode and CLI equivalents where available.

MCP starts in `observe`. `HA_MCP_MAX_MODE` defaults to `observe` and sets the
highest mode a client can request. A desktop administrator can set it to
`admin` in their local registration. `HA_OPERATOR_STATIC_CATALOG=1` makes
the tools up through that limit visible at startup for catalog-caching clients.
A call still needs the required execution mode.

Raw REST writes, arbitrary service calls, raw WebSocket commands, and
destructive Supervisor operations require `dest` mode in MCP plus
`HA_ALLOW_DESTRUCTIVE=1` and per-call confirmation. The CLI requires the flag
and `--confirm` for those commands. Admin mode still allows changes through
dedicated tools. Set the ceiling for the access you intend to delegate.

## Documentation

- [Operator playbook](docs/PLAYBOOKS.md) for client setup, setup checks, and deployment
- [Agent instructions](AGENTS.md) for safe tool selection and verification
- [Operator skill](skills/home-assistant-operator/SKILL.md) for desk-side troubleshooting
- [Architecture](docs/ARCHITECTURE.md) for transport and scope
- [MIT license](LICENSE)
