//! Windows adapters. The unsafe code is in `com`; everything public here is safe to call.

mod apps;
mod com;
pub mod controls;
mod discovery;
pub mod media;
mod registry;
pub mod stats;
pub mod system;
mod system_sources;
mod terminal;
pub mod timezone;
pub mod toast;

pub use apps::{Apps, Explorer};
pub use terminal::WindowsTerminal;
