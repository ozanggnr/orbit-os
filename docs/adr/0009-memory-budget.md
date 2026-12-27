# ADR-0009: Memory budget of 200MB over the process tree

**Date**: 2026-12-15
**Status**: superseded by ADR-0017
**Deciders**: owner
**Source**: the project plan §0, D9

## Context

WebView2 runs several child processes. Measuring only the main process would hide most of the cost.

## Decision

The budget is under 200MB of working set, summed over the app and all WebView2 children after 10 minutes in Resting drift.

## Alternatives considered

- Measure the Rust process only: rejected because it is misleading.

## Consequences

- The number matches what the user sees.
- The WebView2 baseline (commonly 80-150MB) leaves little room. If M10 misses the target, we renegotiate the number and do not cut features.
