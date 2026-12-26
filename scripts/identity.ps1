# Runs in the installing user's Windows PowerShell 5.1, never elevated.
param([Parameter(Mandatory)][ValidateSet('Register','Unregister')][string]$Operation)
$ErrorActionPreference = 'Stop'
$name = 'huaxiaojilzg.Disland'
$package = Join-Path $PSScriptRoot 'Disland.identity.msix'
$exe = Join-Path $PSScriptRoot 'disland.exe'

function Test-DislandIdentity {
    $app = Start-Process -FilePath $exe -ArgumentList '--check-identity' -WindowStyle Hidden -Wait -PassThru
    return $app.ExitCode -eq 0
}

try {
    # Only manage this package family. Keep another publisher's package intact.
    $signature = Get-AuthenticodeSignature -LiteralPath $exe
    if ($signature.Status -ne 'Valid') { throw 'Untrusted publisher.' }
    $publisher = $signature.SignerCertificate.Subject
    $installed = @(Get-AppxPackage -Name $name | Where-Object { $_.Publisher -eq $publisher })
    if ($Operation -eq 'Unregister') {
        foreach ($item in $installed) {
            if (Test-DislandIdentity) { Remove-AppxPackage -Package $item.PackageFullName -ErrorAction Stop }
        }
    } else {
        $version = [version](Get-Item -LiteralPath $exe).VersionInfo.FileVersionRaw
        if ($installed.Count -eq 1 -and [version]$installed[0].Version -eq $version -and (Test-DislandIdentity)) {
            exit 0
        }
        $identity = Get-AuthenticodeSignature -LiteralPath $package
        if ($identity.Status -ne 'Valid' -or $identity.SignerCertificate.Thumbprint -ne $signature.SignerCertificate.Thumbprint) {
            throw 'Unexpected package signer.'
        }
        # A versioned update is registered in place. Do not unregister a
        # working package on signature, policy or deployment failures.
        Add-AppxPackage -Path $package -ExternalLocation $PSScriptRoot -ErrorAction Stop
        if (!(Test-DislandIdentity)) { throw 'Application identity missing.' }
    }
    exit 0
} catch {
    # Do not write deployment diagnostics containing paths to the installer log.
    exit 1
}
