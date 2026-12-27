<#
  Samples CPU and memory of one process tree (the app and its msedgewebview2 children) for one state.
  scripts/measure-idle.mjs starts the app, brings it into each state and calls this script.

  Output: one JSON object with the totals and one entry per process. "Private" is the private working
  set: memory that only this process uses. The summed working set counts shared pages once per process.

  Safety: reads only, except that -Circle moves the pointer.
#>
param(
  [Parameter(Mandatory)][int]$ProcessId,
  [int]$Seconds = 60,
  [int]$SettleSeconds = 8,
  [Parameter(Mandatory)][int]$Left,
  [Parameter(Mandatory)][int]$Top,
  [Parameter(Mandatory)][int]$Width,
  [Parameter(Mandatory)][int]$Height,
  # The pointer circles over the middle of the window. Without it the pointer must stay outside: it
  # would wake the orbit, so the sample is refused.
  [switch]$Circle
)

$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Native {
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
'@

[void][Native]::SetProcessDPIAware()

function Get-Tree([int]$rootId) {
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CommandLine
  $tree = @{ $rootId = 'app (Rust)' }
  do {
    $before = $tree.Count
    foreach ($p in $all) {
      if ($tree.ContainsKey([int]$p.ParentProcessId) -and -not $tree.ContainsKey([int]$p.ProcessId)) {
        $type = if ($p.CommandLine -match '--type=([\w-]+)') { $Matches[1] } else { 'browser' }
        if ($p.CommandLine -match '--utility-sub-type=([\w.]+)') { $type += ' ' + $Matches[1].Split('.')[0] }
        $tree[[int]$p.ProcessId] = $type
      }
    }
  } while ($tree.Count -ne $before)
  return $tree
}

function Get-Sample([hashtable]$tree) {
  $private = @{}
  Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess, WorkingSetPrivate |
    Where-Object { $tree.ContainsKey([int]$_.IDProcess) } |
    ForEach-Object { $private[[int]$_.IDProcess] = $_.WorkingSetPrivate }
  foreach ($id in $tree.Keys) {
    $proc = Get-Process -Id $id -ErrorAction SilentlyContinue
    if ($null -eq $proc) { continue }
    [pscustomobject]@{
      type = $tree[$id]
      cpuSeconds = $proc.TotalProcessorTime.TotalSeconds
      workingSetMB = [math]::Round($proc.WorkingSet64 / 1MB, 1)
      privateMB = [math]::Round($private[$id] / 1MB, 1)
    }
  }
}

function Wait-State([int]$forSeconds) {
  $end = (Get-Date).AddSeconds($forSeconds)
  while ((Get-Date) -lt $end) {
    if ($Circle) {
      $t = (Get-Date).Ticks / 1e7
      [void][Native]::SetCursorPos([int]($Left + $Width / 2 + [math]::Cos($t * 2) * 160), [int]($Top + $Height / 2 + [math]::Sin($t * 2) * 120))
      Start-Sleep -Milliseconds 16
    } else {
      $p = New-Object Native+POINT
      [void][Native]::GetCursorPos([ref]$p)
      if ($p.X -ge $Left -and $p.X -lt $Left + $Width -and $p.Y -ge $Top -and $p.Y -lt $Top + $Height) { throw 'pointer over the window' }
      Start-Sleep -Milliseconds 100
    }
  }
}

Wait-State $SettleSeconds
$tree = Get-Tree $ProcessId
$before = @(Get-Sample $tree)
$clock = [Diagnostics.Stopwatch]::StartNew()
Wait-State $Seconds
$after = @(Get-Sample $tree)
$wall = $clock.Elapsed.TotalSeconds
$cpu = ($after | Measure-Object cpuSeconds -Sum).Sum - ($before | Measure-Object cpuSeconds -Sum).Sum
[pscustomobject]@{
  cpuPercentOfOneCore = [math]::Round(100 * $cpu / $wall, 2)
  cpuPercentOfMachine = [math]::Round(100 * $cpu / $wall / [Environment]::ProcessorCount, 2)
  workingSetMB = [math]::Round(($after | Measure-Object workingSetMB -Sum).Sum, 1)
  privateMB = [math]::Round(($after | Measure-Object privateMB -Sum).Sum, 1)
  processes = @($after | Select-Object type, workingSetMB, privateMB)
} | ConvertTo-Json -Compress -Depth 3
