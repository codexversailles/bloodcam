$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$wxs = Join-Path $PSScriptRoot "vein.wxs"
$exe = Join-Path $root "dist\vein.exe"

if (-not (Test-Path $wxs)) { throw "Missing $wxs" }
[xml]$doc = Get-Content $wxs
if (-not $doc.Wix.Package) { throw "Invalid WiX package manifest" }
if (-not (Test-Path $exe)) { throw "Missing $exe" }

& (Join-Path $PSScriptRoot "check-runtime.ps1")
Write-Output "OK: installer scaffold valid (vein.wxs + vein.exe + VC++ runtime)"
