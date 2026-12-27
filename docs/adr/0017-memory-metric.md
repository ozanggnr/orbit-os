# ADR-0017: Memory is measured as private working set

**Date**: 2026-12-16
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §1.7, D9; supersedes ADR-0009

## Context

The summed working set counts pages that the WebView2 processes share once per process. M6 measured 464 MB summed and 185.5 MB private in resting drift.

## Decision

The budget is the private working set of the whole process tree: at most 200 MB in resting drift and at most 250 MB while interacting. The summed working set is still reported.

## Alternatives considered

- Keep the summed working set: rejected, it counts shared memory several times.
- Measure the Rust process only: rejected, it is misleading.

## Consequences

- The number is closer to the memory the app actually costs.
- It excludes the app's share of shared pages, so it reads a little low.
