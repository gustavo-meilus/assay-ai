#Requires -Version 5.1
<#
.SYNOPSIS
    Standalone Windows installer for assay (zero npm, Node.js, or Python runtime).
.DESCRIPTION
    Downloads the release archive for windows-x64 from GitHub Releases, verifies
    its SHA-256 digest against SHA256SUMS.txt, installs assay.exe, and adds the
    install directory to the User PATH idempotently.
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
    [Parameter()]
    [string]$Version = 'latest',

    [Parameter()]
    [string]$InstallDir = (Join-Path -Path $env:LOCALAPPDATA -ChildPath 'assay\bin'),

    [Parameter()]
    [string]$Repo = 'gustavo-meilus/assay-ai',

    [Parameter()]
    [switch]$DryRun,

    [Parameter()]
    [switch]$NoPathUpdate
)

Set-StrictMode -Version 3.0
$ErrorActionPreference = 'Stop'

function Resolve-AssayTag {
    param(
        [Parameter(Mandatory = $true)]
        [string]$RawVersion
    )

    $trimmed = $RawVersion.Trim()
    if ([string]::IsNullOrWhiteSpace($trimmed)) {
        throw 'Version must not be empty.'
    }
    if ($trimmed -eq 'latest') {
        return 'latest'
    }
    if ($trimmed.StartsWith('v')) {
        return $trimmed
    }
    return "v$trimmed"
}

function Add-DirectoryToUserPath {
    param(
        [Parameter(Mandatory = $true)]
        [string]$TargetDir
    )

    $normalizedTarget = $TargetDir.TrimEnd('\')
    $currentPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if ($null -eq $currentPath) {
        $currentPath = ''
    }

    $entries = [System.Collections.Generic.List[string]]::new()
    $alreadyPresent = $false
    foreach ($item in $currentPath.Split(';')) {
        $trimmedItem = $item.Trim()
        if ([string]::IsNullOrEmpty($trimmedItem)) {
            continue
        }
        $entries.Add($trimmedItem)
        if ($trimmedItem.TrimEnd('\').Equals($normalizedTarget, [System.StringComparison]::OrdinalIgnoreCase)) {
            $alreadyPresent = $true
        }
    }

    if ($alreadyPresent) {
        Write-Verbose "User PATH already contains '$normalizedTarget'."
        return $false
    }

    $entries.Add($normalizedTarget)
    $updatedPath = [string]::Join(';', $entries)
    [Environment]::SetEnvironmentVariable('Path', $updatedPath, 'User')
    return $true
}

if (-not [Environment]::Is64BitOperatingSystem) {
    throw 'Unsupported platform: assay publishes 64-bit windows-x64 binaries.'
}
if ([string]::IsNullOrWhiteSpace($Repo)) {
    throw 'Repo must not be empty.'
}
if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    throw 'InstallDir must not be empty.'
}

$platform = 'windows-x64'
$tag = Resolve-AssayTag -RawVersion $Version
$installPath = Join-Path -Path $InstallDir -ChildPath 'assay.exe'

if ($tag -eq 'latest') {
    $baseUrl = "https://github.com/$Repo/releases/latest/download"
    $archiveName = "assay-<latest>-$platform.zip"
} else {
    $baseUrl = "https://github.com/$Repo/releases/download/$tag"
    $archiveName = "assay-$tag-$platform.zip"
}
$checksumsUrl = "$baseUrl/SHA256SUMS.txt"
$archiveUrl = "$baseUrl/$archiveName"

if ($DryRun -or $WhatIfPreference) {
    $plan = [PSCustomObject]@{
        Repo           = $Repo
        Platform       = $platform
        Version        = $tag
        ChecksumsUrl   = $checksumsUrl
        ArchiveUrl     = $archiveUrl
        InstallPath    = $installPath
        UpdateUserPath = (-not $NoPathUpdate)
        WindowsScope   = 'Offline CLI only in v0.1.0; live CDP/Drone requires WSL2 or ghcr.io/gustavo-meilus/assay'
    }
    $plan | Format-List
    Write-Information -MessageData 'Note (v0.1.0 Windows scope): Native assay.exe supports offline CLI workflows (init, update, status, impact, validate, oracle eval, graduate, archive). Live CDP/Drone execution (browser, stg, drone) requires WSL2 or ghcr.io/gustavo-meilus/assay.' -InformationAction Continue
    exit 0
}

[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$tempDir = Join-Path -Path ([System.IO.Path]::GetTempPath()) -ChildPath ("assay-install-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tempDir -Force | Out-Null

try {
    $checksumsPath = Join-Path -Path $tempDir -ChildPath 'SHA256SUMS.txt'
    Write-Verbose "Fetching checksums from $checksumsUrl"
    Invoke-WebRequest -Uri $checksumsUrl -OutFile $checksumsPath -UseBasicParsing

    $checksumLines = Get-Content -Path $checksumsPath
    $expectedHash = $null
    $resolvedArchive = $null
    $pattern = if ($tag -eq 'latest') {
        "^([0-9a-fA-F]{64})\s+\*?(assay-[^\s/\\]+-$([regex]::Escape($platform))\.zip)$"
    } else {
        "^([0-9a-fA-F]{64})\s+\*?($([regex]::Escape($archiveName)))$"
    }

    foreach ($line in $checksumLines) {
        if ($line -match $pattern) {
            $expectedHash = $Matches[1].ToLowerInvariant()
            $resolvedArchive = $Matches[2]
            break
        }
    }

    if ($null -eq $expectedHash -or $null -eq $resolvedArchive) {
        throw "Checksum entry not found for $platform in SHA256SUMS.txt."
    }

    $resolvedArchiveUrl = "$baseUrl/$resolvedArchive"
    $zipPath = Join-Path -Path $tempDir -ChildPath $resolvedArchive
    Write-Verbose "Downloading $resolvedArchiveUrl"
    Invoke-WebRequest -Uri $resolvedArchiveUrl -OutFile $zipPath -UseBasicParsing

    $actualHash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -ne $expectedHash) {
        throw "SHA-256 mismatch for ${resolvedArchive}: expected $expectedHash, got $actualHash."
    }

    $extractDir = Join-Path -Path $tempDir -ChildPath 'extract'
    Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force
    $extractedBin = Join-Path -Path $extractDir -ChildPath 'assay.exe'
    if (-not (Test-Path -Path $extractedBin -PathType Leaf)) {
        throw "Archive $resolvedArchive did not contain assay.exe."
    }

    if ($PSCmdlet.ShouldProcess($installPath, 'Install assay.exe')) {
        New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
        Copy-Item -Path $extractedBin -Destination $installPath -Force
    }

    if (-not $NoPathUpdate -and $PSCmdlet.ShouldProcess('User PATH', "Ensure $InstallDir is present")) {
        $null = Add-DirectoryToUserPath -TargetDir $InstallDir
    }

    Write-Information -MessageData "Installed assay.exe to $installPath (SHA-256 verified: $actualHash)" -InformationAction Continue
    Write-Information -MessageData 'Note (v0.1.0 Windows scope): Native assay.exe supports offline CLI workflows (init, update, status, impact, validate, oracle eval, graduate, archive). Live CDP/Drone execution (browser, stg, drone) requires WSL2 or ghcr.io/gustavo-meilus/assay.' -InformationAction Continue
}
finally {
    if (Test-Path -Path $tempDir) {
        Remove-Item -Path $tempDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
