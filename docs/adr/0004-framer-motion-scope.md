# ADR-0004: Framer Motion for UI chrome only

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D4

## Context

v1 animated planets with Framer Motion. Positions were trapped in the DOM and the loops never stopped.

## Decision

The engine ticker is the only thing that animates planets. Framer Motion is limited to UI chrome.

## Alternatives considered

- Framer Motion everywhere: rejected because it blocks hit-testing and frame-rate tiers.

## Consequences

- Planet motion is deterministic and testable.
- There are two animation systems, so both must use the same motion tokens.
