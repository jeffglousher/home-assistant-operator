param(
    [string]$Binary = (Join-Path $PSScriptRoot '..\target\release\ha-operator.exe')
)

$ErrorActionPreference = 'Stop'
$binaryPath = (Resolve-Path -LiteralPath $Binary).Path

function Test-Discovery([bool]$StaticTools, [bool]$AllowDestructive, [string]$MaxMode = 'dest') {
    $start = [System.Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $binaryPath
    $start.Arguments = 'mcp'
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.EnvironmentVariables['HA_OPERATOR_STATIC_CATALOG'] = if ($StaticTools) { '1' } else { '0' }
    if ($MaxMode) {
        $start.EnvironmentVariables['HA_MCP_MAX_MODE'] = $MaxMode
    } else {
        $start.EnvironmentVariables.Remove('HA_MCP_MAX_MODE')
    }
    $start.EnvironmentVariables['HA_OPERATOR_ROOT'] = Split-Path -Parent $binaryPath
    $start.EnvironmentVariables['HA_ALLOW_DESTRUCTIVE'] = if ($AllowDestructive) { '1' } else { '0' }
    $start.EnvironmentVariables['HA_URL'] = 'http://127.0.0.1:1'
    $start.EnvironmentVariables['HA_TOKEN'] = 'offline-test'
    $process = [System.Diagnostics.Process]::Start($start)
    $notifications = [System.Collections.Generic.List[string]]::new()

    function Send-Rpc($message) {
        $message.jsonrpc = '2.0'
        $process.StandardInput.WriteLine(($message | ConvertTo-Json -Depth 8 -Compress))
        $process.StandardInput.Flush()
    }

    function Request-Rpc([int]$Id, [string]$Method, $Params) {
        Send-Rpc @{ id = $Id; method = $Method; params = $Params }
        $timer = [System.Diagnostics.Stopwatch]::StartNew()
        while ($timer.ElapsedMilliseconds -lt 5000) {
            $line = $process.StandardOutput.ReadLineAsync()
            $remaining = [Math]::Max(1, 5000 - [int]$timer.ElapsedMilliseconds)
            if (!$line.Wait($remaining) -or !$line.Result) {
                throw "No MCP response for request $Id"
            }
            $response = $line.Result | ConvertFrom-Json
            if ($response.method) { $notifications.Add($response.method) }
            if ($response.id -eq $Id) { return $response }
        }
        throw "No matching MCP response for request $Id"
    }

    function Set-Mode([int]$Id, [string]$Mode) {
        $reply = Request-Rpc $Id 'tools/call' @{ name = 'ha_set_mode'; arguments = @{ mode = $Mode } }
        if (!$reply.result -or $reply.result.isError) { throw "Could not select $Mode mode" }
        $body = $reply.result.content[0].text | ConvertFrom-Json
        if ($body.mode -ne $Mode) { throw "Mode response did not report $Mode" }
        $body.tool_count
    }

    function Get-Catalog([int]$Id) {
        $reply = Request-Rpc $Id 'tools/list' @{}
        if (!$reply.result.tools) { throw 'Missing MCP tool catalog' }
        $reply.result.tools.name | Sort-Object
    }

    try {
        $init = Request-Rpc 1 'initialize' @{
            protocolVersion = '2024-11-05'
            capabilities = @{}
            clientInfo = @{ name = 'ha-operator-discovery-test'; version = '1' }
        }
        if ($init.result.serverInfo.name -ne 'ha-operator') { throw 'Unexpected server' }
        Send-Rpc @{ method = 'notifications/initialized' }
        $initial = Get-Catalog 2
        if ($MaxMode -ne 'dest') {
            $expectedMax = if ($MaxMode) { $MaxMode } else { 'observe' }
            if ($initial -contains 'ha_restart' -or $initial -contains 'ha_api_post' -or
                ($initial -contains 'ha_lovelace') -ne ($expectedMax -eq 'admin')) {
                throw 'Static discovery exceeded or omitted part of the permitted catalog'
            }
            $blocked = (Request-Rpc 3 'tools/call' @{
                name = 'ha_set_mode'; arguments = @{ mode = 'dest' }
            }).result
            if (!$blocked.isError -or $blocked.content[0].text -notmatch "limits this connection to '$expectedMax'") {
                throw 'Mode selection exceeded the local ceiling'
            }
            $allowed = Set-Mode 4 $expectedMax
            if ($allowed -ne $initial.Count -or (Compare-Object $initial (Get-Catalog 5))) {
                throw 'Static discovery changed after choosing an allowed mode'
            }
            Write-Output "Static discovery ceiling passed ($expectedMax)."
            return
        }
        if (($initial -contains 'ha_lovelace') -ne $StaticTools -or
            ($initial -contains 'ha_check_config') -ne $StaticTools -or
            ($initial -contains 'ha_restart') -ne $StaticTools -or
            ($initial -contains 'ha_ssh_dest') -ne $StaticTools) {
            throw "Incorrect startup catalog (static tools: $StaticTools)"
        }

        # An invalid action can reach the handler without contacting Home Assistant.
        $probe = @{ name = 'ha_lovelace'; arguments = @{ action = 'offline_probe' } }
        $blocked = (Request-Rpc 3 'tools/call' $probe).result
        if (!$blocked.isError -or $blocked.content[0].text -notmatch "requires mode 'admin'.*ha_set_mode") {
            throw 'Admin invocation was not rejected in observe mode'
        }

        $configCount = Set-Mode 4 'config'
        $config = Get-Catalog 5
        if ($config.Count -ne $configCount -or $config -notcontains 'ha_check_config' -or
            ($config -contains 'ha_lovelace') -ne $StaticTools) {
            throw 'Incorrect config catalog'
        }
        $adminCount = Set-Mode 6 'admin'
        $admin = Get-Catalog 7
        if ($admin.Count -ne $adminCount -or $admin -notcontains 'ha_lovelace' -or
            ($admin -contains 'ha_restart') -ne $StaticTools) {
            throw 'Incorrect admin catalog'
        }
        $adminProbe = (Request-Rpc 8 'tools/call' $probe).result
        if (!$adminProbe.isError -or $adminProbe.content[0].text -notmatch "unknown action 'offline_probe'") {
            throw 'Admin mode did not admit the Lovelace handler'
        }
        $blocked = (Request-Rpc 18 'tools/call' @{
            name = 'ha_validate'; arguments = @{ apply = 'none'; push_force = $true }
        }).result
        if (!$blocked.isError -or $blocked.content[0].text -notmatch 'upload requires dest mode') {
            throw 'Combined validator admitted a forced upload in admin mode'
        }

        # Supply exactly one of the two requirements to the loopback-only process.
        $restart = @{ name = 'ha_restart'; arguments = @{ confirm = !$AllowDestructive; wait = $true } }
        $blocked = (Request-Rpc 9 'tools/call' $restart).result
        if (!$blocked.isError -or $blocked.content[0].text -notmatch "requires mode 'dest'") {
            throw 'Restart invocation was not rejected in admin mode'
        }
        $validate = @{ name = 'ha_validate'; arguments = @{ apply = 'restart'; wait = $true } }
        $blocked = (Request-Rpc 17 'tools/call' $validate).result
        if (!$blocked.isError -or $blocked.content[0].text -notmatch 'Restart requires dest mode') {
            throw 'Combined validator admitted restart in admin mode'
        }
        $destCount = Set-Mode 10 'dest'
        $dest = Get-Catalog 11
        if ($dest.Count -ne $destCount -or $dest -notcontains 'ha_restart' -or $dest -notcontains 'ha_ssh_dest') {
            throw 'Incorrect DEST catalog'
        }
        $blocked = (Request-Rpc 12 'tools/call' $restart).result
        $rejection = if ($AllowDestructive) { 'pass --confirm' } else { 'set HA_ALLOW_DESTRUCTIVE=1' }
        if (!$blocked.isError -or $blocked.content[0].text -notmatch $rejection) {
            throw 'Restart invocation ignored a missing destructive-operation requirement'
        }
        $rawTools = @(
            @{ name = 'ha_api_post'; arguments = @{ path = '/api/offline'; confirm = !$AllowDestructive } },
            @{ name = 'ha_call_service'; arguments = @{ domain = 'offline'; service = 'probe'; confirm = !$AllowDestructive } },
            @{ name = 'ha_ws_send'; arguments = @{ typ = 'offline/probe'; confirm = !$AllowDestructive } }
        )
        $requestId = 19
        foreach ($probeArgs in $rawTools) {
            $blocked = (Request-Rpc $requestId 'tools/call' $probeArgs).result
            if (!$blocked.isError -or $blocked.content[0].text -notmatch $rejection) {
                throw "$($probeArgs.name) ignored a missing destructive-operation requirement"
            }
            $requestId++
        }
        if ($StaticTools -and ((Compare-Object $initial $config) -or
            (Compare-Object $initial $admin) -or (Compare-Object $initial $dest))) {
            throw 'Static catalog changed after a mode switch'
        }
        $observeCount = Set-Mode 13 'observe'
        $observe = Get-Catalog 14
        if ($observe.Count -ne $observeCount -or (Compare-Object $initial $observe)) {
            throw 'Observe catalog was not restored'
        }
        $expected = if ($StaticTools) { 0 } else { 4 }
        if (@($notifications | Where-Object { $_ -eq 'notifications/tools/list_changed' }).Count -ne $expected) {
            throw "Incorrect discovery notifications (static tools: $StaticTools)"
        }
        $blocked = (Request-Rpc 15 'tools/call' $probe).result
        if (!$blocked.isError -or $blocked.content[0].text -notmatch "Current mode is 'observe'") {
            throw 'Admin invocation was not rejected after returning to observe'
        }
        $unknown = Request-Rpc 16 'tools/call' @{ name = 'ha_missing'; arguments = @{} }
        if ($unknown.error.code -ne -32602) {
            throw 'Unknown tool was not rejected at the protocol level'
        }
        Write-Output "Discovery passed (static tools: $StaticTools)"
    } finally {
        $process.StandardInput.Close()
        if (!$process.WaitForExit(1000)) { $process.Kill() }
        $process.Dispose()
    }
}

Test-Discovery $false $true
Test-Discovery $true $false
Test-Discovery $true $false 'admin'
Test-Discovery $true $false ''
