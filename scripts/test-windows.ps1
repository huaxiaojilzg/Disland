#Requires -Version 7.4
<#
Run on an interactive Windows desktop with a primary work area of at least
800 x 540 logical pixels. Only synthetic sessions are passed to the child.
The separate -ScreenshotFlow switch reads the visible desktop. Use it only
on a dedicated, sanitized test desktop. It never saves or copies the image.
#>
param(
    [string]$Executable = (Join-Path $PSScriptRoot '..\target\release\disland.exe'),
    [switch]$Capture,
    [switch]$PostClicks,
    [switch]$ProductOnly,
    [switch]$LiveSignals,
    [switch]$ScreenshotFlow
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
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr h);
    [StructLayout(LayoutKind.Sequential)]
    private struct Rect { public int left, top, right, bottom; }
    [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr h, out Rect r);
    public static bool HasSize(IntPtr h, int w, int height) {
        return GetWindowRect(h, out Rect r) && r.right-r.left==w && r.bottom-r.top==height;
    }
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h,int id);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int id);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent,IntPtr after,string cls,string title);
    public static IntPtr Owned(int pid, IntPtr parent, string cls, string title) {
        IntPtr h = IntPtr.Zero;
        while ((h=FindWindowExW(parent,h,cls,title))!=IntPtr.Zero) {
            int id;
            if(GetWindowThreadProcessId(h,out id)==0 || id!=pid || !IsWindowVisible(h)) continue;
            if(title=="Disland · 截图编辑") {
                Point p = new Point{x=0,y=0};
                if(!ScreenToClient(h,ref p) || p.x!=0 || p.y!=0) continue;
            }
            return h;
        }
        return IntPtr.Zero;
    }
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
    if ($window -and $Capture) {
        try { Save-TestImage 'timeout' } catch { Write-Verbose 'Test window not ready for capture' }
    }
    $size = if ($window) { $window.Current.BoundingRectangle.Size }
    $focused = $window -and [DislandSmoke]::GetForegroundWindow() -eq $window.Current.NativeWindowHandle
    $view = if ($window) {
        @(Get-IslandButtons | Where-Object { $_.Current.Name -in '展开任务速览','收起','在 Codex 打开','重试','标为未读','标为已读','Pull the cat to expand','Collapse','Back','临时查看标题','立即隐藏','显示标题','诊断','仅显示数量','灵动岛设置' } |
            ForEach-Object { $_.Current.Name }) -join ','
    }
    throw "Timeout waiting for $Message (window $size, focused=$focused, controls=$view)"
}

function Read-TestProfile {
    # Do not block an atomic rename when polling an in-flight preference save.
    $stream = [IO.File]::Open($state, [IO.FileMode]::Open, [IO.FileAccess]::Read,
        [IO.FileShare]::ReadWrite -bor [IO.FileShare]::Delete)
    try {
        $reader = [IO.StreamReader]::new($stream)
        try { $reader.ReadToEnd() | ConvertFrom-Json }
        finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}

function New-TestSessions {
    New-Item -ItemType Directory -Path $logs, $dataDir | Out-Null
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    # Simulate upgrading from an older release. The obsolete palette must
    # not suppress the default cat or the completion greeting.
    @{theme='obsidian'; show_titles=$true; language='zh-CN'; baseline=$now-900000; marks=@{};
      system=@{volume=$false; microphone=$false; followQuiet=$true}} | ConvertTo-Json -Compress |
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
    $switches = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::CheckBox)
    $both = [Windows.Automation.OrCondition]::new($buttons,$switches)
    $window.FindAll([Windows.Automation.TreeScope]::Descendants, $both)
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
    if ($PostClicks) {
        # An isolated Win32 desktop has no foreground window. Route a click
        # only to this WebView, at the exact UIA button position.
        $rect = $btn.Current.BoundingRectangle
        $x = [int]($rect.X + $rect.Width/2)
        $y = [int]($rect.Y + $rect.Height/2)
        if ($Label -like '拉动小猫*' -or $Label -in 'Pull the cat to expand','Push the cat to collapse') {
            $y = [int]($rect.Bottom - 22*[DislandSmoke]::GetDpiForWindow($window.Current.NativeWindowHandle)/96)
        }
        $child = [DislandSmoke]::ChildAt($window.Current.NativeWindowHandle, $x, $y)
        Assert-Island ($child -ne [IntPtr]::Zero) "Button not on test surface ($Label)"
        [DislandSmoke]::Pointer($child,$x,$y,0x200,0)
        [DislandSmoke]::Pointer($child,$x,$y,0x201,1)
        [DislandSmoke]::Pointer($child,$x,$y,0x202,0)
        return
    }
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

function Wait-CaptureControl([string]$Title,[string]$Class='Disland.Capture',[IntPtr]$Parent=0) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $h = [DislandSmoke]::Owned($app.Id,$Parent,$Class,$Title)
        if ($h -ne 0) { Write-Verbose "Found control $Title"; return $h }
        if ($app.HasExited) { throw "Test process exited during $Title" }
        Start-Sleep -Milliseconds 10
    } while ($watch.Elapsed.TotalSeconds -lt 10)
    throw "Missing native capture control $Title. Check the interactive desktop and capture permissions."
}

