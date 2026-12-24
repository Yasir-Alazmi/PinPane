param(
    [Parameter(Mandatory = $false)]
    [ValidatePattern('^(\d+\.\d+\.\d+|patch|minor)$')]
    [string]$Bump = 'patch',

    [switch]$Push
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$tauriConf = Join-Path $root 'src-tauri/tauri.conf.json'
$cargoToml = Join-Path $root 'Cargo.toml'
$uiPkg = Join-Path $root 'src-ui/package.json'

$conf = Get-Content -Raw $tauriConf | ConvertFrom-Json
$parts = $conf.version.Split('.') | ForEach-Object { [int]$_ }

switch ($Bump) {
    'patch' { $nextVersion = "$($parts[0]).$($parts[1]).$($parts[2] + 1)" }
    'minor' { $nextVersion = "$($parts[0]).$($parts[1] + 1).0" }
    default { $nextVersion = $Bump }
}

$utf8NoBom = [System.Text.UTF8Encoding]::new($false)

$confJson = (Get-Content -Raw $tauriConf) -replace '("version"\s*:\s*")[^"]+(")', "`${1}$nextVersion`${2}"
[System.IO.File]::WriteAllText($tauriConf, $confJson, $utf8NoBom)

$cargoRaw = (Get-Content -Raw $cargoToml) -replace '(?m)^version\s*=\s*"[^"]+"', "version = `"$nextVersion`""
[System.IO.File]::WriteAllText($cargoToml, $cargoRaw, $utf8NoBom)

$pkgRaw = (Get-Content -Raw $uiPkg) -replace '("version"\s*:\s*")[^"]+(")', "`${1}$nextVersion`${2}"
[System.IO.File]::WriteAllText($uiPkg, $pkgRaw, $utf8NoBom)

# Cargo.lock records the workspace version, so --locked builds fail unless it moves too.
cargo update --workspace --manifest-path $cargoToml
if ($LASTEXITCODE -ne 0) { throw 'cargo update --workspace failed' }

Write-Output "Bumped PinPane version from $($conf.version) -> $nextVersion across workspace."

if ($Push) {
    Push-Location $root
    try {
        git add Cargo.toml Cargo.lock src-tauri/tauri.conf.json src-ui/package.json
        git commit -m "chore(release): v$nextVersion"
        git push origin main
    } finally {
        Pop-Location
    }
}
