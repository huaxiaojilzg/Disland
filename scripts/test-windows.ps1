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
    [System.Runtime.InteropServices.StructLayout(LayoutKind.Sequential)]
    public struct Point { public int x, y; }
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint kind);
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr h, ref Point p);
    public static IntPtr ChildAt(IntPtr owner, int x, int y) {
        IntPtr h = WindowFromPoint(new Point{x=x,y=y});
        return GetAncestor(h,2) == owner ? h : IntPtr.Zero;
    }
    public static void Pointer(IntPtr h, int x, int y, int message, int button) {
        Point p = new Point{x=x,y=y};
        if (!ScreenToClient(h, ref p)) throw new Exception("Window no longer available");
        PostMessageW(h,message,(IntPtr)button,(IntPtr)((p.y<<16)|(p.x & 65535)));
    }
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
    $focused = $window -and [DislandSmoke]::GetForegroundWindow() -eq $window.Current.NativeWindowHandle
    $view = if ($window) {
        @(Get-IslandButtons | Where-Object { $_.Current.Name -in '展开任务速览','收起','在 Codex 打开','重试','标为未读','标为已读' } |
            ForEach-Object { $_.Current.Name }) -join ','
    }
    throw "Timeout waiting for $Message (window $size, focused=$focused, controls=$view)"
}

