#Requires -Version 7.4
<#
Run on an interactive Windows desktop with a primary work area of at least
800 x 540 logical pixels. Only synthetic sessions are passed to the child.
#>
param(
    [string]$Executable = (Join-Path $PSScriptRoot '..\target\release\disland.exe'),
    [switch]$Capture
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$target = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\target'))
$run = Join-Path $target ("test-" + [guid]::NewGuid().ToString('N'))
$homeDir = Join-Path $run 'codex'
$dataDir = Join-Path $run 'local'
$logs = Join-Path $homeDir 'sessions\2026\01\02'
$state = Join-Path $dataDir 'state.json'
$images = Join-Path $target 'windows-smoke'
$childEnv = @{ CODEX_HOME = $homeDir; DISLAND_DATA_DIR = $dataDir }

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
if (-not ('DislandSmoke' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DislandSmoke {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, int msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern int GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern int GetWindowRgn(IntPtr h, IntPtr r);
    [DllImport("gdi32.dll")] public static extern IntPtr CreateRectRgn(int x, int y, int w, int h);
    [DllImport("gdi32.dll")] public static extern bool PtInRegion(IntPtr r, int x, int y);
    [DllImport("gdi32.dll")] public static extern bool DeleteObject(IntPtr r);
}
'@
}

function Assert-Island([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}

function Wait-Island([scriptblock]$Query, [string]$Message) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) { throw "Unexpected exit $($app.ExitCode)" }
        $result = & $Query
        if ($result) { return $result }
        Start-Sleep -Milliseconds 100
    } while ($watch.Elapsed.TotalSeconds -lt 15)
    $size = if ($window) { $window.Current.BoundingRectangle.Size }
    throw "Timeout waiting for $Message (window $size)"
}

function New-TestSessions {
    New-Item -ItemType Directory -Path $logs, $dataDir | Out-Null
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    @{theme='obsidian'; baseline=$now-900000; marks=@{}} | ConvertTo-Json -Compress |
        Set-Content -LiteralPath $state -Encoding utf8
    $titles = '修复登录超时', '更新接口文档', '优化搜索体验', '补齐单元测试', '整理主题配置', '调整窗口圆角'
    $age = 60, 480, 138, 342, 726, 1080
    $index = for ($i=1; $i -le 6; $i++) {
        $key = "demo-$i"
        $at = $now - $age[$i-1]*1000
        $file = Join-Path $logs "rollout-$key.jsonl"
        $rows = @(
            @{type='session_meta'; payload=@{id=$key; source='vscode'; thread_source='user'}}
            @{type='event_msg'; payload=@{type='task_started'; turn_id="turn-$i"; started_at=$at-64000}}
        )
        if ($i -in 1,2,6) {
            $rows += @{type='event_msg'; payload=@{type='task_complete'; turn_id="turn-$i"; completed_at=$at; duration_ms=64000}}
        } else {
            $rows[1].payload.started_at = $at
            $item = @('CommandExecution','FileChange','McpToolCall')[$i-3]
            $rows += @{type='event_msg'; payload=@{type='item_completed'; turn_id="turn-$i"; item=@{type=$item}}}
        }
        $rows | ForEach-Object { ConvertTo-Json $_ -Depth 5 -Compress } |
            Set-Content -LiteralPath $file -Encoding utf8
        @{id=$key; thread_name=$titles[$i-1]} | ConvertTo-Json -Compress
    }
    $index | Set-Content -LiteralPath (Join-Path $homeDir 'session_index.jsonl') -Encoding utf8
}

function Start-TestIsland {
    Start-Process -FilePath $exe -WorkingDirectory $run -Environment $childEnv -WindowStyle Hidden -PassThru
}

function Get-TestWindow {
    $filter = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ProcessIdProperty, $app.Id)
    $desktop = [Windows.Automation.AutomationElement]::RootElement
    $children = $desktop.FindAll([Windows.Automation.TreeScope]::Children, $filter)
    $children | Where-Object { $_.Current.ClassName -like 'Disland.CodexIsland.*' } | Select-Object -First 1
}

function Stop-TestIsland {
    if (!$app -or $app.HasExited) { return }
    $window = Get-TestWindow
    if ($window) {
        [void][DislandSmoke]::PostMessageW($window.Current.NativeWindowHandle, 0x10, 0, 0)
    }
    if (!$app.WaitForExit(6000)) {
        $app.Kill()
        throw 'Test window failed to close'
    }
    Assert-Island ($app.ExitCode -eq 0) 'Non-zero exit'
}

function Get-IslandButtons {
    $buttons = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Button)
    $window.FindAll([Windows.Automation.TreeScope]::Descendants, $buttons)
}

function Wait-Button([string]$Label) {
    Wait-Island { Get-IslandButtons | Where-Object { $_.Current.Name -eq $Label } | Select-Object -First 1 } $Label
}

