<#
  Release memory and CPU measurement for the whole Orbit OS process tree (ADR-0030).

  Two roles in one file:

  1. Entry point (no -ProcessId): runs scripts/measure-release.mjs, which launches a release exe with a fresh
     --data-dir, seeds the favorites, opens the five island tabs, pins the window, parks the pointer, waits for
     the settle time and calls this script in role 2. Example:

       powershell -File scripts\measure-release.ps1 -Exe src-tauri\target\release\orbit-os.exe -Favorites 12 -Dock on -Runs 3

  2. Sampler (with -ProcessId): every -IntervalSeconds it records, per process type, the private working set and
     the CPU of one process tree, plus the totals, the state of the app that is visible from outside (windows
     covered or not, pointer parked or moved, the island and dock state and memory level from the log) and writes
     a CSV with one row per sample and a summary with the median, minimum and maximum over the last 90 seconds.

  Safety: the sampler only reads. It never moves the pointer. A run whose pointer moved is marked invalid and the
  entry point repeats it. Nothing here logs titles or content: the log lines that it reads carry only states.
  PID-reuse guard (FIX-2): Get-Tree includes only descendants created at or after the root's CreationDate
  (with a 2 s clock-skew tolerance), so recycled Windows PIDs cannot pull unrelated WebView2 trees into the
  sample. Runs whose process tree exceeds MaxExpectedProcesses (default 14) or MaxExpectedRenderers (default 6)
  are flagged invalid (`unexpectedProcessTree = true`) so the caller discards and retries them. Run `-SelfTest`
  to verify the tree filter and guard without launching Orbit OS.
#>
param(
  # Role 1 (entry point)
  [string]$Exe = '',
  [int]$Favorites = 12,
  [ValidateSet('on', 'off')][string]$Dock = 'on',
  [string]$WindowSize = '',
  [ValidateSet('on', 'off')][string]$MainTrim = 'on',
  [string]$Park = '',
  [int]$Runs = 1,
  [int]$SettleSeconds = 60,
  [string]$OutDir = '',
  [string]$Label = '',
  [switch]$SelfTest,
  # Role 2 (sampler)
  [int]$ProcessId = 0,
  [int]$Samples = 36,
  [int]$IntervalSeconds = 5,
  [string]$Csv = '',
  [string]$LogDirectory = '',
  [int]$ParkX = -1,
  [int]$ParkY = -1,
  [int]$SummarySeconds = 90,
  [int]$MaxExpectedProcesses = 14,
  [int]$MaxExpectedRenderers = 6
)

$ErrorActionPreference = 'Stop'
# Decimal points in the CSV whatever the language of the machine.
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
$here = Split-Path -Parent $MyInvocation.MyCommand.Path

function Resolve-TreeFromList([int]$rootId, [object[]]$all) {
  $rootProc = $all | Where-Object { [int]$_.ProcessId -eq $rootId } | Select-Object -First 1
  $cutoff = if ($null -ne $rootProc -and $null -ne $rootProc.CreationDate) { $rootProc.CreationDate.AddSeconds(-2) } else { $null }
  $tree = @{ $rootId = 'app' }
  do {
    $before = $tree.Count
    foreach ($p in $all) {
      if ($tree.ContainsKey([int]$p.ParentProcessId) -and -not $tree.ContainsKey([int]$p.ProcessId)) {
        if ($null -ne $cutoff -and $null -ne $p.CreationDate -and $p.CreationDate -lt $cutoff) { continue }
        $type = if ($p.CommandLine -match '--type=([\w-]+)') { $Matches[1] } else { 'browser' }
        if ($type -eq 'gpu-process') { $type = 'gpu' }
        if ($type -eq 'crashpad-handler') { $type = 'crashpad' }
        if ($p.CommandLine -match '--utility-sub-type=([\w.]+)') { $type = 'utility' }
        $tree[[int]$p.ProcessId] = $type
      }
    }
  } while ($tree.Count -ne $before)
  return $tree
}

function Test-TreeWithinBounds([hashtable]$tree, [int]$maxProcs, [int]$maxRenderers) {
  $renderers = @($tree.Values | Where-Object { $_ -eq 'renderer' }).Count
  return ($tree.Count -le $maxProcs) -and ($renderers -le $maxRenderers)
}

