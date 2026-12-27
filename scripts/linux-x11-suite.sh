#!/usr/bin/env bash
# The real app on a real X server with a real window manager (M12a-2).
#   pnpm test:linux-x11            (builds nothing; needs the release binary and the probe, see below)
#
# Needs: the release binary (pnpm tauri build --no-bundle, or cargo build --release), the probe
# (cargo build --release --example x11_probe), node 22 (node:sqlite), and Xvfb, openbox, xdotool, wmctrl, xterm,
# xrandr, xprop. Run it through scripts/linux-x11-env.sh; the pnpm script does that.
#
# Every program it starts is stopped again by its process id. Settings live in a temporary data folder, so the
# real settings of the machine are never read or changed. Nothing here registers autostart.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${ORBIT_BIN:-$ROOT/src-tauri/target/release/orbit-os}"
PROBE="${X11_PROBE:-$ROOT/src-tauri/target/release/examples/x11_probe}"
DATA="$(mktemp -d)"
PIDS=()
FAILS=0

cleanup() {
  for pid in "${PIDS[@]:-}"; do
    [ -n "$pid" ] && kill "$pid" 2>/dev/null && wait "$pid" 2>/dev/null
  done
  rm -rf "$DATA"
}
trap cleanup EXIT

pass() { echo "PASS  $1"; }
fail() { echo "FAIL  $1"; FAILS=$((FAILS + 1)); }
check() { # check "<what>" <command...>
  local what="$1"; shift
  if "$@" >/dev/null 2>&1; then pass "$what"; else fail "$what"; fi
}
wait_until() { # wait_until <seconds> <command...>
  local limit=$(( $1 * 10 )); shift
  for _ in $(seq 1 "$limit"); do
    "$@" >/dev/null 2>&1 && return 0
    sleep 0.1
  done
  return 1
}
field() { "$PROBE" describe "$1" 2>/dev/null | sed -n "s/^$2=//p"; }
has_field() { [ "$(field "$1" "$2")" = "$3" ]; }
area_of() { field "$1" area; }
workarea_height() { "$PROBE" workarea | sed -n 's/^workarea=[0-9-]*,[0-9-]*,[0-9]*,\([0-9]*\)$/\1/p'; }

seed_settings() { # seed_settings <dockVisibility>
  node --no-warnings -e '
    const { DatabaseSync } = require("node:sqlite");
    const db = new DatabaseSync(process.argv[1] + "/orbit.db");
    const rows = [["onboardingCompleted", "true"], ["islandEnabled", "true"], ["dockEnabled", "true"],
                  ["dockVisibility", JSON.stringify(process.argv[2])]];
    for (const [key, value] of rows) {
      db.prepare("INSERT INTO settings (key, value_json) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json").run(key, value);
    }
    db.close();
  ' "$DATA" "$1"
}

start_app() { # start_app [extra args...]; sets APP_PID
  ORBIT_UPDATE_CHECK=off "$BIN" --data-dir "$DATA" "$@" >"$DATA/out.txt" 2>&1 &
  APP_PID=$!
  PIDS+=("$APP_PID")
}
stop_app() {
  kill "$APP_PID" 2>/dev/null
  wait "$APP_PID" 2>/dev/null
  PIDS=("${PIDS[@]/$APP_PID}")
}
log_count() { local n; n="$(grep -c "$1" "$DATA/logs/orbit.log" 2>/dev/null)"; echo "${n:-0}"; }
island_mapped() { has_field island mapped true; }
dock_mapped() { has_field dock mapped true; }

for tool in "$BIN" "$PROBE"; do
  [ -x "$tool" ] || { echo "missing: $tool (build it first, see the header of this script)"; exit 2; }
done

echo "== first start creates the settings store"
start_app --window-mode floating
sleep 6
stop_app

echo "== always mode"
seed_settings always
start_app --window-mode floating
check "island window is mapped" wait_until 20 island_mapped
check "dock window is mapped" wait_until 20 dock_mapped
for window in island dock; do
  check "$window: utility window type" has_field "$window" type _NET_WM_WINDOW_TYPE_UTILITY
  check "$window: input hint is off" has_field "$window" focus false
  state="$(field "$window" state)"
  for flag in _NET_WM_STATE_ABOVE _NET_WM_STATE_SKIP_TASKBAR _NET_WM_STATE_SKIP_PAGER; do
    check "$window: $flag" test "${state#*"$flag"}" != "$state"
  done