function Invoke-Button([string]$Label) {
    $null = Wait-Button $Label
    # The accessibility tree updates before the resized WebView is painted.
    # Let the 160 ms transition finish, then focus the element as a user would.
    Start-Sleep -Milliseconds 200
    $btn = Wait-Button $Label
    $btn.SetFocus()
    Write-Verbose "Invoking $Label"
    # WebView2 exposes aria-pressed filters as toggle buttons.
    $pattern = $null
    if ($btn.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
        $pattern.Toggle()
    } else {
        $btn.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
}

function Save-TestImage([string]$Name) {
    if (!$Capture) { return }
    Start-Sleep -Milliseconds 320
    $size = $window.Current.BoundingRectangle
    $bmp = [Drawing.Bitmap]::new([int]$size.Width, [int]$size.Height)
    $graphics = [Drawing.Graphics]::FromImage($bmp)
    try {
        $dc = $graphics.GetHdc()
        try { $ok = [DislandSmoke]::PrintWindow($window.Current.NativeWindowHandle, $dc, 2) }
        finally { $graphics.ReleaseHdc($dc) }
        Assert-Island $ok 'Failed to capture the test window'
        $bmp.Save((Join-Path $images "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $graphics.Dispose()
        $bmp.Dispose()
    }
}

function Test-CompactWindow {
    $h = $window.Current.NativeWindowHandle
    $scale = [DislandSmoke]::GetDpiForWindow($h) / 96
    $size = $window.Current.BoundingRectangle
    Assert-Island ([math]::Abs($size.Width-648*$scale) -le 1) 'Compact width'
    Assert-Island ([math]::Abs($size.Height-44*$scale) -le 1) 'Compact height'
    $region = [DislandSmoke]::CreateRectRgn(0,0,0,0)
    try {
        Assert-Island ([DislandSmoke]::GetWindowRgn($h,$region) -gt 0) 'Missing input region'
        Assert-Island (![DislandSmoke]::PtInRegion($region,0,0)) 'Corner intercepts mouse input'
        Assert-Island ([DislandSmoke]::PtInRegion($region,100,20)) 'Interior misses input'
    } finally { [void][DislandSmoke]::DeleteObject($region) }
    Write-Output "Compact window $($size.Width) x $($size.Height) at $($size.X), $($size.Y), scale $scale"
}

$app = $null
try {
    New-TestSessions
    if ($Capture) { New-Item -ItemType Directory -Path $images -Force | Out-Null }
    $before = [DislandSmoke]::GetForegroundWindow()
    $app = Start-TestIsland
    $window = Wait-Island { Get-TestWindow } 'startup'
    $null = Wait-Button '未读，修复登录超时'
    Assert-Island ($before -eq [DislandSmoke]::GetForegroundWindow()) 'Foreground changed at startup'
    $labels = @(Get-IslandButtons | ForEach-Object { $_.Current.Name })
    Assert-Island ($labels.Count -eq 5 -and $labels[2] -eq '进行中，优化搜索体验' -and
        $labels[3] -eq '进行中，补齐单元测试') 'Wrong shortlist'
    Test-CompactWindow
    Save-TestImage 'compact'

    $duplicate = Start-TestIsland
    Assert-Island ($duplicate.WaitForExit(5000) -and $duplicate.ExitCode -eq 0) 'Duplicate instance'
    $null = Wait-Button '收起'
    Save-TestImage 'overview'
    Invoke-Button '更多'
    $null = Wait-Button '全部 6'
    $null = Wait-Button '进行中 3'
    Save-TestImage 'more'
    Invoke-Button '未读 2'
    $null = Wait-Island { @(Get-IslandButtons).Count -eq 7 } 'unread filter'
    Invoke-Button '未读，修复登录超时'
    $null = Wait-Button '标为未读'
    Save-TestImage 'completed'
    Invoke-Button '返回'
    $null = Wait-Button '未读 1'
    Assert-Island (@(Get-IslandButtons).Count -eq 6) 'Filter was lost'
    Invoke-Button '进行中 3'
    Invoke-Button '进行中，优化搜索体验'
    $null = Wait-Island { @(Get-IslandButtons).Count -eq 2 } 'running detail'
    Save-TestImage 'running'

    $before = [DislandSmoke]::GetForegroundWindow()
    $end = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    @{type='event_msg'; payload=@{type='task_complete'; turn_id='turn-3'; completed_at=$end; duration_ms=141677}} |
        ConvertTo-Json -Compress | Add-Content -LiteralPath (Join-Path $logs 'rollout-demo-3.jsonl') -Encoding utf8
    $null = Wait-Button '标为已读'
    Assert-Island ($before -eq [DislandSmoke]::GetForegroundWindow()) 'Foreground changed on completion'
    Invoke-Button '标为已读'
    $null = Wait-Button '标为未读'
    Invoke-Button '标为未读'
    $null = Wait-Button '标为已读'
    Invoke-Button '收起'
    $null = Wait-Button '未读，优化搜索体验'
    Stop-TestIsland

    $app = Start-TestIsland
    $window = Wait-Island { Get-TestWindow } 'restart'
    $null = Wait-Button '未读，优化搜索体验'
    Invoke-Button '展开任务速览'
    $null = Wait-Button '收起'
    Invoke-Button '更多'
    $null = Wait-Button '已读，修复登录超时'
    $null = Wait-Button '未读 2'
    $null = Wait-Button '进行中 2'
    Stop-TestIsland
    Write-Output 'PASS: startup, focus, shape, singleton, views, filters, live transition, read marks, restart and exit'
} finally {
    Stop-TestIsland
    # Remove only the per-run child of this checkout's build directory.
    if (Test-Path -LiteralPath $run) {
        $resolved = (Resolve-Path -LiteralPath $run).Path
        if ([IO.Path]::GetDirectoryName($resolved) -eq $target -and
            [IO.Path]::GetFileName($resolved) -match '^test-[a-f0-9]{32}$') {
            for ($i=0; $i -lt 10; $i++) {
                try { Remove-Item -LiteralPath $resolved -Recurse -Force; break }
                catch { if ($i -eq 9) { throw }; Start-Sleep -Milliseconds 250 }
            }
        }
    }
}
