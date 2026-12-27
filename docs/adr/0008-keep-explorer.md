# ADR-0008: Do not replace explorer.exe

**Date**: 2026-12-15
**Status**: accepted
**Deciders**: owner
**Source**: the project plan §0, D8

## Context

"Replaces the desktop" could mean replacing the Windows shell process. A broken custom shell can lock users out of their machine.

## Decision

Explorer keeps running. Our window covers the desktop area and can optionally hide desktop icons.

## Alternatives considered

- Register as the Windows shell: rejected because of lockout risk and the loss of the taskbar and Start menu.

## Consequences

- The taskbar, Start menu and file dialogs keep working.
- Explorer's memory and CPU are outside our budget.
