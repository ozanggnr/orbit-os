# ADR-0016: Providers reach the system only through Ctx

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §1.2 and §1.8, M7

## Context

Until M7 a provider had to remember to ask `Ctx` before it used the file system. A forgotten call was invisible.

## Decision

`Ctx` performs the access itself (`src-tauri/src/providers/ctx/`). Clippy `disallowed-methods` and `disallowed-types` (`src-tauri/clippy.toml`) forbid direct file, process and socket use in `providers/`, and only the `ctx` module allows them. A test also scans the provider sources.

The Claude sessions provider has the access level "excerpt": at most 64 KiB from the start and 64 KiB from the end of a file, declared in its manifest. It decodes only `type`, `cwd`, `relocatedCwd`, `customTitle`, `aiTitle` and `summary`.

The clipboard is written from Rust. The page has no clipboard permission.

## Alternatives considered

- A header-only read: rejected. Titles are written near the end of a session file, and real files have no `summary` entry at the start.
- A crate-wide lint: rejected. The store, the logger and the shell use the file system for good reasons; the lint is allowed in `Cargo.toml` and denied in `providers/mod.rs`.

## Consequences

- A new provider cannot bypass the permission check by accident.
- Message text passes through memory inside the excerpt. It is never decoded into a field, logged or stored; a sentinel test enforces this.
- This is a guard against mistakes. Providers are compiled in, so it is not a sandbox.
