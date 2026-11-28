# Read registry, integration, and log data through the configured WebSocket transport.
$ErrorActionPreference = 'Stop'
if (!$env:HA_OPERATOR_ROOT) { $env:HA_OPERATOR_ROOT = Split-Path -Parent $PSScriptRoot }
& "$PSScriptRoot\cargo-msvc.cmd" test --locked -p ha-operator smoke_ws_readonly -- --ignored
exit $LASTEXITCODE
