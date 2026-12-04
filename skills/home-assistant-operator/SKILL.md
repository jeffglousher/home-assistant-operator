---
name: home-assistant-operator
description: Diagnose and administer an authorized Home Assistant instance from a workstation using the HA Operator CLI or MCP server.
---

# Home Assistant operation

1. Read the [operator instructions](../../AGENTS.md) and the relevant
   [playbook](../../docs/PLAYBOOKS.md).
2. Verify the relevant transport. `ha_api_ping` checks REST. The dashboard
   list checks WebSocket. `ha_ssh_ro` with `core_info` checks Supervisor SSH.
3. Select `config` for validation or deployment and `admin` for dashboards,
   integration flows, or SSH diagnostics. Use the CLI with the same local
   configuration directory if MCP discovery fails.
4. Review local files and dry-run the upload before deploying. Wait for any
   background job and validate the configuration before applying changes.
   Follow the action-specific confirmation checks and verify the result.

Use [Home Assistant Agent Skills](https://github.com/homeassistant-ai/skills)
for automation design and Home Assistant conventions.
