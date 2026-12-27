# ADR-0011: Owner-installed toolchain with a fail-fast check

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D11

## Context

The build needs Rust, the MSVC Build Tools, Node, pnpm and WebView2. A missing piece causes unclear build errors.

## Decision

The owner installs the toolchain. `scripts/check-prereqs.mjs` verifies it and prints install steps on failure.

## Alternatives considered

- Automated installation: rejected because it needs admin rights and changes the owner's machine.

## Consequences

- Failures are early and readable.
- Minimum versions must be kept current. M3 raises the Rust minimum to 1.95, which `specta-typescript` requires.
