# Exercise the configured REST transport and the offline REST invariants.
$ErrorActionPreference = 'Stop'
if (!$env:HA_OPERATOR_ROOT) { $env:HA_OPERATOR_ROOT = Split-Path -Parent $PSScriptRoot }
$env:HA_REST_LIVE = '1'
& "$PSScriptRoot\cargo-msvc.cmd" test --locked -p ha-operator rest_ -- --include-ignored
exit $LASTEXITCODE
