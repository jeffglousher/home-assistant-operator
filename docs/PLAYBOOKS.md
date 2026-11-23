# Operator playbooks

Start with `ha api ping`. Compare the state through Home Assistant before making changes. Run `ha --help` and the relevant subcommand's help to see the available operations.

For file changes, pull a configuration copy into a dedicated mirror. A pull updates files as it receives them and leaves other local files in place. If a pull fails, retry it before using the mirror. Keep the mirror out of Git. Preview a push with `--dry-run`, keep a backup of the target files, and run `ha api check-config` after upload. Reload the affected integration if it supports reload. Verify with state and logs.

Use Home Assistant's **Settings > Voice assistants > Expose** controls to choose the entities Assist can use. Keep accounts, tokens, keys, `secrets.yaml`, `.storage` and configuration exports out of any published repository.
