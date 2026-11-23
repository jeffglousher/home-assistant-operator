# Home Assistant Operator

A Rust CLI and local MCP server for administering a Home Assistant instance you manage.
The CLI and MCP tools share the same REST, WebSocket, and SSH code.

- **HTTP and WebSocket** for status, entity state, logs, configuration checks, and administrative actions.
- **SSH and SCP** for Supervisor commands, configuration snapshots, and reviewed file deployments.
- **MCP over stdio** for agent clients. The server starts in observe mode, and the operator sets the highest mode the client can request.

This is an independent operator tool. Home Assistant's built-in [MCP Server integration](https://www.home-assistant.io/integrations/mcp_server/) provides Assist tools through Home Assistant itself.

## Build and configure

Install stable Rust. SSH operations use OpenSSH. Directory transfers use `tar` locally and on the HA host. Build from the checkout:

```sh
cargo build --locked --release -p ha-cli
```

Copy `.env.example` to `.env`. Set `HA_URL` and add a Home Assistant long-lived access token for the REST and WebSocket tools you intend to use. Keep that file local. The HTTP and WebSocket clients in this release use plain HTTP/WS, so run them on a trusted network or through a local tunnel.

For SSH, configure a local OpenSSH alias named `ha` for a host that can run the Home Assistant Supervisor CLI. Verify the host key and test the connection yourself. The bridge requires noninteractive SSH authentication.

```sh
cargo run --locked -p ha-cli -- api ping
cargo run --locked -p ha-cli -- api states --domain light
cargo run --locked -p ha-cli -- ssh core-info
```

## Connect an MCP client

Configure the client to launch the built `target/release/ha` binary (`ha.exe` on Windows) with the single argument `mcp`. Set `CURSOR_HA_ROOT` in the client configuration to the absolute path of this checkout so the server finds your local `.env`. Keep the token and private key out of the MCP client configuration.

On Windows, `cargo xtask mcp-snippet` prints a Cursor configuration example. `cargo xtask install-mcp` builds the binary and adds or updates the user-level Cursor entry.

## Access and validation

Start with `HA_MCP_MAX_MODE=observe`. This gives the client read access to instance data such as entity states and logs. Increase the limit locally to `config` for file and configuration tools or `admin` for administrative tools. File tools can upload files readable by the MCP server's OS user. Use a trusted client and a token with the access you intend to delegate. The client can request a mode up to the limit you set.

Raw REST POST, arbitrary service calls, raw WebSocket commands, and other high-impact operations require `HA_ALLOW_DESTRUCTIVE=1` plus `--confirm` on the CLI or `confirm: true` in MCP. For the raw MCP tools, the operator must also allow `dest` mode. A confirmation field is a request parameter. Keep destructive operations disabled unless you intend to allow them.

Use a dedicated, private configuration mirror. Review the dry run before a push, inspect the resulting configuration, and reload only after validation. See [operator playbooks](docs/PLAYBOOKS.md).

```sh
cargo test --locked --workspace
```

The normal test run excludes live tests. Select a live test by name with `-- --ignored` only after configuring a test instance.
