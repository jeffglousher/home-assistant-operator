"""Start the pinned community HA-MCP server as a local read-only stdio process."""

import argparse
from importlib.metadata import version
import os
from pathlib import Path

from dotenv import dotenv_values


HA_MCP_VERSION = "9.3.0"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("operator_root", type=Path, help="Checkout containing the local .env")
    args = parser.parse_args()

    if version("ha-mcp") != HA_MCP_VERSION:
        parser.exit(1, f"Install ha-mcp=={HA_MCP_VERSION} in the launcher environment.\n")

    config = dotenv_values(args.operator_root / ".env", interpolate=False)
    url = config.get("HA_URL")
    token = config.get("HA_MCP_TOKEN") or config.get("HA_TOKEN")
    if not url or not token:
        parser.exit(1, "Set HA_URL and HA_MCP_TOKEN or HA_TOKEN in the operator .env.\n")

    runtime = Path(__file__).resolve().parent
    os.chdir(runtime)
    os.environ.update(
        HOMEASSISTANT_URL=url,
        HOMEASSISTANT_TOKEN=token,
        HA_MCP_CONFIG_DIR=str(runtime / "state"),
        READ_ONLY_MODE="true",
        HA_MCP_DISABLE_SETTINGS_UI="1",
        HA_MCP_DISABLE_UPDATE_CHECK="1",
        FASTMCP_SHOW_SERVER_BANNER="false",
        FASTMCP_CHECK_FOR_UPDATES="off",
        ENABLE_TOOL_SEARCH="false",
        ENABLE_CODE_MODE="false",
        ENABLE_BETA_FEATURES="false",
        ENABLE_SNAPSHOT_ACTIONS="false",
    )

    # Verify effective settings, including any persisted upstream overrides.
    from ha_mcp.config import get_global_settings

    if not get_global_settings().read_only_mode:
        parser.exit(1, "HA-MCP did not start in read-only mode.\n")

    from ha_mcp.__main__ import main as run_stdio

    run_stdio()


if __name__ == "__main__":
    main()
