<#
  A long-lived helper for scripts/sample-cpu.mjs. Reads one command per line from stdin and answers with one
  JSON line. Reads only. It never reports a command line, a window title or a path: only a process id, the kind
  of process ("app", "browser", "renderer", "gpu-process", "utility", ...) and the CPU time it has used.

    tree <rootPid>          -> [{ "id": 12, "kind": "renderer" }, ...]  the process tree of the app
    cpu <id>,<id>,...       -> [{ "id": 12, "ms": 3456.7 }, ...]       total processor time per process
#>
$ErrorActionPreference = 'Stop'

function Get-Tree([int]$rootId) {
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, CommandLine
  $tree = @{ $rootId = 'app' }
  do {
    $before = $tree.Count
    foreach ($p in $all) {
      if ($tree.Contains([int]$p.ParentProcessId) -and -not $tree.Contains([int]$p.ProcessId)) {
        $kind = if ($p.CommandLine -match '--type=([\w-]+)') { $Matches[1] } else { 'browser' }
        if ($p.CommandLine -match '--utility-sub-type=([\w.]+)') { $kind += ' ' + $Matches[1].Split('.')[0] }
        $tree[[int]$p.ProcessId] = $kind
      }
    }
  } while ($tree.Count -ne $before)
  return $tree
}

while (($line = [Console]::In.ReadLine()) -ne $null) {
  $word, $rest = $line.Trim() -split ' ', 2
  try {
    if ($word -eq 'tree') {
      $tree = Get-Tree ([int]$rest)
      $items = @($tree.Keys | ForEach-Object { @{ id = [int]$_; kind = $tree[$_] } })
      ConvertTo-Json -InputObject $items -Compress
    } elseif ($word -eq 'cpu') {
      $items = @($rest -split ',' | ForEach-Object {
        $p = Get-Process -Id ([int]$_) -ErrorAction SilentlyContinue
        if ($p) { @{ id = [int]$_; ms = [math]::Round($p.TotalProcessorTime.TotalMilliseconds, 1) } }
      })
      ConvertTo-Json -InputObject $items -Compress
    } else {
      '[]'
    }
  } catch {
    '[]'
  }
}
