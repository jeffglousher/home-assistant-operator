---
name: home-assistant-operator
description: Diagnose and administer an existing Home Assistant instance using HA Operator, its CLI, and the Assist and community MCP servers. Use for Home Assistant connectivity, integration and dashboard work, configuration validation, and Supervisor triage.
---

# Home Assistant operation

1. Read the repository's [operator instructions](../../AGENTS.md) and the relevant [playbook](../../docs/PLAYBOOKS.md).
2. Use `ha-assist` for device context and authorized device actions. Use `ha-community-read` for entity lookup, dashboard inspection, and automation traces. Use `ha-operator` for authorized changes and fallback reads, the config mirror for file changes, and SSH for filesystem or Supervisor access.
3. Start with a read-only probe of the relevant path. `ha_api_ping` verifies REST. The dashboard list verifies the Lovelace WebSocket path. `ha_ssh_ro` with `core_info` verifies Supervisor access over SSH.
4. Select the required `ha-operator` execution mode before calling a config or admin tool. If a mode change succeeds but the client keeps its initial tool list, use the installed CLI from the stable operator checkout. Follow [MCP and CLI troubleshooting](../../docs/PLAYBOOKS.md#mcp-and-cli-troubleshooting) for exact commands and the T3 startup setting.
5. Apply changes through the relevant playbook. Keep credentials, mirrors and raw household data local. Treat generic REST POST, service and raw WebSocket tools as privileged, and apply the repository's DEST policy before any destructive operation. Verify the changed resource, await any job to completion, and report the verification result.

For automation design and Home Assistant conventions, consult the community
[Home Assistant Agent Skills](https://github.com/homeassistant-ai/skills).
