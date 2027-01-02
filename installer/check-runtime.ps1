$vcReg = "HKLM:\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64"
$hasDll = Test-Path "$env:SystemRoot\System32\vcruntime140.dll"
$installed = $false
if (Test-Path $vcReg) {
    $prop = Get-ItemProperty $vcReg -ErrorAction SilentlyContinue
    if ($prop.Installed -eq 1) { $installed = $true }
}
if ($installed -or $hasDll) {
    Write-Output "OK: VC++ x64 runtime available (reg=$installed, dll=$hasDll)"
    exit 0
}
Write-Error "Missing Microsoft Visual C++ 2015-2022 Redistributable (x64)."
exit 1
