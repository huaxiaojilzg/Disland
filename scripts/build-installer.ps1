#requires -Version 7.4
param(
    [string] $Iscc,
    [ValidateSet('Local','IdentityTest','Signed')][string]$Mode = 'Local',
    [ValidatePattern('^[a-fA-F0-9]{40}$')][string]$SigningThumbprint,
    [ValidatePattern('^https?://[a-zA-Z0-9._/-]+$')][string]$Timestamp = 'http://timestamp.digicert.com'
)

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
. "$PSScriptRoot\build-identity.ps1"
if ($Mode -eq 'Signed') {
    if (!$SigningThumbprint) { throw 'Signed builds require a trusted code signing certificate thumbprint.' }
    $certificate = Get-Item -LiteralPath "Cert:\CurrentUser\My\$SigningThumbprint"
    if (!$certificate.HasPrivateKey -or !$certificate.Verify() -or
        '1.3.6.1.5.5.7.3.3' -notin $certificate.EnhancedKeyUsageList.ObjectId) {
        throw 'Signing certificate is not usable or not trusted for code signing.'
    }
} elseif ($SigningThumbprint) { throw 'A signing certificate requires -Mode Signed.' }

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

    $location = @{ Local='installer'; Signed='signed'; IdentityTest='identity-test' }[$Mode]
    $output = Join-Path $root "target\$location\$version"
    $name = "Disland-$version-windows-x64-setup"
    $extra = @()
    if ($Mode -ne 'Local') {
        $sdk = Get-ChildItem -Directory -Path "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64" |
            Where-Object { Test-Path -LiteralPath "$($_.FullName)\makeappx.exe" } |
            Sort-Object { [version]$_.Parent.Name } -Descending | Select-Object -First 1 -ExpandProperty FullName
        if (!$sdk) { throw 'Install Windows SDK with MakeAppx, mt and SignTool.' }
        $publisher = if ($Mode -eq 'Signed') { $certificate.Subject } else { 'CN=Disland Test' }
        $stage = New-DislandIdentity -Binary $app -Folder $output -Publisher $publisher -Sdk $sdk
        $app = Get-Item -LiteralPath "$stage\disland.exe"
        $extra += "/DIdentityDir=$stage"
        if ($Mode -eq 'Signed') {
            $tool = Join-Path $sdk 'signtool.exe'
            foreach ($file in $app.FullName, "$stage\Disland.identity.msix") {
                Protect-DislandFile $file $tool $SigningThumbprint $Timestamp
            }
            $script = Join-Path $stage 'identity.ps1'
            Set-AuthenticodeSignature -FilePath $script -Certificate $certificate -HashAlgorithm SHA256 -TimestampServer $Timestamp | Out-Null
            Assert-DislandSignature $script $SigningThumbprint
            $extra += '/DProductionSigning'
            $extra += '/Sdislandsign="' + $tool + '" sign /fd SHA256 /sha1 ' + $SigningThumbprint +
                ' /tr ' + $Timestamp + ' /td SHA256 $f'
        }
    }
    & $Iscc /Q "/DAppVersion=$version" "/DAppExe=$($app.FullName)" "/O$output" "/F$name" @extra "$PSScriptRoot\disland.iss"
    if ($LASTEXITCODE) { throw 'Inno Setup compilation failed.' }
    $setup = Get-Item -LiteralPath "$output\$name.exe"
    if ($Mode -eq 'Signed') { Assert-DislandSignature $setup.FullName $SigningThumbprint }
    else { Write-Warning 'Local validation only. Do not publish unsigned builds.' }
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
