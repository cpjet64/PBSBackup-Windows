param(
    [Parameter()][string]$AdkPath = "${env:ProgramFiles(x86)}\Windows Kits\10",
    [Parameter()][string]$OutputRoot = (Join-Path $PSScriptRoot "out"),
    [Parameter()][string]$BuildRoot = (Join-Path $OutputRoot "winpe-amd64"),
    [Parameter()][string]$PayloadRoot = (Join-Path $PSScriptRoot "payload"),
    [Parameter()][string]$DriverRoot = (Join-Path $PSScriptRoot "drivers"),
    [Parameter()][string]$ConfigPath = (Join-Path $PSScriptRoot "pbs-recovery.json"),
    [Parameter()][string]$UsbDriveLetter,
    [switch]$BuildIso = $true,
    [switch]$BuildUsb
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

function Write-Step {
    param([string]$Message)
    Write-Host "[winpe] $Message"
}

function Assert-Path {
    param(
        [Parameter(Mandatory = $true)][string]$Path,
        [Parameter(Mandatory = $true)][string]$Description
    )

    if (-not (Test-Path -LiteralPath $Path)) {
        throw "$Description not found: $Path"
    }
}

function Invoke-Tool {
    param(
        [Parameter(Mandatory = $true)][string]$Exe,
        [Parameter()][string[]]$Arguments = @()
    )

    Write-Step "Running $Exe $($Arguments -join ' ')"
    & $Exe @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Exe failed with exit code $LASTEXITCODE"
    }
}

function Get-AdkTool {
    param([Parameter(Mandatory = $true)][string]$Name)

    $candidateRoots = @(
        Join-Path $AdkPath "Assessment and Deployment Kit\Deployment Tools",
        Join-Path $AdkPath "Assessment and Deployment Kit\Windows Preinstallation Environment",
        $AdkPath
    )

    foreach ($root in $candidateRoots) {
        if (-not (Test-Path -LiteralPath $root)) {
            continue
        }

        $tool = Get-ChildItem -LiteralPath $root -Recurse -File -Filter $Name -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if ($null -ne $tool) {
            return $tool.FullName
        }
    }

    throw "Unable to locate $Name under $AdkPath"
}

function Initialize-Workspace {
    New-Item -ItemType Directory -Force -Path $OutputRoot | Out-Null
    New-Item -ItemType Directory -Force -Path $BuildRoot | Out-Null
}

function Copy-Payload {
    param(
        [Parameter(Mandatory = $true)][string]$MediaRoot
    )

    if (-not (Test-Path -LiteralPath $PayloadRoot)) {
        Write-Step "No payload directory found; skipping payload copy"
        return
    }

    $payloadTarget = Join-Path $MediaRoot "payload"
    New-Item -ItemType Directory -Force -Path $payloadTarget | Out-Null
    Copy-Item -Path (Join-Path $PayloadRoot "*") -Destination $payloadTarget -Recurse -Force
}

function Copy-Drivers {
    param(
        [Parameter(Mandatory = $true)][string]$MediaRoot
    )

    if (-not (Test-Path -LiteralPath $DriverRoot)) {
        Write-Step "No driver directory found; skipping driver copy"
        return
    }

    $driverTarget = Join-Path $MediaRoot "drivers"
    New-Item -ItemType Directory -Force -Path $driverTarget | Out-Null
    Copy-Item -Path (Join-Path $DriverRoot "*") -Destination $driverTarget -Recurse -Force
}

function Write-RecoveryConfig {
    param(
        [Parameter(Mandatory = $true)][string]$MediaRoot
    )

    Assert-Path -Path $ConfigPath -Description "Recovery config"
    Copy-Item -LiteralPath $ConfigPath -Destination (Join-Path $MediaRoot "pbs-recovery.json") -Force
}

function New-IsoImage {
    param(
        [Parameter(Mandatory = $true)][string]$MediaRoot
    )

    $oscdimg = Get-AdkTool -Name "oscdimg.exe"
    $isoPath = Join-Path $OutputRoot "pbsbackup-winpe.iso"
    $bootData = "2#p0,e,b`"$MediaRoot\boot\etfsboot.com`"#pEF,e,b`"$MediaRoot\efi\microsoft\boot\efisys.bin`""
    Invoke-Tool -Exe $oscdimg -Arguments @(
        "-bootdata:$bootData",
        "-n",
        "-o",
        "-u2",
        $MediaRoot,
        $isoPath
    )
    return $isoPath
}

function New-UsbMedia {
    param(
        [Parameter(Mandatory = $true)][string]$MediaRoot
    )

    if ([string]::IsNullOrWhiteSpace($UsbDriveLetter)) {
        throw "UsbDriveLetter is required when -BuildUsb is set"
    }

    $makeWinPeMedia = Get-AdkTool -Name "MakeWinPEMedia.cmd"
    Invoke-Tool -Exe $makeWinPeMedia -Arguments @(
        "/UFD",
        $MediaRoot,
        $UsbDriveLetter
    )
}

function Write-Manifest {
    param(
        [Parameter(Mandatory = $true)][string]$MediaRoot,
        [Parameter()][string]$IsoPath
    )

    $manifest = [ordered]@{
        adkPath     = $AdkPath
        outputRoot  = $OutputRoot
        buildRoot   = $BuildRoot
        mediaRoot   = $MediaRoot
        payloadRoot = $PayloadRoot
        driverRoot  = $DriverRoot
        configPath  = $ConfigPath
        isoPath     = $IsoPath
        buildUsb    = [bool]$BuildUsb
        usbDrive    = $UsbDriveLetter
    }

    $manifestPath = Join-Path $OutputRoot "build-manifest.json"
    $manifest | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
}

Initialize-Workspace
Assert-Path -Path $AdkPath -Description "Windows ADK installation"

$copype = Get-AdkTool -Name "copype.cmd"
Write-Step "Creating WinPE staging tree in $BuildRoot"
Invoke-Tool -Exe $copype -Arguments @("amd64", $BuildRoot)

$MediaRoot = Join-Path $BuildRoot "media"

Copy-Payload -MediaRoot $MediaRoot
Copy-Drivers -MediaRoot $MediaRoot
Write-RecoveryConfig -MediaRoot $MediaRoot

$isoPath = $null
if ($BuildIso) {
    Write-Step "Building ISO"
    $isoPath = New-IsoImage -MediaRoot $MediaRoot
}

if ($BuildUsb) {
    Write-Step "Building USB media"
    New-UsbMedia -MediaRoot $MediaRoot
}

Write-Manifest -MediaRoot $MediaRoot -IsoPath $isoPath
Write-Step "Done"
if ($null -ne $isoPath) {
    Write-Host "[winpe] ISO: $isoPath"
}
