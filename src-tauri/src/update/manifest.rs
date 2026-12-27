//! The release manifest (`latest.json`, Tauri updater format) and the signature of the installer (M11, ADR-0033).
//! Pure: JSON text and bytes in, a decision out. The updater plugin does the same checks while it downloads; this
//! module repeats them on the exact bytes that are then installed, and is where they are tested.

use std::collections::HashMap;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use minisign_verify::{PublicKey, Signature};
use serde::Deserialize;

use super::policy::{evaluate_offer, is_allowed_download_url, Refusal};

/// The platform key of this build in `latest.json`.
pub const TARGET: &str = "windows-x86_64";

#[derive(Debug, Deserialize)]
struct RawManifest {
    version: String,
    notes: Option<String>,
    platforms: HashMap<String, RawPlatform>,
}

#[derive(Debug, Deserialize)]
struct RawPlatform {
    signature: String,
    url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub notes: Option<String>,
    pub url: String,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ManifestError {
    #[error("the manifest is not valid")]
    Invalid,
    #[error("the manifest has no build for this system")]
    NoBuildForTarget,
    #[error("the manifest points to a host that is not allowed")]
    HostNotAllowed,
    #[error("the manifest has no signature")]
    MissingSignature,
    #[error("the version is refused: {0:?}")]
    Refused(Refusal),
}

/// Reads a manifest and decides whether its build may be offered while `current` runs.
pub fn parse_offer(json: &str, current: &str, blocked: &[String]) -> Result<Offer, ManifestError> {
    let raw: RawManifest = serde_json::from_str(json).map_err(|_| ManifestError::Invalid)?;
    let version = evaluate_offer(current, &raw.version, blocked).map_err(ManifestError::Refused)?;
    let platform = raw
        .platforms
        .get(TARGET)
        .ok_or(ManifestError::NoBuildForTarget)?;
    if platform.signature.trim().is_empty() {
        return Err(ManifestError::MissingSignature);
    }
    if !is_allowed_download_url(&platform.url) {
        return Err(ManifestError::HostNotAllowed);
    }
    Ok(Offer {
        version: version.to_string(),
        notes: raw.notes,
        url: platform.url.clone(),
        signature: platform.signature.clone(),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    #[error("the public key is not valid")]
    BadPublicKey,
    #[error("the signature is not valid")]
    BadSignatureFormat,
    #[error("the signature does not match the download")]
    Mismatch,
}

/// Checks `bytes` against the minisign signature. `public_key` and `signature` are the base64 texts used in
/// `tauri.conf.json` and `latest.json`. Any failure refuses the update.
pub fn verify_payload(public_key: &str, signature: &str, bytes: &[u8]) -> Result<(), VerifyError> {
    let decode = |text: &str| -> Option<String> {
        let raw = STANDARD.decode(text.trim()).ok()?;
        String::from_utf8(raw).ok()
    };
    let key = decode(public_key)
        .and_then(|text| PublicKey::decode(&text).ok())
        .ok_or(VerifyError::BadPublicKey)?;
    let signature = decode(signature)
        .and_then(|text| Signature::decode(&text).ok())
        .ok_or(VerifyError::BadSignatureFormat)?;
    key.verify(bytes, &signature, false)
        .map_err(|_| VerifyError::Mismatch)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Throwaway keys made for these tests only; the private halves were never stored. `A` signed PAYLOAD,
    // `B` is a different key that also signed PAYLOAD.
    const PUBLIC_KEY_A: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEU3NEY3QUY2REMxQjA2MTkKUldRWkJodmM5bnBQNStiYzJybjl2QnI4SElSTEh0Uit1WWJpdXVKbHM1Q2d2dUhtR0pyUTJHMFIK";
    const SIGNATURE_BY_A: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRWkJodmM5bnBQNTgrcS9raTZaYkt3NTlIbjhoalpnRFBnOGs1WFFNQXVLZUNpT29uN1lvMWRMdTJoaGlCYXN6MkVzYnIvbUkzdW1CZnNRSjYxN2RoajdIUzRUVU1CdkEwPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MDUwNDk2CWZpbGU6cGF5bG9hZC5iaW4KWjhyb3lHKyswZlNPcVhJbXZ0RUoxOGl3bWtmMWw2dWorWVlYc3lJeUJMWld6TnZsYTY1ZE1oYVpqaTZyNXRYRFErZjRoQkV6dmZWVHJzR1Z2NVZWQnc9PQo=";
    const SIGNATURE_BY_B: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVRcmo0RnRhcDBkdW5LaDhLTGNhbGpkdnR0MGsrTHBaZ1lzWVVTRUdBQkkwd09JVnk5QVZQOTg0M2EydGtIbVZKSk1xSDNacCtjM0o3aHdnNUYzQmp3alhrbk1tVVEyVGdFPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MDUwNDg5CWZpbGU6cGF5bG9hZC5iaW4KdVE1bWNNNzVxZVBaM2NRNWhXU3NwaDl6ZFgvanBPQWVkcGx3U20yV25VMUZ0dUJZeFJCaWdvZkpUYUhMTUw5SGdCU1ZOaFdDUjFmQ3JoRllRb1VlQ1E9PQo=";
    const PAYLOAD: &[u8] = b"orbit-os-test-payload";

    fn manifest(version: &str, platform: &str, url: &str, signature: &str) -> String {
        serde_json::json!({
            "version": version,
            "notes": "Fixes",
            "pub_date": "2026-12-23T00:00:00Z",
            "platforms": { platform: { "signature": signature, "url": url } },
        })
        .to_string()
    }

    const URL: &str =
        "https://github.com/o/r/releases/download/v0.2.0/Orbit-OS_0.2.0_x64-setup.exe";

    #[test]
    fn a_good_manifest_gives_an_offer() {
        let json = manifest("0.2.0", TARGET, URL, SIGNATURE_BY_A);
        let offer = parse_offer(&json, "0.1.0", &[]).unwrap();
        assert_eq!((offer.version.as_str(), offer.url.as_str()), ("0.2.0", URL));
        assert_eq!(offer.notes.as_deref(), Some("Fixes"));
    }

    #[test]
    fn a_downgrade_in_the_manifest_is_refused() {
        let json = manifest("0.0.9", TARGET, URL, SIGNATURE_BY_A);
        assert_eq!(
            parse_offer(&json, "0.1.0", &[]),
            Err(ManifestError::Refused(Refusal::Downgrade))
        );
    }

    #[test]
    fn a_manifest_without_this_target_or_signature_is_refused() {
        let other = manifest("0.2.0", "linux-x86_64", URL, SIGNATURE_BY_A);
        assert_eq!(
            parse_offer(&other, "0.1.0", &[]),
            Err(ManifestError::NoBuildForTarget)
        );
        let unsigned = manifest("0.2.0", TARGET, URL, "  ");
        assert_eq!(
            parse_offer(&unsigned, "0.1.0", &[]),
            Err(ManifestError::MissingSignature)
        );
    }

    #[test]
    fn a_download_from_another_host_is_refused() {
        let json = manifest(
            "0.2.0",
            TARGET,
            "https://example.com/setup.exe",
            SIGNATURE_BY_A,
        );
        assert_eq!(
            parse_offer(&json, "0.1.0", &[]),
            Err(ManifestError::HostNotAllowed)
        );
        let plain = manifest(
            "0.2.0",
            TARGET,
            "http://github.com/o/r/setup.exe",
            SIGNATURE_BY_A,
        );
        assert_eq!(
            parse_offer(&plain, "0.1.0", &[]),
            Err(ManifestError::HostNotAllowed)
        );
    }

    #[test]
    fn broken_json_is_refused() {
        for bad in ["", "{", "[]", r#"{"version":"0.2.0"}"#] {
            assert_eq!(
                parse_offer(bad, "0.1.0", &[]),
                Err(ManifestError::Invalid),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_right_signature_verifies() {
        assert_eq!(
            verify_payload(PUBLIC_KEY_A, SIGNATURE_BY_A, PAYLOAD),
            Ok(())
        );
    }

    #[test]
    fn a_signature_by_another_key_is_refused() {
        assert_eq!(
            verify_payload(PUBLIC_KEY_A, SIGNATURE_BY_B, PAYLOAD),
            Err(VerifyError::Mismatch)
        );
    }

    #[test]
    fn a_changed_download_is_refused() {
        assert_eq!(
            verify_payload(PUBLIC_KEY_A, SIGNATURE_BY_A, b"orbit-os-test-payloaD"),
            Err(VerifyError::Mismatch)
        );
        assert_eq!(
            verify_payload(PUBLIC_KEY_A, SIGNATURE_BY_A, b""),
            Err(VerifyError::Mismatch)
        );
    }

    /// Run by hand against a freshly built installer:
    /// `ORBIT_TEST_INSTALLER=<path to setup.exe> cargo test --lib real_installer -- --ignored`.
    /// It reads the public key from `tauri.conf.json` and the signature from the `.sig` file next to the installer.
    #[test]
    #[ignore = "needs a built installer"]
    fn real_installer_verifies_with_the_built_in_key() {
        let path = std::env::var("ORBIT_TEST_INSTALLER").expect("ORBIT_TEST_INSTALLER is not set");
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let key = config["plugins"]["updater"]["pubkey"].as_str().unwrap();
        let signature = std::fs::read_to_string(format!("{path}.sig")).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(verify_payload(key, &signature, &bytes), Ok(()));
        let mut changed = bytes;
        changed[0] ^= 1;
        assert_eq!(
            verify_payload(key, &signature, &changed),
            Err(VerifyError::Mismatch)
        );
    }

    #[test]
    fn malformed_keys_and_signatures_are_refused() {
        assert_eq!(
            verify_payload("%%%", SIGNATURE_BY_A, PAYLOAD),
            Err(VerifyError::BadPublicKey)
        );
        assert_eq!(
            verify_payload("", SIGNATURE_BY_A, PAYLOAD),
            Err(VerifyError::BadPublicKey)
        );
        assert_eq!(
            verify_payload(PUBLIC_KEY_A, "not base64!", PAYLOAD),
            Err(VerifyError::BadSignatureFormat)
        );
        assert_eq!(
            verify_payload(PUBLIC_KEY_A, "", PAYLOAD),
            Err(VerifyError::BadSignatureFormat)
        );
    }
}
