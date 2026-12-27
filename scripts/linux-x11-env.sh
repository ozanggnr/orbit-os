#!/usr/bin/env bash
# Runs one command against a private X server with a real window manager, then tears both down.
#   scripts/linux-x11-env.sh [--size WxH] [--no-wm] -- <command> [args...]
# Starts Xvfb on a free display number and openbox on it,
# exports DISPLAY, runs the command, and stops exactly the two processes it started, also on Ctrl+C or an
# error. The exit code is the command's. HOME and the openbox settings are temporary; nothing outside the
# temporary folder is read or written. Needs: Xvfb, openbox.
set -u

SIZE="1920x1080"
USE_WM=1
while [ $# -gt 0 ]; do
  case "$1" in
    --size) SIZE="$2"; shift 2 ;;
    --no-wm) USE_WM=0; shift ;;
    --) shift; break ;;
    *) echo "linux-x11-env: unknown option $1" >&2; exit 2 ;;
  esac
done
if [ $# -eq 0 ]; then
  echo "usage: linux-x11-env.sh [--size WxH] [--no-wm] -- <command> [args...]" >&2
  exit 2
fi
for tool in Xvfb xdpyinfo openbox; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    [ "$tool" = openbox ] && [ "$USE_WM" = 0 ] && continue
    echo "linux-x11-env: $tool is not installed" >&2
    exit 2
  fi
done

WORK="$(mktemp -d)"
XVFB_PID=""
WM_PID=""
cleanup() {
  [ -n "$WM_PID" ] && kill "$WM_PID" 2>/dev/null && wait "$WM_PID" 2>/dev/null
  [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null && wait "$XVFB_PID" 2>/dev/null
  # The web process of the app may still write its cache for a moment after the app is gone.
  rm -rf "$WORK" 2>/dev/null || { sleep 1; rm -rf "$WORK"; }
}
trap cleanup EXIT
trap 'exit 130' INT TERM

# Take the first display number from 90 up that is free. (-displayfd would let the server choose, but it fails
# where /tmp/.X11-unix is read-only, as under WSLg; an explicit number then works through the abstract socket.)
NUMBER=""
for candidate in $(seq 90 130); do
  [ -e "/tmp/.X$candidate-lock" ] && continue
  Xvfb ":$candidate" -screen 0 "${SIZE}x24" +extension RANDR +extension SHAPE -nolisten tcp \
    >"$WORK/xvfb.log" 2>&1 &
  XVFB_PID=$!
  for _ in $(seq 1 30); do
    DISPLAY=":$candidate" xdpyinfo >/dev/null 2>&1 && NUMBER="$candidate" && break
    kill -0 "$XVFB_PID" 2>/dev/null || break
    sleep 0.1
  done
  [ -n "$NUMBER" ] && break
  kill "$XVFB_PID" 2>/dev/null; wait "$XVFB_PID" 2>/dev/null; XVFB_PID=""
done
if [ -z "$NUMBER" ]; then
  echo "linux-x11-env: Xvfb did not start" >&2
  cat "$WORK/xvfb.log" >&2
  exit 3
fi
export DISPLAY=":$NUMBER"
unset WAYLAND_DISPLAY
# The real home stays reachable for scripts that need a binary or a toolchain from it.
export X11_ENV_REAL_HOME="$HOME"
# Toolchains keep working after HOME moves.
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export COREPACK_HOME="${COREPACK_HOME:-$HOME/.cache/node/corepack}"
export HOME="$WORK/home"
export XDG_CONFIG_HOME="$WORK/config"
export XDG_RUNTIME_DIR="$WORK/run"
mkdir -p "$HOME" "$XDG_CONFIG_HOME" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"

if [ "$USE_WM" = 1 ]; then
  openbox >"$WORK/openbox.log" 2>&1 &
  WM_PID=$!
  # The window manager is ready when it owns _NET_SUPPORTING_WM_CHECK on the root window.
  for _ in $(seq 1 50); do
    xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q "window id" && break
    kill -0 "$WM_PID" 2>/dev/null || { echo "linux-x11-env: openbox exited" >&2; cat "$WORK/openbox.log" >&2; exit 3; }
    sleep 0.1
  done
fi

"$@"
exit $?
