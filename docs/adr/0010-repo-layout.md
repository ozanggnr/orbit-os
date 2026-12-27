# ADR-0010: v1 in legacy/v1, v2 at the repo root

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D10

## Context

v2 is close to a rewrite, but v1 remains useful as a visual and API reference.

## Decision

v1 lives in `legacy/v1/`, read-only, and is excluded from all v2 tooling. The owner runs every git command, including branch `v2` and tag `v1-final`. The public repository does not carry `legacy/v1/`; it is available in the `v1-final` tag.

## Alternatives considered

- A new repository: rejected because history and reference would be split.
- Delete v1: rejected because the reference is still needed.

## Consequences

- v2 tooling never touches v1 code.
- The repository carries dead code until v1 is removed.