function Test-ScreenshotFlow {
    New-TestSessions
    $app = Start-TestIsland
    try {
        $window = Wait-Island { Get-TestWindow } 'capture test'
        $null = Wait-Preview
        $main = $window.Current.NativeWindowHandle
        Invoke-Button '展开任务速览'
        Invoke-Button '截图'
        $overlay = Wait-CaptureControl 'Disland · 截图编辑'
        Assert-Island (![DislandSmoke]::IsWindowVisible($main)) 'Island was not hidden'
        [DislandSmoke]::Pointer($overlay,160,170,0x201,1)
        [DislandSmoke]::Pointer($overlay,650,470,0x200,1)
        [DislandSmoke]::Pointer($overlay,650,470,0x202,0)
        $bar = Wait-CaptureControl '截图工具栏'
        $rectangle = Wait-CaptureControl '矩形' 'Button' $bar
        $save = Wait-CaptureControl '保存' 'Button' $bar
        $undo = Wait-CaptureControl '撤销' 'Button' $bar
        $pin = Wait-CaptureControl '固定' 'Button' $bar
        [void][DislandSmoke]::PostMessageW($rectangle,0xF5,0,0)
        Start-Sleep -Milliseconds 35
        [DislandSmoke]::Pointer($overlay,185,195,0x201,1)
        [DislandSmoke]::Pointer($overlay,420,390,0x200,1)
        [DislandSmoke]::Pointer($overlay,420,390,0x202,0)
        $timer = [Diagnostics.Stopwatch]::StartNew()
        while (![DislandSmoke]::IsWindowEnabled($undo) -and $timer.Elapsed.TotalSeconds -lt 3) {
            Start-Sleep -Milliseconds 5
        }
        Assert-Island ([DislandSmoke]::IsWindowEnabled($undo)) 'Rectangle not committed before saving'
        # Enlarge the crop directly in the rectangle tool. A cancelled save
        # must preserve the new dimensions as well as the first annotation.
        [DislandSmoke]::Pointer($overlay,653,473,0x201,1)
        [DislandSmoke]::Pointer($overlay,723,508,0x200,1)
        [DislandSmoke]::Pointer($overlay,723,508,0x202,0)
        $redo = Wait-CaptureControl '重做' 'Button' $bar
        [void][DislandSmoke]::PostMessageW($undo,0xF5,0,0)
        $null = Wait-Island { [DislandSmoke]::IsWindowEnabled($redo) } 'resize undo'
        Assert-Island ([DislandSmoke]::IsWindowEnabled($undo)) 'Resize undo also removed the annotation'
        [void][DislandSmoke]::PostMessageW($redo,0xF5,0,0)
        $null = Wait-Island { ![DislandSmoke]::IsWindowEnabled($redo) } 'resize redo'
        [void][DislandSmoke]::PostMessageW($save,0xF5,0,0)
        $picker = Wait-CaptureControl '另存为 PNG' '#32770'
        # Exercise a modal interval longer than the normal blur grace period.
        Start-Sleep -Milliseconds 300
        [void][DislandSmoke]::PostMessageW($picker,0x10,0,0)
        $timer.Restart()
        while ([DislandSmoke]::IsWindow($picker) -and $timer.Elapsed.TotalSeconds -lt 10) {
            Start-Sleep -Milliseconds 10
        }
        Assert-Island (![DislandSmoke]::IsWindow($picker)) 'Save dialog did not close'
        Assert-Island ([DislandSmoke]::IsWindowVisible($overlay)) 'Save cancellation closed the editor'
        Assert-Island ([DislandSmoke]::IsWindowEnabled($undo)) 'Save cancellation lost the annotation'
        [void][DislandSmoke]::PostMessageW($pin,0xF5,0,0)
        $dialog = Wait-CaptureControl 'Disland' '#32770'
        $yes = [DislandSmoke]::GetDlgItem($dialog,6)
        Assert-Island ($yes -ne 0) 'First pin confirmation missing'
        [void][DislandSmoke]::PostMessageW($yes,0xF5,0,0)
        $pinned = Wait-CaptureControl 'Disland · #1'
        $null = Wait-Island { [DislandSmoke]::IsWindowVisible($main) } 'island restoration'
        Assert-Island ([DislandSmoke]::HasSize($pinned,560,335)) 'Pin did not use the resized 560 x 335 crop'
        Assert-Island (![DislandSmoke]::IsWindow($overlay)) 'Overlay still present'
        [void][DislandSmoke]::PostMessageW($pinned,0x10,0,0)
        $null = Wait-Island { ![DislandSmoke]::IsWindow($pinned) } 'pin closure'
        $null = Wait-Preview
        Write-Output 'PASS: overview, hidden island, capture, region, rectangle, resize, undo/redo, save cancellation, pin confirmation, 560 x 335 pin and independent close'
    } catch {
        # Cleanup can also fail if a modal dialog is still open.
        Write-Warning "Screenshot flow failed at line $($_.InvocationInfo.ScriptLineNumber): $($_.Exception.Message)"
        throw
    } finally {
        if (!$app.HasExited) {
            $picker = [DislandSmoke]::Owned($app.Id,0,'#32770','另存为 PNG')
            if ($picker -ne 0) { [void][DislandSmoke]::PostMessageW($picker,0x10,0,0) }
            $dialog = [DislandSmoke]::Owned($app.Id,0,'#32770','Disland')
            if ($dialog -ne 0) { [void][DislandSmoke]::PostMessageW($dialog,0x10,0,0) }
        }
        Stop-TestIsland
    }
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

function Test-TrayPrivacy {
    # Drive only this test process's popup via the tray callback. Avoid
    # SendKeys, mouse movement and dependence on Explorer's tray layout.
    $targetHwnd = $window.Current.NativeWindowHandle
    $menuFilter = [Windows.Automation.AndCondition]::new(
        [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ProcessIdProperty,$app.Id),
        [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,'#32768'))
    [void][DislandSmoke]::PostMessageW($targetHwnd,0x8002,1,0x205)
    try {
        $popup = Wait-Island {
            [Windows.Automation.AutomationElement]::RootElement.FindFirst(
                [Windows.Automation.TreeScope]::Children,$menuFilter)
        } 'test tray menu'
        $items = $popup.FindAll([Windows.Automation.TreeScope]::Children,[Windows.Automation.Condition]::TrueCondition)
        Assert-Island ($items[1].Current.Name -eq '立即隐藏任务标题') 'Tray privacy command missing'
        foreach ($vk in 0x28,0x28,0x0D) {
            [void][DislandSmoke]::PostMessageW($targetHwnd,0x100,$vk,1)
            Start-Sleep -Milliseconds 120
        }
    } finally {
        [void][DislandSmoke]::PostMessageW($targetHwnd,0x1F,0,0)
    }
    $private = Wait-Preview '未读 1'
    Assert-Island (!$private.Current.Name.Contains('优化搜索体验')) 'Tray command left a title visible'
    Save-TestImage 'tray-hide'
    Invoke-Button '展开任务速览'
    Invoke-Button '查看未读任务，1 项'
    $unread = Wait-Island {
        Get-IslandButtons | Where-Object { $_.Current.Name -match '^查看详情，未读，已完成，任务 \d+$' }
    } 'anonymous unread task'
    $label = $unread.Current.Name
    $number = ($label -split '，')[-1]
    Invoke-Button $label
    $null = Wait-Button '标为未读'
    $null = Wait-Island { Get-IslandText ('^' + [regex]::Escape($number) + '$') } 'same anonymous detail after read'
    Save-TestImage 'anonymous-read'
    Invoke-Button '返回'
    $null = Wait-Button '未读 0'
    Invoke-Button '全部 6'
    $null = Wait-Button "查看详情，已读，已完成，$number"
}

function Test-StartupMessage([string]$Folder,[string]$Reason) {
    $childEnv = @{ CODEX_HOME=(Join-Path $run 'never-read'); DISLAND_DATA_DIR=$Folder }
    $app = Start-TestIsland
    $dialog = $null
    try {
        $pidFilter = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::ProcessIdProperty,$app.Id)
        $classFilter = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::ClassNameProperty,'#32770')
        $dialog = Wait-Island {
            [Windows.Automation.AutomationElement]::RootElement.FindFirst(
                [Windows.Automation.TreeScope]::Children,
                [Windows.Automation.AndCondition]::new($pidFilter,$classFilter))
        } 'native startup error'
        $labels = $dialog.FindAll([Windows.Automation.TreeScope]::Descendants,
            [Windows.Automation.Condition]::TrueCondition) | ForEach-Object { $_.Current.Name }
        $message = $labels -join ' '
        Assert-Island ($message -match $Reason -and !$message.Contains($run)) 'Unhelpful native message or leaked path'
    } finally {
        if ($dialog) {
            [void][DislandSmoke]::PostMessageW($dialog.Current.NativeWindowHandle,0x10,0,0)
        }
        if (!$app.WaitForExit(3000)) { $app.Kill(); throw 'Test dialog failed to close' }
    }
    Assert-Island ($app.ExitCode -eq 1) 'Expected a startup failure'
}

