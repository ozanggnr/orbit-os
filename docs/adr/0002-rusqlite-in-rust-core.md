# ADR-0002: SQLite through rusqlite in the Rust core

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D2

## Context

Settings, pins, usage and provider caches must persist. Exposing SQL to the webview would widen the attack surface and split the schema knowledge across two languages.

## Decision

The Rust core owns SQLite through `rusqlite` (bundled). Numbered SQL migrations run at startup, each in a transaction, and `PRAGMA user_version` tracks them. The frontend uses typed commands only.

## Alternatives considered

- `tauri-plugin-sql`: rejected because it puts SQL in the frontend.

## Consequences

- Types, validation and migrations live in one place.
- More Rust code, and a C compiler is needed at build time.
- A database from a newer app version is refused, not downgraded.
