# Home Assistant operator instructions

Use HA Operator to administer a Home Assistant instance you are authorized to
manage. Read the relevant [operator playbook](docs/PLAYBOOKS.md) before making
changes. The [operator skill](skills/home-assistant-operator/SKILL.md) describes
the local routing and verification workflow.

## Choose the tool

- Start with `ha_api_ping` on `ha-operator` in `observe` mode.
- Use `ha-assist` for exposed device context and everyday device actions.
- Use `ha-community-read` for entity lookup, dashboard inspection, and
  automation traces when that server is configured.
- Use `ha-operator` for authorized configuration and file work, Supervisor,
  and fallback reads. Select `config` for validation or deployment and
  `admin` for dashboards, integration flows, or SSH diagnostics.
- If MCP is unavailable, use the installed `ha-operator` CLI with
  `HA_OPERATOR_ROOT` set to the checkout or configuration directory.

## Apply and verify

- Work from a private mirror or a local draft. Review the diff and dry run before deployment.
- Validate the on-disk configuration after any upload. Apply the relevant
  reload or restart only after a valid result. Check the affected resource
  through its API and check logs if verification fails.
- Keep `.env`, tokens, SSH keys, mirrors, logs, and household-specific data
  local. Manage Home Assistant's internal storage through supported APIs.
- Destructive operations require `HA_ALLOW_DESTRUCTIVE=1` and explicit
  confirmation. Use `--confirm` in the CLI or `confirm: true` in MCP.
  `HA_MCP_MAX_MODE` is set by the operator. Respect the connection limit.
- Treat generic REST POST, arbitrary service calls, and raw WebSocket
  commands as privileged. Prefer dedicated tools. Apply any action-specific
  confirmation requirements even when the connection already permits the tool.

For reusable Home Assistant authoring and design guidance, use
[Home Assistant Agent Skills](https://github.com/homeassistant-ai/skills).