if ($SelfTest) {
  $t0 = [datetime]'2026-12-26T12:00:00Z'
  $sample = @(
    [pscustomobject]@{ ProcessId = 100; ParentProcessId = 1; CreationDate = $t0; CommandLine = 'orbit-os.exe' },
    [pscustomobject]@{ ProcessId = 101; ParentProcessId = 100; CreationDate = $t0.AddSeconds(1); CommandLine = 'msedgewebview2.exe' },
    [pscustomobject]@{ ProcessId = 102; ParentProcessId = 101; CreationDate = $t0.AddSeconds(2); CommandLine = 'msedgewebview2.exe --type=gpu-process' },
    [pscustomobject]@{ ProcessId = 103; ParentProcessId = 101; CreationDate = $t0.AddSeconds(2); CommandLine = 'msedgewebview2.exe --type=renderer' },
    [pscustomobject]@{ ProcessId = 104; ParentProcessId = 100; CreationDate = $t0.AddSeconds(-1); CommandLine = 'msedgewebview2.exe --type=crashpad-handler' },
    # Recycled PID artifact: child started 10 minutes before root must be excluded.
    [pscustomobject]@{ ProcessId = 200; ParentProcessId = 100; CreationDate = $t0.AddMinutes(-10); CommandLine = 'msedgewebview2.exe' },
    [pscustomobject]@{ ProcessId = 201; ParentProcessId = 200; CreationDate = $t0.AddMinutes(-9); CommandLine = 'msedgewebview2.exe --type=renderer' }
  )
  $resolved = Resolve-TreeFromList 100 $sample
  if ($resolved.Count -ne 5 -or $resolved.ContainsKey(200) -or $resolved.ContainsKey(201)) {
    throw "SelfTest failed: PID-reuse filter kept stale descendants ($($resolved.Keys -join ','))"
  }
  if (-not (Test-TreeWithinBounds $resolved 14 6)) {
    throw 'SelfTest failed: valid tree flagged out of bounds'
  }
  $bloated = @{ 100 = 'app'; 101 = 'browser' }
  for ($k = 1; $k -le 7; $k += 1) { $bloated[300 + $k] = 'renderer' }
  if (Test-TreeWithinBounds $bloated 14 6) {
    throw 'SelfTest failed: bloated renderer tree was not flagged invalid'
  }
  Write-Output 'SELF_TEST_PASS'
  exit 0
}

if ($ProcessId -eq 0) {
  $node = Get-Command node -ErrorAction Stop
  $arguments = @((Join-Path $here 'measure-release.mjs'), '--favorites', $Favorites, '--dock', $Dock, '--runs', $Runs, '--settle', $SettleSeconds, '--samples', $Samples, '--interval', $IntervalSeconds)
  if ($Exe -ne '') { $arguments += @('--exe', $Exe) }
  $arguments += @('--main-trim', $MainTrim)
  if ($Park -ne '') { $arguments += @('--park', $Park) }
  if ($WindowSize -ne '') { $arguments += @('--window-size', $WindowSize) }
  if ($OutDir -ne '') { $arguments += @('--out', $OutDir) }
  if ($Label -ne '') { $arguments += @('--label', $Label) }
  & $node.Source @arguments
  exit $LASTEXITCODE
}

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  public class Info { public long Hwnd; public string Cls; public int X, Y, W, H; public bool Visible; }
  public static List<Info> Windows(HashSet<uint> pids) {
    var list = new List<Info>();
    EnumWindows((h, l) => {
      uint pid; GetWindowThreadProcessId(h, out pid);
      if (!pids.Contains(pid)) return true;
      var s = new StringBuilder(64); GetClassNameW(h, s, 64);
      RECT r; GetWindowRect(h, out r);
      list.Add(new Info { Hwnd = h.ToInt64(), Cls = s.ToString(), X = r.L, Y = r.T, W = r.R - r.L, H = r.B - r.T, Visible = IsWindowVisible(h) });
      return true;
    }, IntPtr.Zero);
    return list;
  }
  /** The process that owns the top-level window under the point. */
  public static uint OwnerAt(int x, int y) {
    IntPtr h = WindowFromPoint(new POINT { X = x, Y = y });
    if (h == IntPtr.Zero) return 0;
    IntPtr root = GetAncestor(h, 2);
    uint pid; GetWindowThreadProcessId(root == IntPtr.Zero ? h : root, out pid);
    return pid;
  }
}
'@
[void][Win]::SetProcessDPIAware()

function Get-Tree([int]$rootId) {
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CreationDate, CommandLine
  return Resolve-TreeFromList $rootId $all
}

function Get-Private([hashtable]$tree) {
  $private = @{}
  Get-CimInstance Win32_PerfRawData_PerfProc_Process -Property IDProcess, WorkingSetPrivate |
    Where-Object { $tree.ContainsKey([int]$_.IDProcess) } |
    ForEach-Object { $private[[int]$_.IDProcess] = [double]$_.WorkingSetPrivate }
  return $private
}