function Set-TestLanguage {
    # New and damaged profiles initially follow the Windows UI language.
    # Use the visible switch so English Windows can run the same fixtures.
    $strip = Wait-Island {
        Get-IslandButtons | Where-Object { $_.Current.Name -match '^(展开任务速览，|Expand task overview, )' } |
            Select-Object -First 1
    } 'first preview in system language'
    if ($strip.Current.Name -like 'Expand task overview,*') {
        Invoke-Button 'Pull the cat to expand'
        Invoke-Button 'Island settings'
        Invoke-Button '简体中文'
        Invoke-Button '收起'
    }
}

function Test-ProductFlows {
    # A separate first-run profile, starting offline and with no state file.
    $homeDir = Join-Path $run 'first-codex'
    $dataDir = Join-Path $run 'first-local'
    $childEnv = @{ CODEX_HOME=$homeDir; DISLAND_DATA_DIR=$dataDir }
    $sessions = Join-Path $homeDir 'sessions'
    $state = Join-Path $dataDir 'state.json'
    $sample = '隐私验收样例'
    $app = $null
    $window = $null
    try {
        $app = Start-TestIsland
        $window = Wait-Island { Get-TestWindow } 'first launch'
        Set-TestLanguage
        $null = Wait-Preview '暂时无法同步 Codex 任务'
        Invoke-Button '展开任务速览'
        $null = Wait-Button '仅显示数量'
        Save-TestImage 'privacy-intro'
        $initial = if (Test-Path -LiteralPath $state) { [IO.File]::ReadAllText($state) }
        Invoke-Button '体验示例'
        Invoke-Button '模拟完成'
        $null = Wait-Button '查看示例结果'
        Save-TestImage 'sample'
        Invoke-Button '查看示例结果'
        $null = Wait-Island { Get-IslandText '周报已整理完成' } 'sample detail'
        Invoke-Button '返回'
        Invoke-Button '退出示例'
        Invoke-Button '诊断'
        Invoke-Button '体验示例'
        Invoke-Button '退出示例'
        $null = Wait-Button '预览诊断摘要'
        Invoke-Button '返回'
        Invoke-Button '体验示例'
        New-Item -ItemType Directory -Path $sessions | Out-Null
        Start-Sleep -Milliseconds 2300
        $afterDemo = if (Test-Path -LiteralPath $state) { [IO.File]::ReadAllText($state) }
        Assert-Island ($afterDemo -ceq $initial -and (!$afterDemo -or $null -eq ($afterDemo | ConvertFrom-Json).baseline)) 'Demo created a reading baseline'
        $at = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        $key = 'private-demo'
        $log = Join-Path $sessions 'rollout-private.jsonl'
        @{id=$key;thread_name=$sample} | ConvertTo-Json -Compress |
            Set-Content -LiteralPath (Join-Path $homeDir 'session_index.jsonl') -Encoding utf8
        @(
            @{type='session_meta';payload=@{id=$key;source='vscode'}}
            @{type='event_msg';payload=@{type='task_started';turn_id='a';started_at=$at}}
        ) | ForEach-Object { ConvertTo-Json $_ -Compress } | Set-Content -LiteralPath $log -Encoding utf8
        Invoke-Button '仅显示数量'
        $null = Wait-Button '临时查看标题'
        Assert-Island (!(Get-IslandButtons | Where-Object { ([string]$_.Current.Name).Contains($sample) })) 'First-run name leak'
        Invoke-Button '临时查看标题'
        $null = Wait-Button "在 Codex 打开，进行中，$sample"
        Invoke-Button '更多'
        $null = Wait-Button '全部 1'
        Assert-Island (!(Get-IslandButtons | Where-Object { ([string]$_.Current.Name).Contains($sample) })) 'Reveal survived navigation'
        Save-TestImage 'private-list'
        Invoke-Button '收起'
        $private = Wait-Preview '进行中 1'
        Assert-Island (!$private.Current.Name.Contains($sample)) 'Title in private preview'
        Stop-TestIsland
        $app = Start-TestIsland
        $window = Wait-Island { Get-TestWindow } 'private restart'
        $private = Wait-Preview '进行中 1'
        Assert-Island (!$private.Current.Name.Contains($sample)) 'Title visible after restart'
        Invoke-Button '展开任务速览'
        Invoke-Button '灵动岛设置'
        Invoke-Button '显示任务标题'
        Invoke-Button '返回'
        $null = Wait-Button "查看详情，进行中，$sample"
        @{type='event_msg';payload=@{type='task_complete';turn_id='a';completed_at=$at+1;status='future_state'}} |
            ConvertTo-Json -Compress | Add-Content -LiteralPath $log -Encoding utf8
        Invoke-Button "查看详情，待确认，$sample"
        $null = Wait-Button '从速览暂时隐藏'
        Save-TestImage 'pending'
        Invoke-Button '从速览暂时隐藏'
        $null = Wait-Button '恢复速览'
        Invoke-Button '返回'
        Invoke-Button '查看已隐藏任务'
        Invoke-Button "查看详情，待确认 · 已隐藏，$sample"
        Invoke-Button '恢复速览'
        $null = Wait-Button '从速览暂时隐藏'
        Invoke-Button '返回'
        Invoke-Button '返回'
        Invoke-Button "查看详情，待确认，$sample"
        @{type='event_msg';payload=@{type='task_failed';turn_id='a';completed_at=$at+2}} |
            ConvertTo-Json -Compress | Add-Content -LiteralPath $log -Encoding utf8
        $null = Wait-Button '标为已读'
        Invoke-Button '返回'
        $null = Wait-Button "在 Codex 打开，未读，失败，$sample"
        Save-TestImage 'failure'
        Invoke-Button '1 项失败'
        $null = Wait-Button '未读 1'
        Invoke-Button "查看详情，未读，失败，$sample"
        $null = Wait-Button '标为未读'
        Invoke-Button '返回'
        Invoke-Button '全部 1'
        $null = Wait-Button "查看详情，已读，失败，$sample"
        Stop-TestIsland
        $backups = Join-Path $dataDir 'backups'
        New-Item -ItemType Directory -Path $backups | Out-Null
        Copy-Item -LiteralPath $state -Destination (Join-Path $backups 'state-1.json')
        $damaged = '{"private-token":"private-thread"'
        [IO.File]::WriteAllText($state,$damaged)
        $childEnv.CODEX_HOME = Join-Path $run 'unavailable'
        $app = Start-TestIsland
        $window = Wait-Island { Get-TestWindow } 'damaged restart'
        Set-TestLanguage
        $null = Wait-Preview '暂时无法同步 Codex 任务 · 本地状态未保存'
        Invoke-Button '展开任务速览'
        Invoke-Button '诊断'
        $null = Wait-Button '预览诊断摘要'
        Save-TestImage 'diagnostics'
        Invoke-Button '预览诊断摘要'
        $null = Wait-Button '复制摘要'
        $edit = [Windows.Automation.PropertyCondition]::new(
            [Windows.Automation.AutomationElement]::NameProperty, '脱敏诊断摘要')
        $box = Wait-Island { $window.FindFirst([Windows.Automation.TreeScope]::Descendants,$edit) } 'summary preview'
        $value = $box.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).Current.Value
        Assert-Island ($value.Contains('本地配置 格式异常') -and $value -notmatch 'private|[\\/:]|隐私验收样例') 'Unredacted or incomplete preview'
        Save-TestImage 'preview'
        Invoke-Button '取消'
        Invoke-Button '备份并重置'
        Invoke-Button '取消'
        Assert-Island ([IO.File]::ReadAllText($state) -eq $damaged) 'Cancel rewrote configuration'
        Invoke-Button '备份并重置'
        Invoke-Button '确认重置'
        $copy = Join-Path $backups 'state-2.json'
        # Wait for the visible receipt before reading the profile. A PowerShell
        # reader can deny delete sharing while Rust atomically replaces it.
        $null = Wait-Island { Get-IslandText '^已重置' } 'reset receipt'
        Assert-Island ((Test-Path -LiteralPath $copy) -and [IO.File]::ReadAllText($state) -ne $damaged) 'Backup and reset did not finish'
        Assert-Island ([IO.File]::ReadAllText($copy) -eq $damaged) 'Original was not preserved exactly'
        Invoke-Button '还原备份'
        Invoke-Button '确认还原'
        $null = Wait-Island { Get-IslandText '^已还原最近可用的备份' } 'restore receipt'
        Assert-Island ((Get-Content -LiteralPath $state -Raw | ConvertFrom-Json).marks.'private-demo/a' -eq $true) 'Missing read marker after restore'
        Stop-TestIsland
        Assert-Island ((Get-Content -LiteralPath $state -Raw | ConvertFrom-Json).show_titles -eq $false) 'Restore exposed titles'
        Write-Output 'PASS: first launch, sample isolation, privacy, pending, failure, read state, diagnostics, cancellation, backup and recovery'
    } finally {
        Stop-TestIsland
    }
}

