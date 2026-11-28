# Exercise the configured read-only Supervisor SSH commands and offline allowlist checks.
$ErrorActionPreference = 'Stop'
if (!$env:HA_OPERATOR_ROOT) { $env:HA_OPERATOR_ROOT = Split-Path -Parent $PSScriptRoot }
$env:HA_VALIDATE_SSH = '1'
& "$PSScriptRoot\cargo-msvc.cmd" test --locked -p ha-operator ssh_ha -- --include-ignored
exit $LASTEXITCODE
