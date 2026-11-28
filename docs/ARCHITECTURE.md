# HA Operator architecture

A Cursor or Codex setup can start three local MCP processes. Each connects to Home
Assistant over the LAN. The operator CLI can use its transports directly when
an MCP client has a discovery or startup problem.

```text
Cursor / Codex
  ha-assist          -> mcp-proxy          -> Home Assistant /api/mcp
  ha-community-read  -> community HA-MCP  -> Home Assistant REST / WebSocket
  ha-operator        -> ha-operator mcp  -> Home Assistant REST / WebSocket / SSH

ha-operator CLI                           -> same operator transports
```

## Access paths

- **Assist.** The official `mcp_server` integration exposes the AI tools and
  entities configured in Home Assistant. The local proxy uses Streamable HTTP.
- **Community reads.** The launcher pins HA-MCP and verifies read-only mode at
  startup. Use it for entity lookup, dashboard inspection, and automation traces.
- **REST and WebSocket administration.** The Rust CLI and MCP share API code
  for configuration checks, registries, dashboards, and integration flows.
- **Configuration files.** Pull `/config` into the local mirror. Review edits,
  dry-run deployment, validate the files on the server, then apply and verify.
- **Supervisor.** The SSH transport runs allowlisted Supervisor commands.
  The remote command uses the Home Assistant OS `ha` executable.

The operator's stdio server uses the Rust `rmcp` SDK. The startup catalog can
be static for clients that cache tools. The execution mode and per-action
confirmation checks still apply to calls.

## Credentials and data

The operator checkout contains `.env.example`. Local credentials go in
`.env`, which is ignored by Git. The config mirror and SSH keys stay local.
See the [operator playbooks](./PLAYBOOKS.md) for protected paths and backups.
