//! Persistent Ed25519 device identity for authenticated LAN and relay connections.

use base64::{Engine, engine::general_purpose::STANDARD};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;

const DEVICE_AUTH_TRANSCRIPT_PREFIX: &str = "paseo-device-auth/1";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDeviceKey {
    v: u8,
    alg: String,
    pkcs8_b64: String,
}

pub struct DeviceIdentity {
    keypair: Ed25519KeyPair,
    public_key_b64: String,
    label: String,
}

static DEVICE_IDENTITY: OnceLock<DeviceIdentity> = OnceLock::new();

impl DeviceIdentity {
    pub fn global() -> &'static Self {
        DEVICE_IDENTITY.get_or_init(Self::load_or_create)
    }

    pub fn public_key_b64(&self) -> &str {
        &self.public_key_b64
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    /// Signs a daemon `hello.challenge` transcript with this device's Ed25519 key.
    pub fn sign_challenge(
        &self,
        server_id: &str,
        daemon_public_key_b64: &str,
        nonce: &str,
    ) -> String {
        let transcript = format!(
            "{DEVICE_AUTH_TRANSCRIPT_PREFIX}\0{server_id}\0{daemon_public_key_b64}\0{nonce}"
        );
        let sig = self.keypair.sign(transcript.as_bytes());
        STANDARD.encode(sig.as_ref())
    }

    fn key_path() -> Option<PathBuf> {
        if cfg!(test) {
            return None;
        }
        crate::config::AppConfig::config_path_opt()?
            .parent()
            .map(|dir| dir.join("device-key.json"))
    }

    fn load_or_create() -> Self {
        let label = default_device_label();
        if let Some(path) = Self::key_path()
            && let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(stored) = serde_json::from_str::<StoredDeviceKey>(&raw)
            && stored.v == 1
            && stored.alg == "ed25519"
            && let Ok(pkcs8) = STANDARD.decode(stored.pkcs8_b64.as_bytes())
            && let Ok(keypair) = Ed25519KeyPair::from_pkcs8(&pkcs8)
        {
            let public_key_b64 = STANDARD.encode(keypair.public_key().as_ref());
            return Self {
                keypair,
                public_key_b64,
                label,
            };
        }

        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).expect("system RNG failed for Ed25519");
        let keypair =
            Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("generated Ed25519 PKCS#8 invalid");
        let public_key_b64 = STANDARD.encode(keypair.public_key().as_ref());

        if let Some(path) = Self::key_path()
            && let Some(dir) = path.parent()
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            let stored = StoredDeviceKey {
                v: 1,
                alg: "ed25519".to_owned(),
                pkcs8_b64: STANDARD.encode(pkcs8.as_ref()),
            };
            if let Ok(json) = serde_json::to_string_pretty(&stored)
                && let Err(err) = crate::session::write_private(dir, name, json.as_bytes())
            {
                log::warn!("could not save device key to {}: {err}", path.display());
            }
        }

        Self {
            keypair,
            public_key_b64,
            label,
        }
    }
}

fn default_device_label() -> String {
    let host = std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    match host {
        Some(h) => format!("TurboPaseo ({h})"),
        None => "TurboPaseo Desktop".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{ED25519, UnparsedPublicKey};

    #[test]
    fn signs_paseo_device_auth_transcript_verifiably() {
        let id = DeviceIdentity::load_or_create();
        let pub_bytes = STANDARD.decode(id.public_key_b64()).expect("valid b64 pubkey");
        assert_eq!(pub_bytes.len(), 32);

        let sig_b64 = id.sign_challenge("srv_test", "daemonPubKey==", "nonce-123");
        let sig_bytes = STANDARD.decode(&sig_b64).expect("valid b64 sig");
        assert_eq!(sig_bytes.len(), 64);

        let transcript = "paseo-device-auth/1\0srv_test\0daemonPubKey==\0nonce-123";
        let verifier = UnparsedPublicKey::new(&ED25519, &pub_bytes);
        verifier
            .verify(transcript.as_bytes(), &sig_bytes)
            .expect("signature should verify against canonical transcript");
        assert!(
            verifier
                .verify(b"paseo-device-auth/1\0srv_other\0daemonPubKey==\0nonce-123", &sig_bytes)
                .is_err()
        );
    }
}