function Get-Median([double[]]$values) {
  if ($values.Count -eq 0) { return 0 }
  $sorted = @($values | Sort-Object)
  $mid = [int][math]::Floor($sorted.Count / 2)
  if ($sorted.Count % 2 -eq 1) { return $sorted[$mid] }
  return ($sorted[$mid - 1] + $sorted[$mid]) / 2
}

# Last state that the app wrote to its log. Only enumerations and booleans are logged, never titles.
function Get-LogState([string]$directory) {
  $state = [ordered]@{ islandState = ''; islandLow = ''; dockState = ''; dockLow = ''; mainLow = '' }
  if ($directory -eq '' -or -not (Test-Path $directory)) { return $state }
  $text = (Get-ChildItem $directory -File | ForEach-Object { Get-Content $_.FullName -Raw }) -join "`n"
  foreach ($pair in @(@('islandState', 'island state state=(\w+)'), @('islandLow', 'island webview memory level low=(\w+)'), @('dockState', 'dock state state=(\w+)'), @('dockLow', 'dock webview memory level low=(\w+)'), @('mainLow', 'main webview memory level low=(\w+)'))) {
    $found = [regex]::Matches($text, $pair[1])
    if ($found.Count -gt 0) { $state[$pair[0]] = $found[$found.Count - 1].Groups[1].Value }
  }
  return $state
}

$tree = Get-Tree $ProcessId
$cursor = New-Object Win+POINT
[void][Win]::GetCursorPos([ref]$cursor)
if ($ParkX -lt 0) { $ParkX = $cursor.X; $ParkY = $cursor.Y }

$rows = New-Object System.Collections.Generic.List[object]
$previous = @{}
$clock = [Diagnostics.Stopwatch]::StartNew()
$moved = $false
$maxTreeProcesses = 0
$maxRenderers = 0
$unexpectedProcessTree = $false
for ($i = 0; $i -lt $Samples; $i += 1) {
  $tick = [Diagnostics.Stopwatch]::StartNew()
  $tree = Get-Tree $ProcessId
  $rendererTotal = @($tree.Values | Where-Object { $_ -eq 'renderer' }).Count
  if ($tree.Count -gt $maxTreeProcesses) { $maxTreeProcesses = $tree.Count }
  if ($rendererTotal -gt $maxRenderers) { $maxRenderers = $rendererTotal }
  if (-not (Test-TreeWithinBounds $tree $MaxExpectedProcesses $MaxExpectedRenderers)) { $unexpectedProcessTree = $true }
  $pids = New-Object 'System.Collections.Generic.HashSet[uint32]'
  foreach ($id in $tree.Keys) { [void]$pids.Add([uint32]$id) }
  $private = Get-Private $tree
  $now = $clock.Elapsed.TotalSeconds
  [void][Win]::GetCursorPos([ref]$cursor)
  $pointerMoved = ($cursor.X -ne $ParkX) -or ($cursor.Y -ne $ParkY)
  if ($pointerMoved) { $moved = $true }
  $perType = @{}
  $cpuTotal = 0.0
  $privateTotal = 0.0
  $renderer = 0
  foreach ($id in ($tree.Keys | Sort-Object)) {
    $proc = Get-Process -Id $id -ErrorAction SilentlyContinue
    if ($null -eq $proc) { continue }
    $type = $tree[$id]
    if ($type -eq 'renderer') { $renderer += 1; $type = "renderer$renderer" }
    $cpu = $proc.TotalProcessorTime.TotalSeconds
    $cpuPercent = 0.0
    if ($previous.ContainsKey($id)) { $cpuPercent = 100 * ($cpu - $previous[$id].cpu) / ($now - $previous[$id].t) }
    $previous[$id] = @{ cpu = $cpu; t = $now }
    $mb = [math]::Round($private[$id] / 1MB, 1)
    if (-not $perType.ContainsKey($type)) { $perType[$type] = @{ mb = 0.0; cpu = 0.0 } }
    $perType[$type].mb += $mb
    $perType[$type].cpu += $cpuPercent
    $privateTotal += $mb
    $cpuTotal += $cpuPercent
  }
  # Windows of the app: is any of them covered by a window of another program?
  $windows = @([Win]::Windows($pids) | Where-Object { $_.Visible -and $_.Cls -eq 'Tauri Window' })
  $covered = 0
  foreach ($w in $windows) {
    $owner = [Win]::OwnerAt($w.X + [int]($w.W / 2), $w.Y + [int]($w.H / 2))
    if ($owner -ne 0 -and -not $pids.Contains([uint32]$owner)) { $covered += 1 }
  }
  $log = Get-LogState $LogDirectory
  $row = [ordered]@{
    sample = $i + 1; seconds = [math]::Round($now, 1); privateMB = [math]::Round($privateTotal, 1); cpuPercent = [math]::Round($cpuTotal, 2)
    gpuMB = 0.0; browserMB = 0.0; appMB = 0.0; utilityMB = 0.0; crashpadMB = 0.0; rendererMB = 0.0
    gpuCpu = 0.0; browserCpu = 0.0; appCpu = 0.0; utilityCpu = 0.0; crashpadCpu = 0.0; rendererCpu = 0.0
    windows = $windows.Count; covered = $covered; pointerMoved = [int]$pointerMoved
    islandState = $log.islandState; islandLow = $log.islandLow; dockState = $log.dockState; dockLow = $log.dockLow; mainLow = $log.mainLow
  }
  foreach ($type in $perType.Keys) {
    $group = if ($type -like 'renderer*') { 'renderer' } else { $type }
    if ($row.Contains("${group}MB")) {
      $row["${group}MB"] = [math]::Round($row["${group}MB"] + $perType[$type].mb, 1)
      $row["${group}Cpu"] = [math]::Round($row["${group}Cpu"] + $perType[$type].cpu, 2)
    }
  }
  $row['detail'] = (($perType.Keys | Sort-Object | ForEach-Object { '{0}={1}' -f $_, $perType[$_].mb }) -join ' ')
  $rows.Add([pscustomobject]$row)
  $wait = $IntervalSeconds - $tick.Elapsed.TotalSeconds
  if ($i -lt $Samples - 1 -and $wait -gt 0) { Start-Sleep -Milliseconds ([int]($wait * 1000)) }
}

