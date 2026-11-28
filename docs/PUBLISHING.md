# Contributing and publishing

Keep credentials, populated client configuration, SSH keys, private mirrors,
logs, and household data on the operator machine. Use example addresses
and synthetic fixtures in source and documentation.

Run `cargo test --locked --workspace`. The normal suite skips tests that need
a live installation. Run the named live probes only after configuring the
target instance. The [operator playbook](PLAYBOOKS.md) includes read-only
MCP probes and the standalone validation checks.

Review changes to transport, tool descriptions, access mode, and command
examples together. `ha-operator capabilities` derives schemas from the live
router. Regenerate `docs/capabilities.json` from the release binary when adding a tool or changing its mode.

For gaps in community HA-MCP, follow the [upstream contribution
guide](https://github.com/homeassistant-ai/ha-mcp/blob/master/CONTRIBUTING.md).
Keep a reproducible case, expected behavior, and version information. Use a
disposable Home Assistant instance for write tests.
