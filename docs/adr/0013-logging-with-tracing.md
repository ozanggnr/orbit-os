# ADR-0013: Log with tracing to a daily file

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §1.5, M6; open question of M3

## Context

A shell that starts at sign-in has no console. If it starts in safe mode or not at all, the owner needs to see why. Log files can leak private data.

## Decision

The Rust core logs with `tracing` to `<app data dir>/logs/orbit.<date>.log`, one file per day, and keeps 7 files. Our own crate logs from INFO, all others from WARN. Log lines contain states, reasons, numbers and error texts, but no secrets, no file contents, no window titles and no arguments that were not understood (only their number). Panics are logged with their location, not with their message.

## Alternatives considered

- `tauri-plugin-log`: another plugin with its own permissions, and it lets the webview write to the log.
- The non-blocking writer of `tracing-appender`: loses the last lines when the process is killed, which are the ones that explain a crash loop.

## Consequences

- The log opens before everything that can fail. If it cannot be opened, the app starts without one.
- Writes block for a moment. At INFO there are a few lines per user action, so this does not matter.
- Error texts of the operating system can contain a path below the user's profile.
- The file name uses the UTC date.
