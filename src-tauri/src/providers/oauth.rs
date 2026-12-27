//! OAuth PKCE desktop flow lives in `crate::google` (M9, ADR-0027) so loopback socket handling
//! stays cleanly outside `src/providers/` while outbound HTTPS and URL opens run through `Ctx`.

pub use crate::google::{google_permissions, GOOGLE_ALLOWED_HOSTS};
