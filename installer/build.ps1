$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "dist\vein.exe"
$outMsi = Join-Path $root "dist\vein-0.1.0-x64.msi"
$wxs = Join-Path $PSScriptRoot "vein.wxs"

if (-not (Test-Path $exe)) {
    throw "Missing $exe. Build vein.exe first."
}

& (Join-Path $PSScriptRoot "check-runtime.ps1")

$wix = Get-Command wix -ErrorAction SilentlyContinue
if (-not $wix) {
    Write-Output "WiX v6 CLI ('wix') not found on PATH. Install via: dotnet tool install --global wix"
    exit 0
}

wix build $wxs -o $outMsi
Write-Output "Built MSI: $outMsi"