function Invoke-TestToast([string]$SenderId, [string]$Action) {
    # Windows PowerShell provides the WinRT projections. Never request access,
    # read the notification history or remove anything outside our own tag.
    powershell.exe -NoProfile -NonInteractive -Command {
        param($senderId, $action)
        $ErrorActionPreference = 'Stop'
        $manager = [Windows.UI.Notifications.ToastNotificationManager,Windows.UI.Notifications,ContentType=WindowsRuntime]
        if ($action -eq 'remove') {
            $manager::History.Remove('probe','Disland',$senderId)
            return
        }
        $xml = [Windows.Data.Xml.Dom.XmlDocument,Windows.Data.Xml.Dom.XmlDocument,ContentType=WindowsRuntime]::new()
        $xml.LoadXml('<toast><visual><binding template="ToastGeneric"><text>Disland test</text><text>Local notification check</text></binding></visual><audio silent="true"/></toast>')
        $toast = [Windows.UI.Notifications.ToastNotification,Windows.UI.Notifications,ContentType=WindowsRuntime]::new($xml)
        $toast.Tag = 'probe'
        $toast.Group = 'Disland'
        $toast.SuppressPopup = $true
        $toast.ExpirationTime = [DateTimeOffset]::Now.AddMinutes(2)
        $notifier = $manager::CreateToastNotifier($senderId)
        # Setting may be absent until the sender has published its first toast.
        if ($null -ne $notifier.Setting -and $notifier.Setting -ne 'Enabled') {
            throw "Windows test notification setting: $($notifier.Setting)"
        }
        $notifier.Show($toast)
    } -Args $SenderId,$Action
    if ($LASTEXITCODE -ne 0) { throw "Windows test toast failed ($Action)" }
}

