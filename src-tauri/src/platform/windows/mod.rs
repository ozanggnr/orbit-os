//! Windows adapters. The unsafe code is in `com`; everything public here is safe to call.

mod apps;
mod com;
pub mod controls;
pub mod media;
pub mod stats;
pub mod system;
mod terminal;
pub mod timezone;
pub mod toast;

pub use apps::{Apps, Explorer};
pub use terminal::WindowsTerminal;
