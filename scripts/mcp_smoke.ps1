param(
    [string]$Root = (Split-Path -Parent $PSScriptRoot),
    [string]$Binary,
    [switch]$CheckSsh
)

$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path -LiteralPath $Root).Path
if (!$Binary) { $Binary = Join-Path $Root 'target\release\ha-operator.exe' }

$start = [Diagnostics.ProcessStartInfo]::new()
$start.FileName = (Resolve-Path -LiteralPath $Binary).Path
$start.Arguments = 'mcp'
$start.UseShellExecute = $false
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$start.EnvironmentVariables['HA_OPERATOR_ROOT'] = $Root
$start.EnvironmentVariables['HA_OPERATOR_STATIC_CATALOG'] = '1'
$start.EnvironmentVariables['HA_MCP_MAX_MODE'] = 'admin'
$start.EnvironmentVariables['HA_ALLOW_DESTRUCTIVE'] = '0'
$process = [Diagnostics.Process]::Start($start)

function Send-Rpc([hashtable]$Message) {
    $Message.jsonrpc = '2.0'
    $process.StandardInput.WriteLine(($Message | ConvertTo-Json -Depth 8 -Compress))
    $process.StandardInput.Flush()
}

function Request-Rpc([int]$Id, [string]$Method, [hashtable]$Params) {
    Send-Rpc @{ id = $Id; method = $Method; params = $Params }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.ElapsedMilliseconds -lt 20000) {
        $line = $process.StandardOutput.ReadLineAsync()
        $remaining = [Math]::Max(1, 20000 - [int]$timer.ElapsedMilliseconds)
        if (!$line.Wait($remaining) -or !$line.Result) {
            throw "No MCP response for $Method (request $Id)"
        }
        $reply = $line.Result | ConvertFrom-Json
        if ($reply.id -eq $Id) {
            if ($reply.error -or !$reply.result) { throw "$Method failed (request $Id)" }
            return $reply.result
        }
    }
    throw "Timed out waiting for $Method (request $Id)"
}

function Invoke-Tool([int]$Id, [string]$Name, [hashtable]$Arguments) {
    $result = Request-Rpc $Id 'tools/call' @{ name = $Name; arguments = $Arguments }
    if ($result.isError) { throw "$Name returned a tool error" }
    return $result.content[0].text
}

function Select-Mode([int]$Id, [string]$Mode) {
    $body = Invoke-Tool $Id 'ha_set_mode' @{ mode = $Mode } | ConvertFrom-Json
    if (!$body.ok -or $body.mode -ne $Mode) { throw "Could not select $Mode mode" }
}

try {
    $initial = Request-Rpc 1 initialize @{
        protocolVersion = '2024-11-05'
        capabilities = @{}
        clientInfo = @{ name = 'ha-operator-smoke'; version = '1' }
    }
    if ($initial.serverInfo.name -ne 'ha-operator') { throw 'Unexpected MCP server identity' }
    Send-Rpc @{ method = 'notifications/initialized' }
    $tools = (Request-Rpc 2 'tools/list' @{}).tools
    foreach ($name in @('ha_api_ping', 'ha_lovelace', 'ha_set_mode', 'ha_ssh_ro')) {
        if ($tools.name -notcontains $name) { throw "Missing $name in the startup catalog" }
    }
    if ((Invoke-Tool 3 'ha_api_ping' @{}) -notmatch 'API running') {
        throw 'Home Assistant API health check failed'
    }
    Select-Mode 4 'config'
    $config = Invoke-Tool 5 'ha_check_config' @{} | ConvertFrom-Json
    if ($config.result -ne 'valid') { throw 'Home Assistant reported invalid configuration' }
    Select-Mode 6 'admin'
    $dashboards = Invoke-Tool 7 'ha_lovelace' @{ action = 'dashboards' }
    if (!$dashboards.TrimStart().StartsWith('[')) { throw 'Expected a dashboard list' }
    if ($CheckSsh) {
        $null = Invoke-Tool 8 'ha_ssh_ro' @{ action = 'core_info' }
    }
    Select-Mode 9 'observe'
    Write-Output "HA Operator smoke passed ($($tools.Count) tools at startup)."
} finally {
    $process.StandardInput.Close()
    if (!$process.WaitForExit(1000)) { $process.Kill() }
    $process.Dispose()
}
