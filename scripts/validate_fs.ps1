# Test dry-run deployment and protected configuration paths without contacting Home Assistant.
$ErrorActionPreference = "Stop"
& "$PSScriptRoot\cargo-msvc.cmd" test --locked -p ha-operator sync::tests -- --nocapture
exit $LASTEXITCODE
