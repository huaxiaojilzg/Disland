#requires -Version 7.4
param([string] $Iscc)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (!$IsWindows) { throw 'Build the installer on Windows with the MSVC toolchain.' }
if (!$Iscc) {
    $Iscc = @(
        (Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue).Source
        "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe"
        "$env:ProgramFiles\Inno Setup 7\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
}
if (!$Iscc) { throw 'Install Inno Setup 7 or specify -Iscc <path to ISCC.exe>.' }
$Iscc = (Get-Item -LiteralPath $Iscc).FullName

Push-Location -LiteralPath $root
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $target = 'x86_64-pc-windows-msvc'
    # Only the distributed build links the VC runtime statically. Keep local paths out of diagnostics.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        '-Ctarget-feature=+crt-static'
        "--remap-path-prefix=$root=."
        "--remap-path-prefix=$HOME=."
    ) -join [char]31
    cargo build --locked --release --target $target --target-dir target
    if ($LASTEXITCODE) { throw 'Cargo build failed.' }
    $app = Get-Item -LiteralPath "target\$target\release\disland.exe"
    $version = $app.VersionInfo.ProductVersion
    if ($version -notmatch '^\d+\.\d+\.\d+$' -or $app.VersionInfo.FileVersionRaw -ne [version]"$version.0") {
        throw 'Expected a stable major.minor.patch version in the Disland executable.'
    }

    $output = Join-Path $root "target\installer\$version"
    $name = "Disland-$version-windows-x64-setup"
    & $Iscc /Q "/DAppVersion=$version" "/DAppExe=$($app.FullName)" "/O$output" "/F$name" "$PSScriptRoot\disland.iss"
    if ($LASTEXITCODE) { throw 'Inno Setup compilation failed.' }
    $setup = Get-Item -LiteralPath "$output\$name.exe"
    if ($setup.VersionInfo.FileVersionRaw -ne $app.VersionInfo.FileVersionRaw) {
        throw 'Installer and application versions differ.'
    }
    $hash = (Get-FileHash -LiteralPath $setup.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $($setup.Name)" | Set-Content -LiteralPath "$output\SHA256SUMS.txt" -Encoding ascii
    Write-Host "Installer  $($setup.FullName)"
    Write-Host "SHA-256    $hash"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    Pop-Location
}
