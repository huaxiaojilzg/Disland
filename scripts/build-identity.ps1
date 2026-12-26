# Dot-sourced only by build-installer.ps1. The certificate and private key never enter the repository.
function New-DislandIdentity {
    param([IO.FileInfo]$Binary, [string]$Folder, [string]$Publisher, [string]$Sdk)
    $stage = Join-Path $Folder 'identity'
    $manifest = Join-Path $stage 'manifest'
    $assets = Join-Path $stage 'Assets'
    New-Item -ItemType Directory -Path $manifest,$assets -Force | Out-Null
    $appPath = Join-Path $stage 'disland.exe'
    Copy-Item -LiteralPath $Binary.FullName -Destination $appPath -Force
    Copy-Item -LiteralPath "$PSScriptRoot\identity.ps1" -Destination $stage -Force
    $version = $Binary.VersionInfo.FileVersionRaw.ToString()
    [xml]$xml = Get-Content -LiteralPath "$PSScriptRoot\identity.xml" -Raw
    $xml.Package.Identity.Publisher = $Publisher
    $xml.Package.Identity.Version = $version
    $xml.Save("$manifest\AppxManifest.xml")
    $packageName = $xml.Package.Identity.Name
    $applicationId = $xml.Package.Applications.Application.Id
    $subject = [Security.SecurityElement]::Escape($Publisher)
    @"
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly manifestVersion="1.0" xmlns="urn:schemas-microsoft-com:asm.v1">
  <assemblyIdentity name="$packageName" version="$version" type="win32" processorArchitecture="amd64"/>
  <msix xmlns="urn:schemas-microsoft-com:msix.v1" publisher="$subject" packageName="$packageName" applicationId="$applicationId"/>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security>
  </trustInfo>
</assembly>
"@ | Set-Content -LiteralPath "$stage\disland.manifest" -Encoding utf8NoBOM
    & "$Sdk\mt.exe" -nologo -manifest "$stage\disland.manifest" "-outputresource:$appPath;#1" | Out-Host
    if ($LASTEXITCODE) { throw 'Could not embed the identity manifest.' }
    & "$Sdk\mt.exe" -nologo "-inputresource:$appPath;#1" "-out:$stage\embedded.xml" | Out-Host
    if ($LASTEXITCODE) { throw 'Could not extract the embedded identity.' }
    [xml]$embedded = Get-Content -LiteralPath "$stage\embedded.xml" -Raw
    $id = $embedded.assembly.msix
    if ($id.publisher -cne $Publisher -or $id.packageName -cne $packageName -or $id.applicationId -cne $applicationId) {
        throw 'The embedded and external identities differ.'
    }
    # Raster assets are generated from the same multi-resolution client icon.
    Add-Type -AssemblyName System.Drawing
    foreach ($entry in @{ StoreLogo=50; Square44x44Logo=44; Square150x150Logo=150 }.GetEnumerator()) {
        $n = $entry.Value
        $icon = [Drawing.Icon]::new("$PSScriptRoot\..\ui\disland.ico", $n, $n)
        try {
            $image = $icon.ToBitmap()
            try {
                $scaled = [Drawing.Bitmap]::new($image, $n, $n)
                try { $scaled.Save("$assets\$($entry.Key).png", [Drawing.Imaging.ImageFormat]::Png) }
                finally { $scaled.Dispose() }
            } finally { $image.Dispose() }
        } finally { $icon.Dispose() }
    }
    $msix = Join-Path $stage 'Disland.identity.msix'
    # /nv is required for external content; verify the manifest in the resulting package as well.
    & "$Sdk\makeappx.exe" pack /d $manifest /p $msix /nv /o | Out-Host
    if ($LASTEXITCODE) { throw 'Making the external identity package failed.' }
    $zip = [IO.Compression.ZipFile]::OpenRead($msix)
    try {
        $reader = [IO.StreamReader]::new($zip.GetEntry('AppxManifest.xml').Open())
        try { [xml]$packed = $reader.ReadToEnd() } finally { $reader.Dispose() }
        if ($packed.Package.Identity.Publisher -cne $Publisher -or $packed.Package.Identity.Version -ne $version -or
            $packed.Package.Identity.Name -cne $id.packageName -or $packed.Package.Applications.Application.Id -cne $id.applicationId -or
            $packed.Package.Properties.AllowExternalContent -ne 'true' -or
            'userNotificationListener' -notin $packed.Package.Capabilities.Capability.Name) {
            throw 'Packaged notification manifest validation failed.'
        }
    } finally { $zip.Dispose() }
    return $stage
}

function Assert-DislandSignature([string]$File, [string]$Thumbprint) {
    $signature = Get-AuthenticodeSignature -LiteralPath $File
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $Thumbprint -or
        !$signature.TimeStamperCertificate) { throw "Missing trusted timestamped signature on $([IO.Path]::GetFileName($File))" }
}

function Protect-DislandFile([string]$File, [string]$Tool, [string]$Thumbprint, [string]$Timestamp) {
    & $Tool sign /fd SHA256 /sha1 $Thumbprint /tr $Timestamp /td SHA256 $File
    if ($LASTEXITCODE) { throw 'Code signing failed.' }
    & $Tool verify /pa /all /tw $File
    if ($LASTEXITCODE) { throw 'Signature verification failed.' }
    Assert-DislandSignature $File $Thumbprint
}
