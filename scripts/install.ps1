#Requires -Version 5.1
<#
.SYNOPSIS
  Install the ga4gh-infra all-in-one binary and default native configuration.

.EXAMPLE
  irm https://raw.githubusercontent.com/<org>/ga4gh-infra/main/scripts/install.ps1 | iex

.NOTES
  Environment variables:
    GA4GH_INFRA_REPO          GitHub repo (default: SynapticFour/ga4gh-infra)
    GA4GH_INFRA_VERSION       Release version without v prefix (default: latest)
    GA4GH_INFRA_INSTALL_DIR   Binary directory (default: %LOCALAPPDATA%\Programs\ga4gh-infra)
    GA4GH_INFRA_CONFIG_DIR    Config directory (default: %USERPROFILE%\.config\ga4gh-infra)
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Repo = if ($env:GA4GH_INFRA_REPO) { $env:GA4GH_INFRA_REPO } else { "SynapticFour/ga4gh-infra" }
$Version = $env:GA4GH_INFRA_VERSION
$InstallDir = if ($env:GA4GH_INFRA_INSTALL_DIR) {
    $env:GA4GH_INFRA_INSTALL_DIR
} else {
    Join-Path $env:LOCALAPPDATA "Programs\ga4gh-infra"
}
$ConfigDir = if ($env:GA4GH_INFRA_CONFIG_DIR) {
    $env:GA4GH_INFRA_CONFIG_DIR
} else {
    Join-Path $env:USERPROFILE ".config\ga4gh-infra"
}
$Ref = if ($env:GA4GH_INFRA_REF) { $env:GA4GH_INFRA_REF } else { "main" }
$RawBase = "https://raw.githubusercontent.com/$Repo/$Ref"

function Write-Step($Message) {
    Write-Host "==> $Message"
}

function Get-RustTarget {
    if ($env:PROCESSOR_ARCHITECTURE -eq "AMD64") {
        return "x86_64-pc-windows-msvc"
    }
    if ($env:PROCESSOR_ARCHITECTURE -eq "ARM64") {
        return "aarch64-pc-windows-msvc"
    }
    throw "Unsupported Windows architecture: $($env:PROCESSOR_ARCHITECTURE)"
}

function Get-ReleaseTag {
    if ($Version) {
        return "ga4gh-infra-v$Version"
    }
    # The page and not the API: the API answers 60 questions an hour for everybody behind one address.
    $request = [Net.WebRequest]::Create("https://github.com/$Repo/releases/latest")
    $request.Method = "HEAD"
    $response = $request.GetResponse()
    try { return $response.ResponseUri.Segments[-1] } finally { $response.Close() }
}

function Install-Binary {
    param(
        [string]$Tag,
        [string]$Target
    )

    $asset = "ga4gh-infra-$Target.zip"
    $url = "https://github.com/$Repo/releases/download/$Tag/$asset"
    if ($Tag -eq "ga4gh-infra-v0.1.0" -or $Tag -eq "v0.1.0") {
        throw "Refusing $Tag : that release is unsigned and contains known authentication flaws. Install a later tagged release."
    }
    $tmp = Join-Path $env:TEMP ("ga4gh-infra-" + [guid]::NewGuid().ToString())
    New-Item -ItemType Directory -Path $tmp | Out-Null

    Write-Step "Downloading $asset from $Tag"
    $zipPath = Join-Path $tmp $asset
    $sumPath = "$zipPath.sha256"
    Invoke-WebRequest -Uri $url -OutFile $zipPath
    try {
        Invoke-WebRequest -Uri "$url.sha256" -OutFile $sumPath
    } catch {
        throw "Release $Tag has no SHA-256 checksum asset; refusing unsigned install"
    }
    $expected = ((Get-Content $sumPath | Select-Object -First 1) -split '\s+')[0].ToLower()
    $actual = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
    if (-not $expected) { throw "Checksum file for $Tag is empty" }
    if ($expected -ne $actual) { throw "SHA-256 mismatch for $asset (expected $expected, got $actual)" }
    Expand-Archive -Path $zipPath -DestinationPath $tmp -Force

    New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
    $exeName = "ga4gh-infra-$Target.exe"
    Copy-Item -Path (Join-Path $tmp $exeName) -Destination (Join-Path $InstallDir "ga4gh-infra.exe") -Force
}

function Install-Config {
    $secretsDir = Join-Path $ConfigDir "secrets"
    New-Item -ItemType Directory -Path $secretsDir -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $ConfigDir "data") -Force | Out-Null

    $configPath = Join-Path $ConfigDir "all-in-one.toml"
    if (-not (Test-Path $configPath)) {
        Write-Step "Writing $configPath"
        $template = (Invoke-WebRequest -UseBasicParsing -Uri "$RawBase/config/all-in-one.africa.toml.example").Content
        # Without the byte order mark that Set-Content writes: a TOML file must not begin with one.
        [IO.File]::WriteAllText($configPath, $template.Replace("{{CONFIG_DIR}}", $ConfigDir.Replace("\", "/")))
    }

    $envPath = Join-Path $ConfigDir "env.ps1"
    if (-not (Test-Path $envPath)) {
        Write-Step "Writing $envPath with new secrets"
        $random = [Security.Cryptography.RandomNumberGenerator]::Create()
        $lines = @("# Secrets of this installation, made by install.ps1. Do not share.")
        foreach ($name in "BROKER_COOKIE_SECRET", "MOCK_IDP_CLIENT_SECRET", "REGISTRY_BOOTSTRAP_API_KEY",
            "ADS_DAC_API_KEY", "SERVICE_REGISTRY_REGISTRATION_KEY", "AGREEMENT_REGISTRATION_KEY") {
            $bytes = New-Object byte[] 32
            $random.GetBytes($bytes)
            $lines += "`$env:$name = '" + [BitConverter]::ToString($bytes).Replace("-", "").ToLower() + "'"
        }
        [IO.File]::WriteAllLines($envPath, [string[]]$lines)
    }
}

function Generate-Keys {
    Write-Step "Generating signing keys (when missing)"
    $binary = Join-Path $InstallDir "ga4gh-infra.exe"
    & $binary keygen --output-dir (Join-Path $ConfigDir "secrets")
    $mock = Join-Path $ConfigDir "secrets\mock_idp_rs256.pem"
    if (-not (Test-Path $mock)) { & $binary keygen --output $mock }
}

$tag = Get-ReleaseTag
$target = Get-RustTarget
Install-Binary -Tag $tag -Target $target
Install-Config
Generate-Keys

Write-Host @"

ga4gh-infra installed to $InstallDir\ga4gh-infra.exe
Configuration directory: $ConfigDir

Start it:
  . "$ConfigDir\env.ps1"
  & "$InstallDir\ga4gh-infra.exe" all-in-one --africa --config "$ConfigDir\all-in-one.toml"

Sign in:  http://localhost:8180/login   (this computer only)
A built-in demo identity provider signs everybody in as the same person. For real people,
name your own in all-in-one.toml: [[broker.upstream_idps]], and embedded_mock_idp = false.

"@
