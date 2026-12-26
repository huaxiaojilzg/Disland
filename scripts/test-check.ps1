#Requires -Version 7.4
# Exercise the release executable with isolated, synthetic data. Never read a real profile.
param([string]$Executable = (Join-Path $PSScriptRoot '..\target\release\disland.exe'))
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$target = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\target'))
$run = Join-Path $target ('check-' + [guid]::NewGuid().ToString('N'))
$root = Join-Path $run 'PRIVATE_ROOT'
$local = Join-Path $run 'PRIVATE_LOCAL'
$state = Join-Path $local 'state.json'
$sessions = Join-Path $root 'sessions'
$rollout = Join-Path $sessions 'rollout-PRIVATE_THREAD.jsonl'
$index = Join-Path $root 'session_index.jsonl'
$now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
$head = '{"type":"session_meta","payload":{"id":"PRIVATE_THREAD","source":"vscode"}}'
$start = '{"type":"event_msg","payload":{"type":"task_started","turn_id":"PRIVATE_JOB","started_at":' + $now + '}}'
$end = '{"type":"event_msg","payload":{"type":"task_complete","turn_id":"PRIVATE_JOB","last_agent_message":"PRIVATE_BODY","completed_at":' + ($now+1) + '}}'

function Assert-Diagnostic([int]$Code, [string[]]$Expected) {
    $info = [Diagnostics.ProcessStartInfo]::new($exe,'--check')
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.Environment['CODEX_HOME'] = $root
    $info.Environment['DISLAND_DATA_DIR'] = $local
    $info.Environment['CODEX_THREAD_ID'] = 'PRIVATE_THREAD'
    $child = [Diagnostics.Process]::Start($info)
    try {
        if (!$child.WaitForExit(10000)) { $child.Kill(); throw 'Diagnostic timed out' }
        $out = $child.StandardOutput.ReadToEnd().Trim()
        $err = $child.StandardError.ReadToEnd()
        if (($out+$err) -match 'PRIVATE_|[\\/:]|\.jsonl|[a-f0-9]{32}') { throw 'Unexpected sensitive diagnostic output' }
        if ($child.ExitCode -ne $Code -or $err) { throw "Unexpected exit or stderr. $out" }
        foreach ($field in $Expected) {
            if ($field -notin ($out -split ' ')) { throw "Expected $field in $out" }
        }
        Write-Output $out
    } finally { $child.Dispose() }
}
try {
    New-Item -ItemType Directory -Path $run | Out-Null
    Assert-Diagnostic 1 @('source=offline','directory=Missing','settings_ok=true')
    New-Item -ItemType Directory -Path $sessions | Out-Null
    Assert-Diagnostic 0 @('source=Ready','tasks=0','logs=0','index=Some(Missing)')
    [IO.File]::WriteAllText($rollout,"$head`nPRIVATE_BAD_RECORD`n")
    Assert-Diagnostic 1 @('source=Partial','tasks=0','malformed=1')
    $large = '{"type":"response_item","payload":"' + ('x' * 2MB) + '"}'
    [IO.File]::WriteAllText($rollout,"$head`n$start`n$large`n$end`n")
    Assert-Diagnostic 0 @('source=Ready','tasks=1','running=0','malformed=0','oversized=1')
    [IO.File]::WriteAllText($rollout,"$head`n$start`n"+$end.Substring(0,20))
    Assert-Diagnostic 0 @('source=Ready','tasks=1','running=1','unfinished=1','unnamed=1','current_running=Some(true)')
    [IO.File]::AppendAllText($rollout,$end.Substring(20)+"`n$end`n")
    Assert-Diagnostic 0 @('tasks=1','running=0','unfinished=0','current_running=Some(false)')
    $unknown = $end.Replace('"completed_at"', '"status":"PRIVATE_FUTURE","completed_at"')
    [IO.File]::WriteAllText($rollout,"$head`n$start`n$unknown`n")
    Assert-Diagnostic 1 @('source=Partial','tasks=1','running=0','pending=1','unknown=1')
    $old = $start.Replace($now.ToString(),($now-3600000).ToString())
    [IO.File]::WriteAllText($rollout,"$head`n$old`n")
    [IO.File]::WriteAllText($index,'{"id":"PRIVATE_THREAD","thread_name":"PRIVATE_TITLE"}'+"`n")
    Assert-Diagnostic 0 @('source=Ready','named=1','pending=1','running=0','unread=0')
    if (Test-Path -LiteralPath $local) { throw 'Read-only check created a state directory' }
    New-Item -ItemType Directory -Path $local | Out-Null
    $legacy = '{"theme":"neko","baseline":1,"marks":{}}'
    [IO.File]::WriteAllText($state,$legacy)
    [IO.File]::WriteAllText($rollout,"$head`n$start`n$end`n")
    $hash = (Get-FileHash -LiteralPath $rollout).Hash
    Assert-Diagnostic 0 @('source=Ready','named=1','pending=0','unread=1','settings_ok=true')
    if ([IO.File]::ReadAllText($state) -ne $legacy) { throw 'Check migrated a legacy file' }
    [IO.File]::WriteAllText($state,'{"version":999,"secret":"PRIVATE_TOKEN"}')
    Assert-Diagnostic 1 @('storage=Some(Unsupported)','settings_ok=false')
    [IO.File]::WriteAllText($state,'{"bad":"PRIVATE_TOKEN"')
    Assert-Diagnostic 1 @('storage=Some(Damaged)','settings_ok=false')
    if ((Get-FileHash -LiteralPath $rollout).Hash -ne $hash) { throw 'Source was modified' }
    $root = Join-Path $run 'PRIVATE_OFFLINE'
    Assert-Diagnostic 1 @('source=offline','directory=Missing','storage=Some(Damaged)','settings_ok=false')
    if ([IO.File]::ReadAllText($state) -ne '{"bad":"PRIVATE_TOKEN"') { throw 'Check rewrote broken state' }
    Write-Output 'PASS: read-only CLI, source health, long tasks, index, unknown outcomes and redaction'
} finally {
    if (Test-Path -LiteralPath $run) {
        $path = (Resolve-Path -LiteralPath $run).Path
        if ([IO.Path]::GetDirectoryName($path) -eq $target -and [IO.Path]::GetFileName($path) -match '^check-[a-f0-9]{32}$') {
            Remove-Item -LiteralPath $path -Recurse -Force
        }
    }
}
