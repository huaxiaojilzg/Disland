#requires -Version 7.4
# Uses the real current-user uninstall entry and Start menu. Never replace a user's installation.
param(
    [ValidateSet('Local','IdentityTest','Signed')][string]$Mode = 'Local',
    [string]$PreviousInstaller,
    [switch]$WindowSmoke
)

$ErrorActionPreference = 'Stop'
$target = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\target'))
$built = Get-Item -LiteralPath "$target\x86_64-pc-windows-msvc\release\disland.exe"
$version = $built.VersionInfo.ProductVersion
$location = @{ Local='installer'; Signed='signed'; IdentityTest='identity-test' }[$Mode]
$output = "$target\$location\$version"
if ($Mode -ne 'Local') { $built = Get-Item -LiteralPath "$output\identity\disland.exe" }
$setup = Get-Item -LiteralPath "$output\Disland-$version-windows-x64-setup.exe"
if ($Mode -eq 'Signed') {
    . "$PSScriptRoot\build-identity.ps1"
    $signer = (Get-AuthenticodeSignature -LiteralPath $setup.FullName).SignerCertificate.Thumbprint
    foreach ($file in $built.FullName, $setup.FullName, "$output\identity\Disland.identity.msix", "$output\identity\identity.ps1") {
        Assert-DislandSignature $file $signer
    }
    # Windows PowerShell includes the Appx commands even on systems where
    # the module cannot be loaded in PowerShell 7.
    function Assert-NoDislandIdentity {
        & "$env:WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command '
            $ErrorActionPreference = "Stop"
            if (Get-AppxPackage -Name "huaxiaojilzg.Disland") { exit 1 }
            exit 0'
        if ($LASTEXITCODE) { throw 'Expected no registered Disland package in the test profile.' }
    }
    Assert-NoDislandIdentity
}
if ($PreviousInstaller) {
    $previous = Get-Item -LiteralPath $PreviousInstaller
    if ($previous.VersionInfo.FileVersionRaw -ge $built.VersionInfo.FileVersionRaw -or
        $previous.VersionInfo.ProductName.Trim() -ne 'Disland') { throw 'Expected an earlier Disland setup.' }
    $priorHash = (Get-FileHash -LiteralPath $previous.FullName -Algorithm SHA256).Hash
    if ((Get-Content -LiteralPath (Join-Path $previous.Directory 'SHA256SUMS.txt') -Raw).Trim() -ne "$priorHash  $($previous.Name)") {
        throw 'Older installer checksum mismatch.'
    }
}
$checksum = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash
if ((Get-Content -LiteralPath "$output\SHA256SUMS.txt" -Raw).Trim() -ne "$checksum  $($setup.Name)") {
    throw 'Setup checksum mismatch. Rebuild before testing.'
}

$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\huaxiaojilzg.Disland_is1'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'Disland.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Disland.lnk'
foreach ($path in $key, $menu, $desktop, "$env:LOCALAPPDATA\Programs\Disland") {
    if (Test-Path -LiteralPath $path) { throw 'Disland is already installed or has a shortcut. Test in a clean user profile.' }
}

$run = Join-Path $target ("setup-test-" + [guid]::NewGuid().ToString('N'))
$dir = Join-Path $run '安装测试 Disland'
$exe = Join-Path $dir 'disland.exe'
$uninstaller = Join-Path $dir 'unins000.exe'
$state = Join-Path $run 'data\state.json'
$oldData = $env:DISLAND_DATA_DIR
$oldCodex = $env:CODEX_HOME

function Invoke-DislandSetup([string] $File, [string] $Stage, [string] $Options = '') {
    $arguments = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /LOG=`"$run\$Stage.log`" $Options"
    $process = Start-Process -FilePath $File -ArgumentList $arguments -WindowStyle Hidden -PassThru -Wait
    if ($process.ExitCode -ne 0) { throw "$Stage exited with $($process.ExitCode). See $run\$Stage.log" }
}

