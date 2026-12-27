#!/usr/bin/env bash
# Starts the release binary under a virtual X server twice and checks what can be checked without a desktop:
#   1. fresh data folder: the process stays alive and the shell reports "ready" (first-run screen).
#   2. first run marked as done: the orbit is drawn and, with ORBIT_DIAG=1, the renderer sends frame stats.
# Usage: scripts/linux-smoke.sh [path-to-orbit-os] [seconds]
# Needs xvfb-run and Node 22 (for node:sqlite). Never touches the real data folder, autostart file or keyring:
# HOME and the data folder are temporary.
set -u

BIN="${1:-src-tauri/target/release/orbit-os}"
SECONDS_TO_RUN="${2:-10}"
DATA="$(mktemp -d)"
trap 'rm -rf "$DATA"' EXIT

if [ ! -x "$BIN" ]; then
  echo "smoke: binary not found: $BIN" >&2
  exit 2
fi

export ORBIT_DIAG=1
export ORBIT_UPDATE_CHECK=off
export HOME="$DATA/home"
mkdir -p "$HOME"

run_once() {
  # $1 = marker file name for "still alive after the wait"
  xvfb-run -a --server-args="-screen 0 1920x1080x24" bash -c '
    "$0" --data-dir "$1" --window-mode floating >"$1/stdout.txt" 2>&1 &
    pid=$!
    sleep "$3"
    if kill -0 "$pid" 2>/dev/null; then echo alive > "$1/$2"; fi
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
  ' "$BIN" "$DATA" "$1" "$SECONDS_TO_RUN"
}

status=0
check() {
  if [ "$1" = "yes" ]; then echo "smoke: $2"; else echo "smoke: FAIL $3"; status=1; fi
}

LOG="$DATA/logs/orbit.log"

run_once alive-1.txt
[ -f "$DATA/alive-1.txt" ] && alive=yes || alive=no
check "$alive" "first run: process stayed alive" "first run: process exited early"
grep -q " ready" "$LOG" 2>/dev/null && ready=yes || ready=no
check "$ready" "first run: shell reported ready" "first run: no ready line"

node -e "
const { DatabaseSync } = require('node:sqlite');
const db = new DatabaseSync(process.argv[1]);
db.prepare(\"INSERT INTO settings (key, value_json) VALUES ('onboardingCompleted', 'true') ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json\").run();
db.close();
" "$DATA/orbit.db" 2>/dev/null || { echo "smoke: FAIL could not mark the first run as done"; status=1; }

run_once alive-2.txt
[ -f "$DATA/alive-2.txt" ] && alive=yes || alive=no
check "$alive" "second run: process stayed alive" "second run: process exited early"
grep -q "frame stats" "$LOG" 2>/dev/null && frames=yes || frames=no
check "$frames" "second run: frame stats seen (orbit drawn)" "second run: no frame stats line"

grep -E "display backend|frame stats" "$LOG" 2>/dev/null | sed 's/^[^ ]* *//' | tail -2
exit "$status"
