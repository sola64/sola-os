# Publie une nouvelle version de Sola OS (mises à jour automatiques).
#
# 1. Monte la version dans src-tauri/tauri.conf.json, src-tauri/Cargo.toml et package.json.
# 2. Lance :  powershell -ExecutionPolicy Bypass -File scripts/release.ps1 -Repo "sola64/sola-os" -Notes "Ce qui change"
# 3. Sur GitHub, crée une Release « v<version> » et dépose les 3 fichiers indiqués à la fin.
#
# La clé PRIVÉE de signature reste dans %USERPROFILE%\.tauri\sola-os.key (jamais dans le projet).

param(
  [Parameter(Mandatory = $true)][string]$Repo,
  [string]$Notes = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$key = Join-Path $env:USERPROFILE ".tauri\sola-os.key"
if (-not (Test-Path $key)) { throw "Clé de signature introuvable : $key" }
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content $key -Raw
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ""
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

# Version (lecture seule : l'adresse des mises à jour est déjà dans tauri.conf.json)
$conf = Get-Content "src-tauri/tauri.conf.json" -Raw -Encoding utf8 | ConvertFrom-Json

$version = $conf.version

# La barre des tâches (programme à part, dossier bar/) d'abord : elle est rangée dans l'installateur.
& "$PSScriptRoot/build-bar.ps1" -Profile release
npx tauri build --config '{\"bundle\":{\"createUpdaterArtifacts\":true}}'

$dir = "src-tauri/target/release/bundle/nsis"
$setup = Get-ChildItem $dir -Filter "*_x64-setup.exe" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
$sig = Get-Content "$($setup.FullName).sig" -Raw
$assetName = $setup.Name -replace ' ', '.'
$latest = [ordered]@{
  version   = $version
  notes     = $Notes
  pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
  platforms = @{ "windows-x86_64" = @{ signature = $sig.Trim(); url = "https://github.com/$Repo/releases/download/v$version/$assetName" } }
}
# UTF-8 SANS « BOM » (sinon Sola OS ne peut pas lire le fichier de mise à jour).
$json = $latest | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText((Join-Path (Resolve-Path $dir) "latest.json"), $json, (New-Object System.Text.UTF8Encoding($false)))

Write-Host ""
Write-Host "Version $version prête. Crée la Release v$version sur https://github.com/$Repo/releases/new et dépose :"
Write-Host "  - $($setup.FullName)  (GitHub le renommera $assetName)"
Write-Host "  - $($setup.FullName).sig"
Write-Host "  - $(Resolve-Path "$dir/latest.json")"