function Test-DislandRegistration {
    if (!(Test-Path -LiteralPath $key)) { return $false }
    $entry = Get-ItemProperty -LiteralPath $key
    return $entry.InstallLocation.TrimEnd('\') -eq $dir -and
        $entry.UninstallString -eq "`"$uninstaller`""
}

try {
    $env:DISLAND_DATA_DIR = "$run\data"
    $env:CODEX_HOME = "$run\codex"
    New-Item -ItemType Directory -Path $env:DISLAND_DATA_DIR, "$env:CODEX_HOME\sessions" | Out-Null
    New-Item -ItemType File -Path "$env:CODEX_HOME\session_index.jsonl" | Out-Null
    '{"language":"en","baseline":42,"hide_tether":true,"marks":{"test/turn":false}}' | Set-Content -LiteralPath $state
    # A legacy profile without title consent must survive every setup step.
    # Include a byte-for-byte damaged backup and WebView2 data in that check.
    $backup = Join-Path $env:DISLAND_DATA_DIR 'backups\state-1.json'
    $webData = Join-Path $env:DISLAND_DATA_DIR 'WebView2\fixture'
    New-Item -ItemType Directory -Path (Split-Path $backup),(Split-Path $webData) | Out-Null
    [IO.File]::WriteAllText($backup,'{"sample":')
    [IO.File]::WriteAllText($webData,'synthetic-browser-state')
    $before = Get-FileHash -LiteralPath $state,$backup,$webData
    function Assert-TestProfile([string] $Stage) {
        foreach ($file in $before) {
            if ((Get-FileHash -LiteralPath $file.Path).Hash -ne $file.Hash) {
                throw "Profile changed during $Stage."
            }
        }
    }
    $shell = New-Object -ComObject WScript.Shell
    if ($PreviousInstaller) {
        Invoke-DislandSetup $previous.FullName 'previous' "/DIR=`"$dir`" /LANG=zhCN"
        if (!(Test-DislandRegistration) -or (Get-Item -LiteralPath $exe).VersionInfo.FileVersionRaw -ne $previous.VersionInfo.FileVersionRaw) {
            throw 'Older installation failed.'
        }
        Assert-TestProfile 'previous setup'
    }
    foreach ($stage in 'install', 'reinstall') {
        $language = if ($stage -eq 'install') { 'zhCN' } else { 'en' }
        Invoke-DislandSetup $setup.FullName $stage "/DIR=`"$dir`" /LANG=$language"
        if (!(Test-DislandRegistration) -or (Get-ItemProperty -LiteralPath $key).DisplayVersion -ne $version) {
            throw 'Unexpected current-user uninstall entry.'
        }
        if ($Mode -ne 'Local') {
            foreach ($file in 'identity.ps1','Disland.identity.msix','Assets\StoreLogo.png','Assets\Square44x44Logo.png','Assets\Square150x150Logo.png') {
                if ((Get-FileHash -LiteralPath "$dir\$file").Hash -ne (Get-FileHash -LiteralPath "$output\identity\$file").Hash) {
                    throw 'Identity input mismatch.'
                }
            }
            $probe = Start-Process -FilePath $exe -ArgumentList '--check-identity' -WindowStyle Hidden -PassThru -Wait
            if (($Mode -eq 'Signed') -ne ($probe.ExitCode -eq 0)) { throw 'Unexpected package identity.' }
            if ($Mode -eq 'Signed') { Assert-DislandSignature $uninstaller $signer }
        }
        if ((Get-ItemPropertyValue -LiteralPath $key -Name 'Inno Setup: Language') -ne $language) {
            throw "Unexpected installer language for $stage."
        }
        if (!(Test-Path -LiteralPath $menu) -or $shell.CreateShortcut($menu).TargetPath -ne $exe -or
            (Test-Path -LiteralPath $desktop)) { throw 'Unexpected shortcut configuration.' }
        if ((Get-FileHash -LiteralPath $exe).Hash -ne (Get-FileHash -LiteralPath $built.FullName).Hash) {
            throw 'Installed executable differs from the release build.'
        }
        $diagnostic = & $exe --check | Out-String
        if ($LASTEXITCODE -or $diagnostic -notmatch 'source=Ready tasks=0 .*settings_ok=true') {
            throw 'Installed program failed to read the isolated profile.'
        }
        if ($WindowSmoke -and $stage -eq 'install') {
            # Test the actual installed executable before replacing it again.
            # The window suite uses its own data and Codex fixture directories.
            & "$PSScriptRoot\test-windows.ps1" -Executable $exe -PostClicks -Capture
        }
        Assert-TestProfile $stage
    }
} finally {
    try {
        if ((Test-DislandRegistration) -and (Test-Path -LiteralPath $uninstaller)) {
            Invoke-DislandSetup $uninstaller 'uninstall'
        }
    } finally {
        $env:DISLAND_DATA_DIR = $oldData
        $env:CODEX_HOME = $oldCodex
    }
}
foreach ($path in $dir, $key, $menu, $desktop) {
    if (Test-Path -LiteralPath $path) { throw "Uninstall left an unexpected entry. See $run" }
}
Assert-TestProfile 'uninstall'
if ($Mode -eq 'Signed') { Assert-NoDislandIdentity }
if ($PreviousInstaller) { Write-Host "Verified upgrade from $($previous.VersionInfo.FileVersionRaw)." }
Write-Host "Verified Disland $version setup, reinstall, --check, uninstall and profile retention."
