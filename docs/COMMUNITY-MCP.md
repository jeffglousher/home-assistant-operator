# Community HA-MCP

Use [community HA-MCP](https://github.com/homeassistant-ai/ha-mcp) for entity
lookup, dashboard inspection, and automation traces. The optional local
launcher registers it as `ha-community-read` and verifies read-only mode
before serving any tools.

Keep HA Operator for the desktop CLI, allowed SSH diagnostics, deployment
from a reviewed file tree, and the upload, validation, and apply sequence.
Evaluate overlap workflow by workflow. Before using community write tools,
verify permissions, failure behavior, a complete round trip, and rollback
against a disposable Home Assistant instance.

## Windows setup

Run this from the HA Operator checkout with `uv` installed. The client starts
the pinned Python environment on demand over stdio.

```powershell
$operator = (Get-Location).Path
$runtime = Join-Path $env:LOCALAPPDATA 'ha-operator\community\9.3.0'
$venv = Join-Path $runtime 'venv'
$python = Join-Path $venv 'Scripts\python.exe'
uv venv --python 3.14 $venv
uv pip install --only-binary ':all:' --python $python 'ha-mcp==9.3.0'
Copy-Item -LiteralPath '.\scripts\ha-mcp-community.py' -Destination $runtime
```

Set the command to the resolved `$python` path. Pass `-I`, `-X`, `utf8`, the
absolute launcher path, and the absolute `$operator` path as separate arguments.
Use `mcpServers.ha-community-read` in Cursor and
`[mcp_servers.ha-community-read]` in Codex. The UTF-8 flag keeps Windows
stderr readable by the client.

The launcher reads `HA_URL` and `HA_MCP_TOKEN` or `HA_TOKEN` from the
operator's local `.env`. Keep the credential local. Home Assistant enforces
the credential's permissions independently of the launcher's read-only mode.
In a fresh session, check `ha_get_state` with a known entity and verify
that the client lists the read tools you need.

## Contributing upstream

Use [Home Assistant Agent Skills](https://github.com/homeassistant-ai/skills)
for authoring and design. When a reproducible issue belongs in community
HA-MCP, include the client and server versions, transport, expected behavior,
and a small reproduction. See the [upstream contribution guide](https://github.com/homeassistant-ai/ha-mcp/blob/master/CONTRIBUTING.md).
