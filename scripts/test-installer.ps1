#requires -Version 7.4
# Uses the real current-user uninstall entry and Start menu. Never replace a user's installation.
param()

$ErrorActionPreference = 'Stop'
$target = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\target'))
$built = Get-Item -LiteralPath "$target\x86_64-pc-windows-msvc\release\disland.exe"
$version = $built.VersionInfo.ProductVersion
$output = "$target\installer\$version"
$setup = Get-Item -LiteralPath "$output\Disland-$version-windows-x64-setup.exe"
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
        $entry.UninstallString -eq "`"$uninstaller`"" -and $entry.DisplayVersion -eq $version
}

try {
    $env:DISLAND_DATA_DIR = "$run\data"
    $env:CODEX_HOME = "$run\codex"
    New-Item -ItemType Directory -Path $env:DISLAND_DATA_DIR, "$env:CODEX_HOME\sessions" | Out-Null
    New-Item -ItemType File -Path "$env:CODEX_HOME\session_index.jsonl" | Out-Null
    '{"language":"en","baseline":42,"hide_tether":true,"marks":{"test/turn":false}}' | Set-Content -LiteralPath $state
    $before = (Get-FileHash -LiteralPath $state).Hash
    $shell = New-Object -ComObject WScript.Shell
    foreach ($stage in 'install', 'reinstall') {
        $language = if ($stage -eq 'install') { 'zhCN' } else { 'en' }
        Invoke-DislandSetup $setup.FullName $stage "/DIR=`"$dir`" /LANG=$language"
        if (!(Test-DislandRegistration)) { throw 'Unexpected current-user uninstall entry.' }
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
if ((Get-FileHash -LiteralPath $state).Hash -ne $before) { throw 'Profile was changed.' }
Write-Host "Verified Disland $version setup, reinstall, --check, uninstall and profile retention."
