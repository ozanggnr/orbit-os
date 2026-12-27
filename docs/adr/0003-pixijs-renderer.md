# ADR-0003: PixiJS v8 as the orbit renderer

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D3

## Context

The orbit must draw up to 200 planets at 60fps. The scene is two-dimensional.

## Decision

We render the engine's `Scene` with PixiJS v8. Depth is faked with scale and blur layers.

## Alternatives considered

- Three.js: rejected because a 2D scene does not need a 3D engine.
- DOM with CSS transforms (v1): rejected because positions are not readable and animation cost grows per node.

## Consequences

- The renderer is replaceable, because the engine does not know it.
- There is no real 3D depth.
- The canvas needs a DOM mirror for screen readers.
