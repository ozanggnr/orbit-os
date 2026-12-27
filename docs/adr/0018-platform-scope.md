# ADR-0018: Platform scope is Windows and Linux (macOS dropped)

**Date**: 2026-12-17
**Status**: accepted
**Deciders**: owner
**Source**: the project plan, M8

## Context

Orbit OS was originally planned for Windows first, macOS second, and Linux later. Maintaining a macOS port requires Apple hardware, notarization and signing infrastructure, and Cocoa/AppKit desktop-embedding work (`NSVisualEffectView`, login items, window levels) that the owner does not target.

## Decision

Orbit OS targets **Windows** (primary, M1-M11) and **Linux** (M12: X11/Wayland spike, port, AppImage and `.deb` packaging). **macOS is dropped.**

- `desktop_mac.rs` and any macOS-specific stubs are removed.
- `src-tauri/src/shell/desktop_linux.rs` and the non-Windows adapters in `src-tauri/src/platform/mod.rs` provide `Unsupported` stubs so the crate compiles and passes unit tests on Linux without implementing Linux desktop behavior yet.
- CI adds an `ubuntu-latest` job that installs the Tauri v2 Linux system libraries and runs `cargo check --locked`, `cargo clippy --all-targets -- -D warnings`, `cargo test --locked`, and the frontend lint, typecheck and unit tests.
- The post-launch milestone order becomes:
  - **M12**: Linux (spike, port, AppImage and `.deb` packaging)
  - **M13**: Mail (Gmail)
  - **M14**: Microsoft 365

## Alternatives considered

- Keep macOS as a distant future milestone: rejected; dead stubs and docs create maintenance drag without a real test machine.

## Consequences

- Cross-platform traits (`src-tauri/src/platform/mod.rs` and `src-tauri/src/shell/desktop_linux.rs`) stay clean and CI-checked on Linux from M8 onward.
- No macOS-specific code, entitlements, or notarization steps are maintained.
