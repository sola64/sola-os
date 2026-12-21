# Compile la barre des tâches de Sola (bar/) et la met là où tauri la prend (src-tauri/bin).
#   scripts/build-bar.ps1                  essais (rapide)
#   scripts/build-bar.ps1 -Profile release version publiée
param([ValidateSet("quick", "release")][string]$Profile = "quick")
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
Push-Location (Join-Path $root "bar")
try {
  cargo build --profile $Profile -p lucent-app
  if ($LASTEXITCODE -ne 0) { throw "La barre ne se compile pas." }
} finally { Pop-Location }
$bin = Join-Path $root "src-tauri/bin"
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item (Join-Path $root "bar/target/$Profile/sola-bar.exe") (Join-Path $bin "sola-bar-x86_64-pc-windows-msvc.exe") -Force
Write-Host "Barre prête ($Profile)."
