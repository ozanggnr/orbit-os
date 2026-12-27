# ADR-0015: Launching programs

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §1.2, M7

## Context

Providers open apps and folders and start terminals. A launcher that accepts paths or arguments from the page would turn any script injection into code execution.

## Decision

The only launches are: the default handler for a listed app or folder, "reveal" in Explorer, `wt.exe -d <dir>`, and `wt.exe -d <dir> <claude.exe> --resume <id>`. The program and the argument shape are fixed. The frontend sends a planet id and an action id, nothing else.

Rules:

- Every path and id comes from the provider's own cached data. A folder must exist and be a directory. A session id must be a lowercase UUID.
- `wt.exe` is taken from `%LOCALAPPDATA%\Microsoft\WindowsApps`. `claude.exe` is taken from `%USERPROFILE%\.local\bin` or an absolute `PATH` entry, never a `.cmd` or `.bat` file.
- A value with `;`, `"` or a control character is refused, because Windows Terminal reads `;` as a command separator.
- Shells (`cmd`, PowerShell) stay refused as programs.
- `git` is the one program that is run for its output: `status --porcelain=v1 -z` with fixed arguments, a time limit, `--no-pager`, `core.fsmonitor`, `core.pager`, `diff.external`, and `core.hooksPath` switched off. Only a complete plain `.git` folder without `commondir` is checked, and one whose config names a filter, include, extension, file system monitor, partial clone, transport program, hooks path, pager, external diff, or alias is not. `GIT_DIR`, `GIT_COMMON_DIR` and `GIT_WORK_TREE` are set, so git discovers nothing, and fetching is switched off. **This protection is a denylist**: any new git setting that can execute commands needs a new denylist entry and a new hostile-repo fixture test in `src-tauri/src/providers/git.rs`.

## Platform

Windows-only: `ShellExecuteW`, `SHOpenFolderAndSelectItems`, `shell:AppsFolder`, `wt.exe`, `claude.exe` (in `src-tauri/src/platform/windows/`). The traits in `src-tauri/src/platform/mod.rs` are the contract. A Linux implementation must keep a fixed program (for example `xdg-open`, one chosen terminal emulator), pass each value as its own argument without a shell, validate folders and ids the same way, and refuse values that its terminal would read as options or separators.

## Alternatives considered

- Let the page send a path: rejected, it moves the security boundary into the web view.
- Start `claude` through `cmd /c`: rejected, it brings shell quoting back.

## Consequences

- A compromised page can only start what a listed planet already offers.
- Without Windows Terminal the terminal actions fail with a typed error.
- An npm-installed `claude.cmd` cannot be resumed from Orbit OS.