function Get-IslandText([string]$Pattern) {
    $filter = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Text)
    $window.FindAll([Windows.Automation.TreeScope]::Descendants, $filter) |
        Where-Object { $_.Current.Name -match $Pattern } | Select-Object -First 1
}

function Test-LiveSignals {
    # Separate opt-in run. Even if other notifications arrive, this profile
    # accepts only our temporary sender and never enables text previews.
    New-TestSessions
    $id = 'Disland.Test.' + [guid]::NewGuid().ToString('N')
    $hash = [Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($id))
    $profileData = Get-Content -LiteralPath $state -Raw | ConvertFrom-Json -AsHashtable
    $profileData.notifications = @{enabled=$true; preview=$false; whitelist=$true; allowed=@([Convert]::ToHexString($hash).ToLowerInvariant())}
    $profileData | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $state -Encoding utf8
    $script:app = Start-TestIsland
    $script:window = Wait-Island { Get-TestWindow } 'test window'
    Invoke-Button '展开任务速览'
    Invoke-Button '灵动岛设置'
    Invoke-Button '系统状态'
    Invoke-Button '全部开启'
    $null = Wait-Button '全部关闭'
    # WebView exposes switch descriptions in the document text range.
    $doc = $window.FindFirst([Windows.Automation.TreeScope]::Descendants,[Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Document))
    $pattern = $doc.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern)
    $readings = Wait-Island {
        $lines = $pattern.DocumentRange.GetText(600) -split '\r?\n'
        if ($lines -contains '全部关闭' -and $lines -notcontains '正在读取状态' -and $lines -contains 'USB 设备提醒') {
            $lines
        }
    } 'system status'
    foreach ($label in '输出音量提醒','麦克风静音提醒','电源连接提醒','低电量提醒','网络连接提醒','蓝牙音频提醒','USB 设备提醒') {
        $i = [array]::IndexOf($readings,$label)
        Assert-Island ($i -ge 0 -and $readings[$i+1].StartsWith('当前')) "Missing $label reading"
        Write-Output "$label available=$($readings[$i+1] -ne '当前不可用')"
    }
    Save-TestImage 'live-system'
    Invoke-Button '全部关闭'
    $null = Wait-Button '全部开启'
    Invoke-Button '返回'
    Invoke-Button '返回'
    Invoke-Button '通知中心'
    $mode = Wait-Island { Get-IslandText '^(实时同步|定时同步)' } 'notification access (must be granted beforehand)'
    Write-Output "Notification mode: $($mode.Current.Name)"
    $null = Wait-Island { Get-IslandText '^暂无通知$' } 'empty filtered inbox'
    Invoke-Button '收起'
    $null = Wait-Preview
    $key = "HKCU:\Software\Classes\AppUserModelId\$id"
    $senderSettings = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\$id"
    Assert-Island (!(Test-Path -LiteralPath $senderSettings)) 'Test sender already exists'
    New-Item -Path $key -ErrorAction Stop | Out-Null
    try {
        New-ItemProperty -LiteralPath $key -Name DisplayName -Value 'Disland Test' | Out-Null
        Invoke-TestToast $id 'show'
        $null = Wait-Preview '通知中心 1'
        $banner = Get-IslandButtons | Where-Object { $_.Current.Name -like '*收到一条新通知*' }
        Write-Output "Unread badge: 1, banner visible: $([bool]$banner)"
        if ($banner) { Save-TestImage 'live-banner' }
        Invoke-Button '展开任务速览'
        Invoke-Button '通知中心'
        $null = Wait-Button '全部已读'
        $testRow = Wait-Island { Get-IslandButtons | Where-Object { $_.Current.Name -like '*内容已隐藏*' } } 'private test notification'
        Save-TestImage 'live-notification'
        Invoke-Button $testRow.Current.Name
        $null = Wait-Button '只查看这一条'
        Assert-Island (!(Get-IslandButtons | Where-Object { $_.Current.Name -eq '从 Windows 删除' })) 'Unverified removal offered'
        $null = Wait-Button '标为已读'
        Invoke-Button '只查看这一条'
        $null = Wait-Island { Get-IslandText '^Local notification check$' } 'one-off preview of test toast'
        Invoke-Button '从 Windows 删除'
        Invoke-Button '取消'
        Invoke-Button '隐藏内容'
        $null = Wait-Button '只查看这一条'
        Assert-Island (!(Get-IslandText '^Local notification check$')) 'Temporary text survived concealment'
        Invoke-Button '返回'
        $null = Wait-Island { !(Get-IslandButtons | Where-Object { $_.Current.Name -eq '全部已读' }) } 'unread count cleared'
        $null = Wait-Button '刷新通知'
        $testRow = Wait-Island { Get-IslandButtons | Where-Object { $_.Current.Name -like '*内容已隐藏*' } } 'test notification still private'
        Invoke-Button $testRow.Current.Name
        Invoke-Button '只查看这一条'
        $null = Wait-Island { Get-IslandText '^Local notification check$' } 'verify test toast before removal'
        Invoke-Button '从 Windows 删除'
        Invoke-Button '确认删除'
        $null = Wait-Island { Get-IslandText '^已从 Windows 通知中心删除$' } 'test removal receipt'
        Invoke-Button '返回'
        $null = Wait-Island { Get-IslandText '^暂无通知$' } 'test toast removed by Disland'
    } finally {
        try { Invoke-TestToast $id 'remove' }
        finally {
            Remove-Item -LiteralPath $key
            if (Test-Path -LiteralPath $senderSettings) {
                Remove-Item -LiteralPath $senderSettings
            }
        }
    }
    $null = Wait-Island { Get-IslandText '^暂无通知$' } 'test toast removed'
    Write-Output 'PASS: live sensors, filtered Windows notification, badge, hidden preview, read and removal'
}

