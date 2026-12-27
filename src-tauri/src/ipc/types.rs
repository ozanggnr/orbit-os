//! Wire types that belong to the boundary itself. Domain types are exported from where they live.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::core::{Activation, CoreError, PlanetList};
use crate::providers::{ActionId, PlanetSpec, ProviderError, RegistryError};
use crate::store::orbit_apps::OrbitAppsInfo;
use crate::store::pins::PlanetPin;
use crate::store::StoreError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanetsSnapshot {
    pub planets: Vec<PlanetSpec>,
    pub pins: Vec<PlanetPin>,
    pub orbit_apps: OrbitAppsInfo,
}

impl From<PlanetList> for PlanetsSnapshot {
    fn from(list: PlanetList) -> Self {
        Self {
            planets: list.planets,
            pins: list.pins,
            orbit_apps: list.orbit_apps,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActivationResult {
    pub message: Option<String>,
    pub usage_recorded: bool,
}

impl From<&Activation> for ActivationResult {
    fn from(activation: &Activation) -> Self {
        Self {
            message: activation.message.clone(),
            usage_recorded: activation.usage_recorded,
        }
    }
}

/// One entry of the action menu of a planet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanetAction {
    pub id: ActionId,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum IpcErrorCode {
    InvalidInput,
    NotFound,
    PermissionDenied,
    NeedsAuth,
    ProviderFailed,
    Storage,
    Timeout,
    /// Google tasks cannot be changed: "Allow editing tasks" is off or Google did not grant it.
    NeedsScope,
    /// Too many changes at once, or Google asked to slow down.
    RateLimited,
}

/// The only error shape the frontend sees. The message is fixed per code, so internal details
/// (paths, SQL, provider errors) never cross the boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IpcError {
    pub code: IpcErrorCode,
    pub message: String,
}

impl From<IpcErrorCode> for IpcError {
    fn from(code: IpcErrorCode) -> Self {
        let message = match code {
            IpcErrorCode::InvalidInput => "That value is not valid.",
            IpcErrorCode::NotFound => "That item no longer exists.",
            IpcErrorCode::PermissionDenied => "This action is not allowed.",
            IpcErrorCode::NeedsAuth => "Sign in to use this.",
            IpcErrorCode::ProviderFailed => "The source of this item is not responding.",
            IpcErrorCode::Storage => "Orbit OS could not read or save its data.",
            IpcErrorCode::Timeout => "The source of this item took too long.",
            IpcErrorCode::NeedsScope => "Allow editing tasks in Settings > Connections.",
            IpcErrorCode::RateLimited => "Too many changes. Try again in a minute.",
        };
        Self {
            code,
            message: message.to_owned(),
        }
    }
}

impl From<CoreError> for IpcError {
    fn from(error: CoreError) -> Self {
        let code = match error {
            CoreError::Store(StoreError::Invalid(_)) => IpcErrorCode::InvalidInput,
            CoreError::Store(_) => IpcErrorCode::Storage,
            CoreError::Registry(RegistryError::NotFound) => IpcErrorCode::NotFound,
            CoreError::Registry(RegistryError::Provider(ProviderError::NeedsAuth)) => {
                IpcErrorCode::NeedsAuth
            }
            CoreError::Registry(RegistryError::Provider(ProviderError::PermissionDenied(_))) => {
                IpcErrorCode::PermissionDenied
            }
            CoreError::Registry(RegistryError::Provider(ProviderError::Timeout)) => {
                IpcErrorCode::Timeout
            }
            CoreError::Registry(RegistryError::Suspended) => IpcErrorCode::PermissionDenied,
            CoreError::Registry(_) => IpcErrorCode::ProviderFailed,
        };
        code.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_error_has_its_code() {
        use IpcErrorCode::*;
        let provider = |error: ProviderError| CoreError::Registry(error.into());
        let cases = [
            (CoreError::Store(StoreError::Invalid("x")), InvalidInput),
            (
                CoreError::Store(StoreError::Io(std::io::Error::other("x"))),
                Storage,
            ),
            (CoreError::Registry(RegistryError::NotFound), NotFound),
            (
                CoreError::Registry(RegistryError::Suspended),
                PermissionDenied,
            ),
            (provider(ProviderError::NeedsAuth), NeedsAuth),
            (
                provider(ProviderError::PermissionDenied(String::new())),
                PermissionDenied,
            ),
            (
                provider(ProviderError::Unavailable(String::new())),
                ProviderFailed,
            ),
            (
                provider(ProviderError::InvalidData(String::new())),
                ProviderFailed,
            ),
            (provider(ProviderError::Crashed), ProviderFailed),
            (provider(ProviderError::Timeout), Timeout),
        ];
        for (error, code) in cases {
            assert_eq!(IpcError::from(error).code, code);
        }
    }

    #[test]
    fn internal_details_do_not_reach_the_frontend() {
        let detail = "C:/Users/someone/private";
        let errors = [
            CoreError::Registry(ProviderError::Unavailable(detail.to_owned()).into()),
            CoreError::Registry(ProviderError::PermissionDenied(detail.to_owned()).into()),
            CoreError::Registry(RegistryError::InvalidManifest(detail.to_owned())),
            CoreError::Store(StoreError::Io(std::io::Error::other(detail))),
        ];
        for error in errors {
            let wire = serde_json::to_string(&IpcError::from(error)).unwrap();
            assert!(!wire.contains("private"), "{wire}");
        }
    }
}
