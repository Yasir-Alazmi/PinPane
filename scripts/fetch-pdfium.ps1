param(
    [string]$Tag = "chromium/8125"
)

$ErrorActionPreference = "Stop"
$escapedTag = [Uri]::EscapeDataString($Tag)
$url = "https://github.com/bblanchon/pdfium-binaries/releases/download/$escapedTag/pdfium-win-x64.tgz"
$tmpTgz = Join-Path $env:TEMP "pdfium-win-x64.tgz"
$tmpDir = Join-Path $env:TEMP "pdfium-extract"

Invoke-WebRequest -Uri $url -OutFile $tmpTgz -UseBasicParsing
$found = (Get-FileHash $tmpTgz -Algorithm SHA256).Hash
if (-not (Select-String -Path (Join-Path $PSScriptRoot "pdfium.sha256") -Pattern "^$found  pdfium-win-x64\.tgz$" -Quiet)) {
    throw "pdfium-win-x64.tgz is not the PDFium we trust (SHA-256 $found). A new PDFium needs new lines in scripts/pdfium.sha256."
}
if (Test-Path $tmpDir) { Remove-Item $tmpDir -Recurse -Force }
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
tar -xzf $tmpTgz -C $tmpDir

$destDir = Join-Path $PSScriptRoot "..\src-tauri\resources"
New-Item -ItemType Directory -Force -Path $destDir | Out-Null
$destDll = Join-Path $destDir "pdfium.dll"
Copy-Item (Join-Path $tmpDir "bin\pdfium.dll") $destDll -Force

# For scripts/licenses.mjs.
$licenses = Join-Path $PSScriptRoot "..\target\pdfium-licenses"
New-Item -ItemType Directory -Force -Path $licenses | Out-Null
Copy-Item (Join-Path $tmpDir "LICENSE"), (Join-Path $tmpDir "licenses\*") $licenses -Force

$hash = (Get-FileHash $destDll -Algorithm SHA256).Hash
Write-Output "Staged $destDll (SHA-256: $hash)"