$app = $null
try {
    if ($ScreenshotFlow) {
        if ($Capture -or $ProductOnly -or $LiveSignals) { throw 'Run -ScreenshotFlow separately without -Capture, -LiveSignals or -ProductOnly.' }
        Test-ScreenshotFlow
        return
    }
    if ($Capture) { New-Item -ItemType Directory -Path $images -Force | Out-Null }
    New-Item -ItemType Directory -Path $run | Out-Null
    if ($LiveSignals) { Test-LiveSignals; return }
    Test-StartupMessage 'relative-profile' '绝对路径|absolute paths'
    $blocked = Join-Path $run 'blocked-path'
    New-Item -ItemType File -Path $blocked | Out-Null
    Test-StartupMessage $blocked '剩余磁盘空间|available disk space'
    Test-ProductFlows
    if ($ProductOnly) { return }
    New-TestSessions
    $before = [DislandSmoke]::GetForegroundWindow()
    $app = Start-TestIsland
    $window = Wait-Island { Get-TestWindow } 'startup'
    $null = Wait-Preview '未读，已完成，修复登录超时。进行中，优化搜索体验。进行中，补齐单元测试'
    Assert-Island ($before -eq [DislandSmoke]::GetForegroundWindow()) 'Foreground changed at startup'
    Test-CompactWindow
    Save-TestImage 'compact'
    Invoke-Button '展开任务速览'
    $null = Wait-Button '在 Codex 打开，未读，已完成，修复登录超时'
    $null = Wait-Button '更多'
    $null = Wait-Island { (Get-OpenCount) -eq 3 } 'overview shortlist'
    Save-TestImage 'first-overview'
    Invoke-Button '通知中心'
    Invoke-Button '设置通知'
    # Only change a local preference. Never prompt for or read real notifications.
    Invoke-Button '6 秒'
    $null = Wait-Island {
        $options = (Read-TestProfile).notifications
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
    Invoke-Button '截图与贴图'
    $null = Wait-Button '区域或窗口'
    $null = Wait-Button '当前屏幕'
    Invoke-Button '5 秒'
    $null = Wait-Island {
        $options = (Get-Content -LiteralPath $state -Raw | ConvertFrom-Json).capture
        $options.delay -eq 5 -and $options.excludeHistory -and !$options.shortcut -and $options.showButton
    } 'capture preferences without collecting any desktop pixels'
    Save-TestImage 'capture-settings'
    Invoke-Button '无延时'
    Invoke-Button '返回'
    $null = Wait-Button '跟随系统'
    $null = Wait-Button '截图与贴图'
    Invoke-Button '通知设置'
    $null = Wait-Button '6 秒'
    Invoke-Button '返回'
    Invoke-Button '系统状态'
    # This only enables read-only sensors for the isolated child. No volume
    # changes, recording, notification consent or device operations.
    Invoke-Button '全部开启'
    $null = Wait-Island {
        $options = (Read-TestProfile).system
        $options.volume -and $options.microphone -and $options.usb -and $options.network
    } 'system preference persistence'
    Invoke-Button '全部关闭'
    $null = Wait-Island {
        $options = Read-TestProfile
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
    if (!$PostClicks) { (Wait-Button '拉动小猫展开').SetFocus() }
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
    $null = Wait-Button 'View details, Unread, Completed, 修复登录超时'
    $open = @(Get-IslandButtons | Where-Object { $_.Current.Name -like 'Open in Codex, *' })
    Assert-Island ($open.Count -eq 2) 'Changing language cleared the filter'
    Assert-Island ($window.Current.Name -eq 'Disland · Codex tasks') 'Window title did not change'
    Stop-TestIsland
    $app = Start-TestIsland
    $window = Wait-Island { Get-TestWindow } 'restart in English'
    $null = Wait-Island {
        Get-IslandButtons | Where-Object { $_.Current.Name -like 'Expand task overview, Unread, Completed, 修复登录超时.*' }
    } 'English preview with original session names'
    # This must work on the first tap even if the WebView briefly blurs
    # while taking focus. A second click would mask a capture regression.
    Invoke-Button 'Pull the cat to expand'
    $null = Wait-Button 'Open in Codex, Running, 优化搜索体验'
    Invoke-Button 'Island settings'
    Invoke-Button '简体中文'
    $null = Wait-Button '跟随系统'
    Invoke-Button '返回'
    Invoke-Button '更多'
    Invoke-Button '未读 2'
    Invoke-Button '查看详情，未读，已完成，修复登录超时'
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
    $null = Wait-Preview '保留未读，已完成，优化搜索体验'
    Stop-TestIsland

    $app = Start-TestIsland
    $window = Wait-Island { Get-TestWindow } 'restart'
    $null = Wait-Preview '保留未读，已完成，优化搜索体验'
    Invoke-Button '展开任务速览'
    $null = Wait-Button '收起'
    Invoke-Button '更多'
    $null = Wait-Button '在 Codex 打开，已读，已完成，修复登录超时'
    $null = Wait-Button '未读 2'
    $null = Wait-Button '进行中 2'
    Invoke-Button '查看详情，保留未读，已完成，优化搜索体验'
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
    Assert-Island (!$summary.Contains('未读，已完成，优化搜索体验')) 'Stale unread replaced new running turn'
    Save-TestImage 'resumed'
    $before = [DislandSmoke]::GetForegroundWindow()
    $finished = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    @{type='event_msg'; payload=@{type='task_complete'; turn_id='again'; completed_at=$finished}} |
        ConvertTo-Json -Compress | Add-Content -LiteralPath $log -Encoding utf8
    $null = Wait-Preview '未读，已完成，优化搜索体验'
    $compactBottom = $window.Current.BoundingRectangle.Top + 106*[DislandSmoke]::GetDpiForWindow($window.Current.NativeWindowHandle)/96
    $null = Wait-Island { (Get-TestGrip).Bottom -gt $compactBottom + 10 } 'greeting'
    Start-Sleep -Milliseconds 380
    Save-TestImage 'greeting'
    $null = Wait-Island { [math]::Abs((Get-TestGrip).Bottom - $compactBottom) -le 1 } 'greeting end'
    Assert-Island ($before -eq [DislandSmoke]::GetForegroundWindow()) 'Greeting stole focus'

    # Invalid demo IDs never dispatch a real link or consume either reminder.
    Invoke-Button '展开任务速览'
    Invoke-Button '在 Codex 打开，未读，已完成，优化搜索体验'
    $null = Wait-Button '重试打开'
    $null = Wait-Button '标为已读'
    Invoke-Button '重试打开'
    $null = Wait-Button '标为已读'
    Save-TestImage 'link-problem'
    Invoke-Button '收起'
    Invoke-Button '展开任务速览'
    Invoke-Button '更多'
    $null = Wait-Button '在 Codex 打开，未读，已完成，优化搜索体验'
    $null = Wait-Button '未读 3'
    Invoke-Button '查看详情，未读，已完成，优化搜索体验'
    $null = Wait-Button '标为未读'
    Invoke-Button '返回'
    $null = Wait-Button '未读 2'
    Invoke-Button '查看详情，保留未读，历史轮次，已完成，优化搜索体验'
    $null = Wait-Button '标为已读'
    Invoke-Button '标为已读'
    $null = Wait-Button '未读 1'
    $null = Wait-Button '全部 6'
    if ($PostClicks) {
        Invoke-Button '收起'
        $null = Wait-Preview
        Test-TrayPrivacy
    }
    Stop-TestIsland
    $savedProfile = Get-Content -LiteralPath $state -Raw | ConvertFrom-Json
    Assert-Island ($savedProfile.system.volume -eq $false -and $savedProfile.system.microphone -eq $false -and $savedProfile.system.followQuiet) 'Unrelated settings changed'
    Assert-Island ($savedProfile.notifications.seconds -eq 6 -and !$savedProfile.notifications.enabled) 'Notification preferences changed'
    Assert-Island ($savedProfile.capture.delay -eq 0 -and $savedProfile.capture.excludeHistory -and
        $savedProfile.capture.showButton -and !$savedProfile.capture.shortcut) 'Capture preferences changed'
    Write-Output 'PASS: shape, pull and tap, focus, singleton, languages, notification, capture and system settings, filters, resume, greeting, automatic/manual read, invalid link, restart, profile retention and exit'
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
