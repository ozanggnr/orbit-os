//! The capability object. It is the only door from a provider to files, programs and the operating
//! system: `clippy.toml` refuses the direct calls everywhere else under `providers/`.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

pub mod http;
pub mod links;
mod ops;
pub mod permissions;
pub mod validate;

pub use http::{
    validate_allowlisted_https_url, HttpMethod, HttpRequest, HttpResponse, MAX_HTTP_BODY_BYTES,
};
pub use links::{
    HostRule, CONSOLE_HOSTS, MEETING_LINK_HOSTS, OAUTH_BROWSER_HOSTS, TASKS_LINK_HOSTS,
};
pub use ops::{DirItem, Excerpt, FileInfo, RunOutput, SessionId};
pub use permissions::{AccessRequest, Capability, Ctx, FsAccess, FsPermission, Permissions};
