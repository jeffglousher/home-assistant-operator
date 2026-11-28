# Run the operator transport checks and validate live configuration when the CLI is built.
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot

$checks = @(
    @{ Name = "REST"; Script = "validate_rest.ps1" },
    @{ Name = "FS"; Script = "validate_fs.ps1" },
    @{ Name = "SSH"; Script = "validate_ssh.ps1" },
    @{ Name = "WS"; Script = "validate_ws.ps1" }
)

$ran = 0
$failed = @()

foreach ($check in $checks) {
    $path = Join-Path $PSScriptRoot $check.Script
    if (-not (Test-Path $path)) {
        Write-Host ("SKIP {0} - {1} missing" -f $check.Name, $check.Script)
        continue
    }
    Write-Host ("RUN  {0} - {1}" -f $check.Name, $check.Script)
    & $path
    if ($LASTEXITCODE -ne 0) {
        $failed += $check.Name
        Write-Host ("FAIL {0} exit={1}" -f $check.Name, $LASTEXITCODE)
    }
    else {
        Write-Host ("OK   {0}" -f $check.Name)
    }
    $ran++
}

# A local build can check configuration without applying changes.
$haCandidates = @(
    (Join-Path $Root "target\release\ha-operator.exe"),
    (Join-Path $Root "target\debug\ha-operator.exe"),
    (Join-Path $Root "target\x86_64-pc-windows-msvc\release\ha-operator.exe"),
    (Join-Path $Root "target\x86_64-pc-windows-msvc\debug\ha-operator.exe")
)
$ha = $haCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($ha) {
    Write-Host ("RUN  VALIDATE - {0} validate --apply none" -f $ha)
    & $ha validate --apply none
    if ($LASTEXITCODE -ne 0) {
        $failed += "VALIDATE"
        Write-Host ("FAIL VALIDATE exit={0}" -f $LASTEXITCODE)
    }
    else {
        Write-Host "OK   VALIDATE"
    }
    $ran++
}
else {
    Write-Host "SKIP VALIDATE - ha-operator executable not found (build with scripts\cargo-msvc.cmd build --locked --release)"
}

if ($ran -eq 0) {
    Write-Host "admin_validate: No validation checks ran."
    exit 0
}

if ($failed.Count -gt 0) {
    Write-Host ("admin_validate FAILED: {0}" -f ($failed -join ", "))
    exit 1
}

Write-Host ("admin_validate OK ({0} steps)" -f $ran)
exit 0
