# Resume Home Assistant work

Use this prompt in a fresh Cursor or Codex session.

```text
Read AGENTS.md and the relevant section of docs/PLAYBOOKS.md in the HA Operator checkout.

Start with ha_api_ping on ha-operator in observe mode. Use ha-assist for device context
and control, ha-community-read for entity, dashboard, and automation reads, and
ha-operator for authorized administration or fallback reads. Select config or admin
when the operation requires it. Use the installed CLI if MCP discovery fails.

Keep credentials local. Follow the destructive-operation policy in AGENTS.md.
Verify changes through the affected API before reporting success.
```

If a server is missing, use the [session smoke test and setup](./PLAYBOOKS.md#mcp-and-cli-troubleshooting).
