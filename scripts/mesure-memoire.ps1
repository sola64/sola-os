# Mesure de la mémoire et du processeur de Sola OS dans la durée (fuite de mémoire ?).
# Toutes les 10 minutes pendant 6 heures, écrit une ligne dans mesures\memoire-<date>.csv :
# heure, temps depuis le lancement de Sola OS, mémoire privée totale (Sola + WebView2), processeur.
#
#   powershell -ExecutionPolicy Bypass -File scripts\mesure-memoire.ps1 [-Minutes 360] [-Intervalle 10]

param([int]$Minutes = 360, [int]$Intervalle = 10)

$root = Split-Path $PSScriptRoot -Parent
$dir = Join-Path $root "mesures"
New-Item -ItemType Directory -Force $dir | Out-Null
$csv = Join-Path $dir ("memoire-{0}.csv" -f (Get-Date -Format "yyyyMMdd-HHmm"))
"heure;minutes_depuis_lancement;memoire_mo;processeur_pct;processus;pid_sola" | Set-Content $csv -Encoding utf8

function Get-SolaTree {
  $sola = Get-Process sola-os -ErrorAction SilentlyContinue | Select-Object -First 1
  if (-not $sola) { return $null }
  $all = Get-CimInstance Win32_Process
  $ids = @($sola.Id)
  $changed = $true
  while ($changed) {
    $changed = $false
    foreach ($p in $all) {
      if ($ids -contains $p.ParentProcessId -and -not ($ids -contains $p.ProcessId)) { $ids += $p.ProcessId; $changed = $true }
    }
  }
  [pscustomobject]@{ Sola = $sola; Ids = $ids }
}

$fin = (Get-Date).AddMinutes($Minutes)
while ((Get-Date) -lt $fin) {
  $t = Get-SolaTree
  if ($t) {
    $p1 = Get-Process -Id $t.Ids -ErrorAction SilentlyContinue
    $cpu1 = ($p1 | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum
    Start-Sleep -Seconds 10
    $p2 = Get-Process -Id $t.Ids -ErrorAction SilentlyContinue
    $cpu2 = ($p2 | ForEach-Object { $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum
    $mem = [math]::Round((($p2 | Measure-Object PrivateMemorySize64 -Sum).Sum) / 1MB, 0)
    $pct = [math]::Round(($cpu2 - $cpu1) / 10000 / [Environment]::ProcessorCount * 100, 2)
    $age = [math]::Round(((Get-Date) - $t.Sola.StartTime).TotalMinutes, 0)
    "{0};{1};{2};{3};{4};{5}" -f (Get-Date -Format "HH:mm"), $age, $mem, ($pct -replace ',', '.'), $p2.Count, $t.Sola.Id | Add-Content $csv -Encoding utf8
  } else {
    "{0};;;;0;" -f (Get-Date -Format "HH:mm") | Add-Content $csv -Encoding utf8
  }
  Start-Sleep -Seconds ($Intervalle * 60 - 10)
}
"Mesure terminée : $csv"
