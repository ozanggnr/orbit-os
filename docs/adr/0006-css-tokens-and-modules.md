# ADR-0006: Typed tokens and CSS Modules instead of Tailwind

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D6

## Context

v1 had design tokens but bypassed them with inline styles and utilities, so spacing and color drifted.

## Decision

We drop Tailwind. Typed tokens compile to CSS variables, and components use CSS Modules on an 8pt grid.

## Alternatives considered

- Keep Tailwind 4: rejected because arbitrary values make the grid hard to enforce.

## Consequences

- Lint can enforce the grid, and themes become possible.
- We lose the speed of utility classes.
