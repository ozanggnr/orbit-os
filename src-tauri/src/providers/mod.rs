//! Provider contract and registry (the project plan §1.2). Calendar and tasks are stubs until M9.
//!
//! Nothing here knows Tauri, IPC commands or SQLite: `core` connects the registry to those. Files,
//! programs and the operating system are reached through `ctx` only; clippy enforces it.
#![cfg_attr(not(test), deny(clippy::disallowed_methods, clippy::disallowed_types))]

pub mod ctx;
pub mod manifest;
pub mod planet;
pub mod registry;
pub mod r#trait;

pub mod apps;
pub mod calendar;
pub mod catalog;
pub mod claude_sessions;
pub mod folders;
pub mod git;
pub mod oauth;
pub mod skills;
pub mod support;
pub mod tasks;

#[cfg(test)]
pub mod fake;

pub use catalog::{Catalog, ProviderFactory};
pub use ctx::validate::{check_paths, PathKind};
pub use ctx::{
    AccessRequest, Capability, Ctx, DirItem, FsAccess, FsPermission, Permissions, SessionId,
};
pub use manifest::{ProviderManifest, RefreshPolicy, Timeouts};
pub use planet::{
    ActionId, ActionOutcome, ActionSpec, Badge, IconRef, PlanetId, PlanetSpec, ProviderId, Urgency,
};
pub use r#trait::{
    ChangeSender, DegradedReason, Provider, ProviderError, ProviderStatus, WatchHandle,
};
pub use registry::{Observer, ProviderStatusEntry, Registry, RegistryError, SaveFailed};

#[cfg(test)]
mod boundary_tests {
    use std::fs;
    use std::path::Path;

    /// Clippy enforces the same; this also fails in a run without clippy.
    #[test]
    fn providers_reach_the_system_through_ctx_only() {
        const FORBIDDEN: [&str; 7] = [
            "std::fs",
            "tokio::fs",
            "std::process",
            "tokio::process",
            "std::net",
            "File::",
            "Command::",
        ];
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/providers");
        let mut checked = 0;
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            // `fake.rs` exists in test builds only.
            if !path.is_file() || path.ends_with("fake.rs") || path.ends_with("mod.rs") {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            let product = source.split("#[cfg(test)]").next().unwrap_or_default();
            for forbidden in FORBIDDEN {
                assert!(!product.contains(forbidden), "{path:?} uses {forbidden}");
            }
            checked += 1;
        }
        assert!(checked >= 10);
    }
}
