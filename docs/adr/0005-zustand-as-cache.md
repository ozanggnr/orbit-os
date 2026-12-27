# ADR-0005: SQLite is the source of truth, Zustand is a cache

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D5

## Context

State lives on both sides of the IPC boundary. Two writable copies would drift apart.

## Decision

SQLite, through Rust, is the source of truth. Zustand holds UI state and a read-through cache of what the commands return.

## Alternatives considered

- Persisting Zustand stores in the webview: rejected because it creates a second source of truth.

## Consequences

- State survives a webview reload.
- Every persisted change is an asynchronous IPC call that can fail, and the UI must handle that.
