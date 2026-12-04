# HA Operator architecture

```text
Shell ----------------> ha-operator CLI
Agent client -- stdio -> ha-operator mcp
                          |-- HTTP REST --> Home Assistant Core
                          |-- WebSocket --> Home Assistant Core
                          +-- OpenSSH ----> /config and Supervisor CLI
```

The CLI and MCP server share their transport and validation code. An
environment file or process environment supplies the Core URL and token.
OpenSSH supplies access to the configuration directory and the Supervisor
CLI using the workstation's credentials.

The deployment workflow starts with local files. Its preview lists the
files and destination. After upload, the validator checks the files on Home
Assistant and runs the selected apply step only after a valid result.
Keep the local configuration mirror and credentials private.

The MCP server starts in `observe`. The local operator configures the
highest mode a connection can request. Clients that cache discovery can
use a static catalog through that ceiling. Execution still checks the
selected mode and applicable per-action confirmation.

See the [operator playbook](PLAYBOOKS.md) for setup and the
[related projects](COMMUNITY-MCP.md) for other Home Assistant MCP servers.
