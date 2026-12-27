#!/usr/bin/env bash
# Starts the release binary under a virtual X server twice and checks what can be checked without a desktop:
#   1. fresh data folder: the process stays alive and the shell reports "ready" (first-run screen).
#   2. first run marked as done: the orbit is drawn and, with ORBIT_DIAG=1, the renderer sends frame stats.
# Usage: scripts/linux-smoke.sh [path-to-orbit-os] [seconds]
# Needs xvfb-run, timeout and Node 22 (for node:sqlite). Never touches the real data folder, autostart file,
# Wayland socket, D-Bus session or keyring: HOME and XDG folders are temporary.
set -u

BIN="${1:-src-tauri/target/release/orbit-os}"
SECONDS_TO_RUN="${2:-15}"
DATA="$(mktemp -d)"
cleanup() {
  rm -rf "$DATA" 2>/dev/null || { sleep 1; rm -rf "$DATA"; }
}
trap cleanup EXIT

if [ ! -x "$BIN" ]; then
  echo "smoke: binary not found: $BIN" >&2
  exit 2
fi

export ORBIT_DIAG=1
export ORBIT_UPDATE_CHECK=off
export HOME="$DATA/home"
export XDG_CONFIG_HOME="$DATA/config"
export XDG_DATA_HOME="$DATA/share"
export XDG_CACHE_HOME="$DATA/cache"
export XDG_RUNTIME_DIR="$DATA/run"
mkdir -p "$HOME" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

# Isolate from any host/runner headless D-Bus or Wayland session so GTK/single-instance/portals
# cannot block waiting on a session bus without a matching DISPLAY.
unset DBUS_SESSION_BUS_ADDRESS
unset WAYLAND_DISPLAY
export NO_AT_BRIDGE=1

# Headless Xvfb has no GPU/DRI3; default to software GL and non-DMA-BUF WebKitGTK unless caller overrides.
export GDK_BACKEND="${GDK_BACKEND:-x11}"
export LIBGL_ALWAYS_SOFTWARE="${LIBGL_ALWAYS_SOFTWARE:-1}"
export WEBKIT_DISABLE_DMABUF_RENDERER="${WEBKIT_DISABLE_DMABUF_RENDERER:-1}"
export WEBKIT_DISABLE_COMPOSITING_MODE="${WEBKIT_DISABLE_COMPOSITING_MODE:-1}"

LOG="$DATA/logs/orbit.log"

redact_tail() {
  local file="$1"
  local label="$2"
  if [ ! -f "$file" ]; then
    echo "smoke: diag: $label not present"
    return
  fi
  echo "smoke: diag: last 40 lines of $label (redacted):"
  tail -n 40 "$file" | sed -E \
    -e "s|$DATA|<data-dir>|g" \
    -e 's|/home/[^/[:space:]:"'\'']+|<home>|g' \
    -e 's|/Users/[^/[:space:]:"'\'']+|<home>|g' \
    -e 's|/tmp/[^/[:space:]:"'\'']+|<tmp>|g' \
    -e '/title=|window=|token|secret|bearer|password/Id' \
    | sed 's/^/  | /'
}

run_once() {
  # $1 = marker file name for "still alive after the wait"
  # $2 = stdout file name under $DATA
  # $3 = log pattern to wait for (still enforces process liveness after it appears)
  local marker="$1"
  local out_file="$2"
  local expect_pattern="$3"
  local hard_limit=$((SECONDS_TO_RUN + 20))

  timeout -k 5 "$hard_limit" \
    xvfb-run -a --server-args="-screen 0 1920x1080x24" bash -c '
      bin="$0"
      data="$1"
      marker="$2"
      max_sec="$3"
      out_file="$4"
      pattern="$5"
      log_file="$data/logs/orbit.log"

      "$bin" --data-dir "$data" --window-mode floating >"$data/$out_file" 2>&1 &
      pid=$!

      # Poll up to max_sec for the expected log line, then hold briefly to confirm the process stays alive.
      ticks=$((max_sec * 4))
      seen=0
      hold=0
      i=0
      while [ "$i" -lt "$ticks" ]; do
        if ! kill -0 "$pid" 2>/dev/null; then
          break
        fi
        if [ "$seen" -eq 0 ] && [ -n "$pattern" ] && grep -q "$pattern" "$log_file" 2>/dev/null; then
          seen=1
          hold=8
        elif [ "$seen" -eq 1 ]; then
          hold=$((hold - 1))
          if [ "$hold" -le 0 ]; then
            break
          fi
        fi
        sleep 0.25
        i=$((i + 1))
      done

      if kill -0 "$pid" 2>/dev/null; then
        echo alive > "$data/$marker"
      fi
      kill "$pid" 2>/dev/null || true
      for _ in $(seq 1 20); do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.25
      done
      kill -9 "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    ' "$BIN" "$DATA" "$marker" "$SECONDS_TO_RUN" "$out_file" "$expect_pattern"
}

status=0
check() {
  if [ "$1" = "yes" ]; then echo "smoke: $2"; else echo "smoke: FAIL $3"; status=1; fi
}

run_once alive-1.txt stdout-1.txt " ready"
[ -f "$DATA/alive-1.txt" ] && alive=yes || alive=no
check "$alive" "first run: process stayed alive" "first run: process exited early"
grep -q " ready" "$LOG" 2>/dev/null && ready=yes || ready=no
check "$ready" "first run: shell reported ready" "first run: no ready line"

if ! timeout -k 5 15 node -e "
const { DatabaseSync } = require('node:sqlite');
const db = new DatabaseSync(process.argv[1]);
db.prepare(\"INSERT INTO settings (key, value_json) VALUES ('onboardingCompleted', 'true') ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json\").run();
db.close();
" "$DATA/orbit.db" 2>"$DATA/sqlite-err.txt"; then
  echo "smoke: FAIL could not mark the first run as done"
  status=1
fi

run_once alive-2.txt stdout-2.txt "frame stats"
[ -f "$DATA/alive-2.txt" ] && alive=yes || alive=no
check "$alive" "second run: process stayed alive" "second run: process exited early"
grep -q "frame stats" "$LOG" 2>/dev/null && frames=yes || frames=no
check "$frames" "second run: frame stats seen (orbit drawn)" "second run: no frame stats line"

grep -E "display backend|frame stats" "$LOG" 2>/dev/null | sed 's/^[^ ]* *//' | tail -2

if [ "$status" -ne 0 ]; then
  echo "smoke: diag: orbit.db=$( [ -f "$DATA/orbit.db" ] && echo present || echo missing ) orbit.log=$( [ -f "$LOG" ] && echo present || echo missing )"
  redact_tail "$LOG" "orbit.log"
  redact_tail "$DATA/stdout-1.txt" "stdout-1.txt"
  redact_tail "$DATA/stdout-2.txt" "stdout-2.txt"
  if [ -s "$DATA/sqlite-err.txt" ]; then
    redact_tail "$DATA/sqlite-err.txt" "sqlite-err.txt"
  fi
fi

exit "$status"