if ($Csv -ne '') { $rows | Export-Csv -Path $Csv -NoTypeInformation -Encoding utf8 }

# The summary covers the last SummarySeconds. The first sample has no CPU (no previous reading).
$lastCount = [math]::Min($rows.Count, [int][math]::Ceiling($SummarySeconds / $IntervalSeconds))
$last = @($rows | Select-Object -Last $lastCount)
function Summarize([string]$name) {
  $values = [double[]]@($last | ForEach-Object { [double]$_.$name })
  [ordered]@{ median = [math]::Round((Get-Median $values), 1); min = [math]::Round(($values | Measure-Object -Minimum).Minimum, 1); max = [math]::Round(($values | Measure-Object -Maximum).Maximum, 1) }
}
$cpuValues = [double[]]@($rows | Select-Object -Skip 1 | ForEach-Object { [double]$_.cpuPercent })
$windowLength = 1
if ($cpuValues.Count -ge 6) { $windowLength = 6 }
$maxWindow = 0.0
for ($start = 0; $start + $windowLength -le $cpuValues.Count; $start += 1) {
  $mean = ($cpuValues[$start..($start + $windowLength - 1)] | Measure-Object -Average).Average
  if ($mean -gt $maxWindow) { $maxWindow = $mean }
}
# Every 5 s sample above 3% of one core, with the process group that spent most of it (never a name or title).
$spikes = @($rows | Select-Object -Skip 1 | Where-Object { [double]$_.cpuPercent -gt 3 } | ForEach-Object {
  $row = $_
  $groups = @('gpu', 'browser', 'app', 'utility', 'crashpad', 'renderer')
  $top = $groups | Sort-Object { -[double]$row."$($_)Cpu" } | Select-Object -First 1
  [ordered]@{ seconds = $row.seconds; cpu = $row.cpuPercent; top = $top; topCpu = $row."${top}Cpu" }
})
$summary = [ordered]@{
  samples = $rows.Count
  intervalSeconds = $IntervalSeconds
  summarySeconds = $SummarySeconds
  pointerMoved = $moved
  coveredSamples = @($rows | Where-Object { $_.covered -gt 0 }).Count
  maxTreeProcesses = $maxTreeProcesses
  maxRenderers = $maxRenderers
  unexpectedProcessTree = $unexpectedProcessTree
  private = Summarize 'privateMB'
  gpu = Summarize 'gpuMB'
  browser = Summarize 'browserMB'
  renderer = Summarize 'rendererMB'
  app = Summarize 'appMB'
  utility = Summarize 'utilityMB'
  crashpad = Summarize 'crashpadMB'
  cpuMedianPercentOfOneCore = [math]::Round((Get-Median $cpuValues), 2)
  cpuMaxPercentOfOneCore = [math]::Round(($cpuValues | Measure-Object -Maximum).Maximum, 2)
  cpuMax30sPercentOfOneCore = [math]::Round($maxWindow, 2)
  spikes = $spikes
  privateSeries = @($rows | ForEach-Object { $_.privateMB })
  cpuSeries = @($rows | ForEach-Object { $_.cpuPercent })
}
$summary | ConvertTo-Json -Compress -Depth 4
