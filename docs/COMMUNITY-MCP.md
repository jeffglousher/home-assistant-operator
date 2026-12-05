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
calls. Mixed tools may still appear for read operations. A dedicated token
lets you revoke one client independently. Home Assistant applies the
permissions of the account that issued the token, so two tokens from the
same account have the same access.
[HA-MCP read-only connections](https://github.com/homeassistant-ai/ha-mcp#read-only-http-connections)

## Where the tools overlap

For automation authoring, traces, and entity search, start with community
HA-MCP. Both projects can inspect dashboards, query state and logs, and do
some registry and integration work. HA Operator carries those calls so a
workstation script can diagnose a deployment through the same binary. Both
projects also cover configuration files. This project previews and
transfers files from a local tree using OpenSSH. HA-MCP provides its own
File & YAML tools through its optional Home Assistant integration.
[HA-MCP File & YAML tools](https://github.com/homeassistant-ai/ha-mcp/blob/master/docs/beta.md)

Older HA Operator checkouts included a sample launcher for an independently
installed copy of HA-MCP 9.3.0. For new installs, use the
[upstream installation guide](https://github.com/homeassistant-ai/ha-mcp).
Upstream deprecated local stdio installation in
[v9.4.0](https://github.com/homeassistant-ai/ha-mcp/releases/tag/v9.4.0).
