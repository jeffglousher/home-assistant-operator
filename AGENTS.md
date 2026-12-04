# HA Operator agent instructions

Use HA Operator with a Home Assistant instance you are authorized to
administer. Check the [operator playbook](docs/PLAYBOOKS.md) before changing
configuration or using Supervisor.

## Choose the transport and mode

- Start with `ha_api_ping` in `observe`. If MCP is unavailable, use
  `ha-operator api ping` with `HA_OPERATOR_ROOT` set to the local config
  directory.
- Select `config` for validation and deployment and `admin` for dashboards,
  integration flows, or SSH diagnostics. Respect the operator's configured
  mode ceiling.
- A client may have separate tools for device control, entity search, or
  automation traces. Use the available Home Assistant or community tools
  for those workflows. See the [related projects](docs/COMMUNITY-MCP.md).

## Apply and verify

- Review local changes and preview uploads with a dry run. Keep credentials,
  configuration mirrors, logs, and household-specific data local.
- Validate the uploaded configuration before applying it. Verify the
  changed resource through its API and check logs if verification fails.
- Prefer dedicated tools. Raw REST writes, arbitrary service calls, and
  raw WebSocket commands require destructive authorization and
  confirmation. Follow the [privileged command policy](docs/PLAYBOOKS.md#privileged-commands).