function New-TestSessions {
    New-Item -ItemType Directory -Path $logs, $dataDir | Out-Null
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    # Simulate upgrading from an older release. The obsolete palette must
    # not suppress the default cat or the completion greeting.
    @{theme='obsidian'; language='zh-CN'; baseline=$now-900000; marks=@{}} | ConvertTo-Json -Compress |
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

function Wait-Preview([string]$Expected = '') {
    Wait-Island {
        Get-IslandButtons | Where-Object {
            # The previous view's controls can disappear during a WebView repaint.
            $name = [string]$_.Current.Name
            $name.StartsWith('展开任务速览，') -and $name.Contains($Expected)
        } | Select-Object -First 1
    } "compact overview $Expected"
}

function Wait-Button([string]$Label) {
    if ($Label -eq '展开任务速览') { return Wait-Preview }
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
    if ($btn.TryGetCurrentPattern([Windows.Automation.ExpandCollapsePattern]::Pattern, [ref]$pattern)) {
        if ($pattern.Current.ExpandCollapseState -eq 'Collapsed') { $pattern.Expand() }
        else { $pattern.Collapse() }
    } elseif ($btn.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
        $pattern.Toggle()
    } else {
        $btn.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
}

# The HWND is a fixed transparent canvas. Use the grip itself as the anchor
# for hit tests and captures, including when the panel changes view.
function Get-TestGrip {
    $button = Get-IslandButtons | Where-Object {
        $_.Current.Name -like '拉动小猫*' -or $_.Current.Name -in 'Pull the cat to expand','Push the cat to collapse'
    } | Select-Object -First 1
    if (!$button) { throw 'Missing kitten' }
    $button.Current.BoundingRectangle
}

function Save-TestImage([string]$Name) {
    if (!$Capture) { return }
    Start-Sleep -Milliseconds 320
    $size = $window.Current.BoundingRectangle
    $grip = Get-TestGrip
    $scale = [DislandSmoke]::GetDpiForWindow($window.Current.NativeWindowHandle) / 96
    $left = [Math]::Max(0, [int][Math]::Floor($size.Right-$grip.Right-16*$scale))
    $height = [Math]::Min([int]$size.Height, [int][Math]::Ceiling($grip.Bottom-$size.Top))
    $bmp = [Drawing.Bitmap]::new([int]$size.Width, [int]$size.Height)
    $graphics = [Drawing.Graphics]::FromImage($bmp)
    try {
        # Print only this test window. The compositor may present the
        # transparent travel area as black in PrintWindow captures.
        $dc = $graphics.GetHdc()
        try { $ok = [DislandSmoke]::PrintWindow($window.Current.NativeWindowHandle, $dc, 2) }
        finally { $graphics.ReleaseHdc($dc) }
        Assert-Island $ok 'Failed to capture the test window'
        $rect = [Drawing.Rectangle]::new($left, 0, ($bmp.Width-2*$left), $height)
        $captureArea = $bmp.Clone($rect, $bmp.PixelFormat)
        try { $captureArea.Save((Join-Path $images "$Name.png"), [Drawing.Imaging.ImageFormat]::Png) }
        finally { $captureArea.Dispose() }
    } finally {
        $graphics.Dispose()
        $bmp.Dispose()
    }
}

function Test-Pull([int]$Distance, [bool]$Expanded, [string]$Image, [switch]$Rapid, [switch]$Immediate) {
    # Address only the test WebView. No cursor movements or global keystrokes.
    Write-Verbose "Pull $Distance logical pixels (rapid=$Rapid immediate=$Immediate)"
    $h = $window.Current.NativeWindowHandle
    $scale = [DislandSmoke]::GetDpiForWindow($h) / 96
    $size = $window.Current.BoundingRectangle
    $grip = Get-TestGrip
    $x = [int]($grip.X + $grip.Width / 2)
    $y = [int]($grip.Bottom-22*$scale)
    $child = [DislandSmoke]::ChildAt($h, $x, $y)
    Assert-Island ($child -ne [IntPtr]::Zero) 'Another window covers the test kitten'
    [DislandSmoke]::Pointer($child,$x,$y,0x200,0)
    [DislandSmoke]::Pointer($child,$x,$y,0x201,1)
    try {
        if ($Immediate) {
            [DislandSmoke]::Pointer($child,$x,($y+$Distance*$scale),0x200,1)
        } elseif ($Rapid) {
            # Cross the threshold in both directions, overshoot the surface,
            # then release at the requested distance. No per-move HWND resize.
            foreach ($offset in (@(5, 90, 7, 57, -12, 15, 65, 140, 14, 3, 42, -46) * 4)) {
                [DislandSmoke]::Pointer($child,$x,($y+$offset*$scale),0x200,1)
                [Threading.Thread]::Sleep(4)
                Assert-Island ($window.Current.BoundingRectangle -eq $size) 'Window moved during rapid pull'
            }
            $region = [DislandSmoke]::CreateRectRgn(0,0,0,0)
            try {
                Assert-Island ([DislandSmoke]::GetWindowRgn($h,$region) -gt 0) 'Missing drag region'
                Write-Verbose "Travel check at $($x-$size.X-14*$scale),$($y-$size.Y+72*$scale), grip $(Get-TestGrip), focused=$([DislandSmoke]::GetForegroundWindow() -eq $h)"
                Assert-Island ([DislandSmoke]::PtInRegion($region,($x-$size.X-14*$scale),($y-$size.Y+72*$scale))) 'Travel region clips kitten'
            } finally { [void][DislandSmoke]::DeleteObject($region) }
            [DislandSmoke]::Pointer($child,$x,($y+$Distance*$scale),0x200,1)
        } else {
            for ($step=1; $step -le 7; $step++) {
                Start-Sleep -Milliseconds 35
                [DislandSmoke]::Pointer($child,$x,($y+$Distance*$scale*$step/7),0x200,1)
            }
        }
        if ($Image) { Save-TestImage $Image }
    } finally {
        [DislandSmoke]::Pointer($child,$x,($y+$Distance*$scale),0x202,0)
    }
    Start-Sleep -Milliseconds 380
    $label = if ($Expanded) { '拉动小猫收起' } else { '拉动小猫展开' }
    Write-Verbose "After release $(Get-TestGrip), focused=$([DislandSmoke]::GetForegroundWindow() -eq $h)"
    $null = Wait-Button $label
    Assert-Island ($window.Current.BoundingRectangle -eq $size) 'Surface moved at release'
    $after = Get-TestGrip
    $width = if ($Expanded) { 762 } else { 648 }
    Assert-Island ([math]::Abs($after.Right+16*$scale-$size.X-($size.Width+$width*$scale)/2) -le 2) 'Grip moved off the panel'
}

function Get-OpenCount {
    @(Get-IslandButtons | Where-Object { $_.Current.Name -like '在 Codex 打开，*' }).Count
}

function Test-CompactWindow {
    $h = $window.Current.NativeWindowHandle
    $scale = [DislandSmoke]::GetDpiForWindow($h) / 96
    $size = $window.Current.BoundingRectangle
    $grip = Get-TestGrip
    $left = [int](($size.Width-648*$scale)/2)
    Assert-Island ([math]::Abs($size.Width-762*$scale) -le 1) 'Surface width'
    Assert-Island ([math]::Abs($grip.Top-$size.Top-44*$scale) -le 1) 'Compact height'
    Assert-Island ([math]::Abs($grip.Height-62*$scale) -le 1) 'Resting grip'
    $preview = (Wait-Preview).Current.BoundingRectangle
    Assert-Island ([math]::Abs($preview.Width - 648*$scale) -le 1) 'Only part of the strip expands'
    Assert-Island ([math]::Abs($preview.Height - 44*$scale) -le 1) 'Missing hit area above or below text'
    Assert-Island ((Get-OpenCount) -eq 0) 'Compact titles must not open a conversation'
    Assert-Island (!(Get-IslandButtons | Where-Object { $_.Current.Name -eq '更多' })) 'More belongs in the overview'
    $region = [DislandSmoke]::CreateRectRgn(0,0,0,0)
    try {
        Assert-Island ([DislandSmoke]::GetWindowRgn($h,$region) -gt 0) 'Missing input region'
        Assert-Island ([DislandSmoke]::PtInRegion($region,($left+1),1)) 'Top corner should meet screen'
        Assert-Island (![DislandSmoke]::PtInRegion($region,($left+1),43*$scale)) 'Bottom corner should pass through'
        Assert-Island (![DislandSmoke]::PtInRegion($region,1,20*$scale)) 'Previous panel intercepts clicks'
        Assert-Island (![DislandSmoke]::PtInRegion($region,($left+500*$scale),81*$scale)) 'Empty space intercepts clicks'
        Assert-Island ([DislandSmoke]::PtInRegion($region,($left+610*$scale),50*$scale)) 'Cord not interactive'
        Assert-Island ([DislandSmoke]::PtInRegion($region,($left+610*$scale),84*$scale)) 'Kitten not interactive'
        Assert-Island (![DislandSmoke]::PtInRegion($region,($left+610*$scale),128*$scale)) 'Travel space intercepts clicks after release'
        Assert-Island ([DislandSmoke]::PtInRegion($region,($left+100*$scale),20)) 'Interior misses input'
    } finally { [void][DislandSmoke]::DeleteObject($region) }
    Write-Output "Fixed surface $($size.Width) x $($size.Height) at $($size.X), $($size.Y), scale $scale"
}

$app = $null
try {
    New-TestSessions
    if ($Capture) { New-Item -ItemType Directory -Path $images -Force | Out-Null }
    $before = [DislandSmoke]::GetForegroundWindow()
    $app = Start-TestIsland
    $window = Wait-Island { Get-TestWindow } 'startup'
    $null = Wait-Preview '未读，修复登录超时。进行中，优化搜索体验。进行中，补齐单元测试'
    Assert-Island ($before -eq [DislandSmoke]::GetForegroundWindow()) 'Foreground changed at startup'
    Test-CompactWindow
    Save-TestImage 'compact'
    Invoke-Button '展开任务速览'
    $null = Wait-Button '在 Codex 打开，未读，修复登录超时'
    $null = Wait-Button '更多'
    Assert-Island ((Get-OpenCount) -eq 3) 'Wrong overview shortlist'
    Invoke-Button '通知中心'
    Invoke-Button '设置通知'
    # Only change a local preference. Never prompt for or read real notifications.
    Invoke-Button '6 秒'
    $null = Wait-Island {
        $options = (Get-Content -LiteralPath $state -Raw | ConvertFrom-Json).notifications
        $options.seconds -eq 6 -and !$options.enabled -and !$options.preview
    } 'notification preference, disabled and private'
    Save-TestImage 'notification-settings'
    Invoke-Button '返回'
    $null = Wait-Button '设置通知'
    Invoke-Button '返回'
    $null = Wait-Button '更多'
    Invoke-Button '灵动岛设置'
    $null = Wait-Button '返回'
    Save-TestImage 'settings'
    Invoke-Button '通知设置'
    $null = Wait-Button '6 秒'
    Invoke-Button '返回'
    Invoke-Button '系统状态'
    # This only enables read-only sensors for the isolated child. No volume
    # changes, recording, notification consent or device operations.
    Invoke-Button '全部开启'
    $null = Wait-Island {
        $options = (Get-Content -LiteralPath $state -Raw | ConvertFrom-Json).system
        $options.volume -and $options.microphone -and $options.usb -and $options.network
    } 'system preference persistence'
    Invoke-Button '全部关闭'
    $null = Wait-Island {
        $options = Get-Content -LiteralPath $state -Raw | ConvertFrom-Json
        $options.system.followQuiet -and !$options.system.volume -and !$options.system.usb -and
            !$options.system.network -and !$options.system.bluetooth -and !$options.notifications.enabled
    } 'release system subscriptions'
    $null = Wait-Button '全部开启'
    Save-TestImage 'system-settings'
    Invoke-Button '返回'
    $null = Wait-Button '系统状态'
    Invoke-Button '返回'
    $null = Wait-Button '更多'
    Invoke-Button '收起'
    $null = Wait-Preview
    Start-Sleep -Milliseconds 200
    # PostMessage does not perform the foreground activation of a real press.
    # Focus only the isolated test grip, after asserting passive startup.
    (Wait-Button '拉动小猫展开').SetFocus()
    Start-Sleep -Milliseconds 200
    Test-Pull 14 $false ''
    Test-Pull 46 $true 'pull'
    Test-Pull -42 $false ''
    Test-Pull 12 $false '' -Rapid
    Test-Pull 75 $true '' -Rapid
    Test-Pull -42 $false '' -Rapid
    Test-Pull 99 $true '' -Immediate
    Test-Pull -79 $false '' -Immediate
    Test-CompactWindow
    Invoke-Button '拉动小猫展开'
    $null = Wait-Button '收起'
    Invoke-Button '拉动小猫收起'
    $null = Wait-Button '展开任务速览'

    $duplicate = Start-TestIsland
    Assert-Island ($duplicate.WaitForExit(5000) -and $duplicate.ExitCode -eq 0) 'Duplicate instance'
    $null = Wait-Button '收起'
    Save-TestImage 'overview'
    Invoke-Button '更多'
    $null = Wait-Button '全部 6'
    $null = Wait-Button '进行中 3'
    Save-TestImage 'more'
    Invoke-Button '未读 2'
    $null = Wait-Island { (Get-OpenCount) -eq 2 } 'unread filter'
    Invoke-Button '灵动岛设置'
    Invoke-Button 'English'
    $null = Wait-Button 'Back'
    $null = Wait-Button 'System'
    Save-TestImage 'settings-en'
    Invoke-Button 'Back'
    $null = Wait-Button 'Unread 2'
    $null = Wait-Button 'View details, Unread, 修复登录超时'
    $open = @(Get-IslandButtons | Where-Object { $_.Current.Name -like 'Open in Codex, *' })
    Assert-Island ($open.Count -eq 2) 'Changing language cleared the filter'
    Assert-Island ($window.Current.Name -eq 'Disland · Codex tasks') 'Window title did not change'
    Stop-TestIsland
    $app = Start-TestIsland
    $window = Wait-Island { Get-TestWindow } 'restart in English'
    $null = Wait-Island {
        Get-IslandButtons | Where-Object { $_.Current.Name -like 'Expand task overview, Unread, 修复登录超时.*' }
    } 'English preview with original session names'
    Invoke-Button 'Pull the cat to expand'
    $null = Wait-Button 'Open in Codex, Running, 优化搜索体验'
    Invoke-Button 'Island settings'
    Invoke-Button '简体中文'
    $null = Wait-Button '跟随系统'
    Invoke-Button '返回'
    Invoke-Button '更多'
    Invoke-Button '未读 2'
    Invoke-Button '查看详情，未读，修复登录超时'
    $null = Wait-Button '标为未读'
    Save-TestImage 'completed'
    Invoke-Button '返回'
    $null = Wait-Button '未读 1'
    Assert-Island ((Get-OpenCount) -eq 1) 'Filter was lost'
    Invoke-Button '进行中 3'
    Invoke-Button '查看详情，进行中，优化搜索体验'
    $null = Wait-Button '在 Codex 打开'
    Save-TestImage 'running'

    $before = [DislandSmoke]::GetForegroundWindow()
    $end = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    @{type='event_msg'; payload=@{type='task_complete'; turn_id='turn-3'; completed_at=$end; duration_ms=141677}} |
        ConvertTo-Json -Compress | Add-Content -LiteralPath (Join-Path $logs 'rollout-demo-3.jsonl') -Encoding utf8
    # Exercise the resume notification path while a running detail is open.
    # The next turn and greeting below still depend on ordinary polling.
    [void][DislandSmoke]::PostMessageW($window.Current.NativeWindowHandle, 0x0218, 0x12, 0)
    $null = Wait-Button '标为已读'
    Assert-Island ($before -eq [DislandSmoke]::GetForegroundWindow()) 'Foreground changed on completion'
    Invoke-Button '查看结果并标为已读'
    $null = Wait-Button '标为未读'
    Invoke-Button '标为未读'
    $null = Wait-Button '标为已读'
    Invoke-Button '收起'
    $null = Wait-Preview '未读，优化搜索体验'
    Stop-TestIsland

    $app = Start-TestIsland
    $window = Wait-Island { Get-TestWindow } 'restart'
    $null = Wait-Preview '未读，优化搜索体验'
    Invoke-Button '展开任务速览'
    $null = Wait-Button '收起'
    Invoke-Button '更多'
    $null = Wait-Button '在 Codex 打开，已读，修复登录超时'
    $null = Wait-Button '未读 2'
    $null = Wait-Button '进行中 2'
    Invoke-Button '查看详情，未读，优化搜索体验'
    $null = Wait-Button '标为已读'
    Save-TestImage 'kept'
    Invoke-Button '收起'
    $null = Wait-Button '展开任务速览'

    # Reproduce the old bug: an earlier unread result used to hide a new turn.
    $log = Join-Path $logs 'rollout-demo-3.jsonl'
    $again = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    @{type='event_msg'; payload=@{type='task_started'; turn_id='again'; started_at=$again}} |
        ConvertTo-Json -Compress | Add-Content -LiteralPath $log -Encoding utf8
    $summary = (Wait-Preview '进行中，优化搜索体验').Current.Name
    Assert-Island (!$summary.Contains('未读，优化搜索体验')) 'Stale unread replaced new running turn'
    Save-TestImage 'resumed'
    $before = [DislandSmoke]::GetForegroundWindow()
    $finished = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    @{type='event_msg'; payload=@{type='task_complete'; turn_id='again'; completed_at=$finished}} |
        ConvertTo-Json -Compress | Add-Content -LiteralPath $log -Encoding utf8
    $null = Wait-Preview '未读，优化搜索体验'
    $compactBottom = $window.Current.BoundingRectangle.Top + 106*[DislandSmoke]::GetDpiForWindow($window.Current.NativeWindowHandle)/96
    $null = Wait-Island { (Get-TestGrip).Bottom -gt $compactBottom + 10 } 'greeting'
    Start-Sleep -Milliseconds 380
    Save-TestImage 'greeting'
    $null = Wait-Island { [math]::Abs((Get-TestGrip).Bottom - $compactBottom) -le 1 } 'greeting end'
    Assert-Island ($before -eq [DislandSmoke]::GetForegroundWindow()) 'Greeting stole focus'

    # Demo IDs are intentionally not UUIDs. A click reads this result but
    # must never dispatch a real link. Its earlier manual reminder survives.
    Invoke-Button '展开任务速览'
    Invoke-Button '在 Codex 打开，未读，优化搜索体验'
    $null = Wait-Button '重试打开'
    $null = Wait-Button '标为未读'
    Save-TestImage 'link-problem'
    Invoke-Button '收起'
    Invoke-Button '展开任务速览'
    Invoke-Button '更多'
    $null = Wait-Button '在 Codex 打开，已读，优化搜索体验'
    $null = Wait-Button '未读 2'
    Invoke-Button '查看详情，未读，历史轮次，优化搜索体验'
    $null = Wait-Button '标为已读'
    Invoke-Button '标为已读'
    $null = Wait-Button '未读 1'
    $null = Wait-Button '全部 6'
    Stop-TestIsland
    Write-Output 'PASS: shape, pull and tap, focus, singleton, languages, alert settings, filters, resume, greeting, automatic/manual read, invalid link, restart and exit'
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
