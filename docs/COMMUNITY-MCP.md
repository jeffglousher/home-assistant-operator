# Related Home Assistant tools

- **HA Operator** is a workstation CLI and optional MCP server. Use it for
  reviewed local file deployments, configuration validation, and allowlisted
  Supervisor operations over OpenSSH.
- **Community HA-MCP** covers entity search, automation and script
  management, dashboards, and administrative tools. Its optional File & YAML
  integration covers some of the same deployment work. Follow upstream for
  installation, read-only access, and supported Home Assistant versions.
  [Community HA-MCP](https://github.com/homeassistant-ai/ha-mcp)
- **Home Assistant’s built-in MCP server** exposes the AI tool sets enabled
  in Home Assistant. For device control, select the **Device control** URL
  in Settings → System → AI. Current Home Assistant versions list it as
  `/api/mcp/assist`. The main endpoint can grant wider access based on its
  configuration. [Home Assistant MCP documentation](https://www.home-assistant.io/integrations/mcp_server/#configuration-options)

When you enable Community HA-MCP's Read Only Mode, the server blocks write
calls. Mixed tools may still appear for read operations. Give each client
a dedicated credential with the minimum Home Assistant permissions it needs.
Home Assistant applies the permissions of that credential's account.
[HA-MCP read-only connections](https://github.com/homeassistant-ai/ha-mcp#read-only-http-connections)

Older HA Operator checkouts included a sample launcher for an independently
installed copy of HA-MCP 9.3.0. For new installs, use the
[upstream installation guide](https://github.com/homeassistant-ai/ha-mcp).
Upstream deprecated local stdio installation in
[v9.4.0](https://github.com/homeassistant-ai/ha-mcp/releases/tag/v9.4.0).