done
IFS=, read -r ix iy iw ih <<<"$(area_of island)"
IFS=, read -r dx dy dw dh <<<"$(area_of dock)"
SCREEN_W=1920; SCREEN_H=1080
check "island sits at the top, centered ($ix,$iy ${iw}x${ih})" test "$iy" = 0 -a "$ix" = $(( (SCREEN_W - iw) / 2 ))
check "dock sits at the bottom, centered ($dx,$dy ${dw}x${dh})" test $(( dy + dh )) = "$SCREEN_H" -a "$dx" = $(( (SCREEN_W - dw) / 2 ))
check "dock reserves its strip with a strut" test "$(field dock strut)" != none
check "work area shrank for the strut" test "$(workarea_height)" -lt "$SCREEN_H"

xdotool mousemove 960 700
check "input shape is empty while the pointer is away" wait_until 5 has_field island shape empty
xdotool mousemove 960 6
check "input shape is whole while the pointer is over the island" wait_until 5 has_field island shape whole
xdotool mousemove 960 700
check "input shape goes empty again after the pointer leaves" wait_until 5 has_field island shape empty

xterm -T orbit-suite-victim -e sleep 120 &
VICTIM=$!
PIDS+=("$VICTIM")
check "test window appears" wait_until 10 has_field orbit-suite-victim mapped true
wmctrl -r orbit-suite-victim -b add,maximized_vert,maximized_horz
maximized_clear_of_dock() {
  IFS=, read -r _ vy _ vh <<<"$(area_of orbit-suite-victim)"
  [ "$vh" -gt 600 ] && [ $(( vy + vh )) -le $(( SCREEN_H - 68 )) ]
}
check "a maximized window stops above the dock strip" wait_until 10 maximized_clear_of_dock

echo "== CLI forwarding (a second process reaches the running one)"
second_before="$(log_count 'second launch')"
before="$(log_count 'island state')"
ORBIT_UPDATE_CHECK=off "$BIN" --data-dir "$DATA" --toggle-island >/dev/null 2>&1
island_reacted() { [ "$(log_count 'island state')" -gt "$before" ]; }
second_launch_seen() { [ "$(log_count 'second launch')" -gt "$second_before" ]; }
check "the second process reached the running app" wait_until 10 second_launch_seen
check "--toggle-island changes the island state" wait_until 10 island_reacted
before_overlay="$(log_count 'window state')"
ORBIT_UPDATE_CHECK=off "$BIN" --data-dir "$DATA" --toggle-overlay >/dev/null 2>&1
overlay_reacted() { [ "$(log_count 'window state')" -gt "$before_overlay" ]; }
check "--toggle-overlay changes the window state" wait_until 10 overlay_reacted

echo "== screen size change"
OUTPUT="$(xrandr | awk '/ connected/ { print $1; exit }')"
ORIGINAL_MODE="$(xrandr | awk '/ connected/ { getline; print $1; exit }')"
xrandr --newmode 1280x720_suite 74.25 1280 1390 1430 1650 720 725 730 750 +hsync +vsync
xrandr --addmode "$OUTPUT" 1280x720_suite
xrandr --output "$OUTPUT" --mode 1280x720_suite
island_moved() { IFS=, read -r x y _ _ <<<"$(area_of island)"; [ "$y" = 0 ] && [ "$x" -lt 800 ]; }
dock_moved() { IFS=, read -r _ y _ h <<<"$(area_of dock)"; [ $(( y + h )) = 720 ]; }
check "island moves to the middle of the smaller screen" wait_until 10 island_moved
check "dock moves to the bottom of the smaller screen" wait_until 10 dock_moved
xrandr --output "$OUTPUT" --mode "$ORIGINAL_MODE"
kill "$VICTIM" 2>/dev/null; wait "$VICTIM" 2>/dev/null
stop_app

echo "== smart mode gives the strip back"
seed_settings smart
start_app --window-mode floating
check "dock window is mapped" wait_until 20 dock_mapped
check "no strut in smart mode" has_field dock strut none
check "work area is the whole screen again" test "$(workarea_height)" -ge "$SCREEN_H"
stop_app

echo "== safe mode opens no overlay windows"
start_app --safe --window-mode floating
sleep 6
check "no island window in safe mode" test -z "$(field island mapped)"
check "no dock window in safe mode" test -z "$(field dock mapped)"
stop_app

if [ "$FAILS" -gt 0 ]; then
  echo "$FAILS check(s) failed; shell lines of the last app log:"
  grep -E "island state|dock state|desktop event|window state|second launch|WARN|ERROR" "$DATA/logs/orbit.log" 2>/dev/null | tail -20
  echo "$FAILS check(s) failed"
  exit 1
fi
echo "all checks passed"
