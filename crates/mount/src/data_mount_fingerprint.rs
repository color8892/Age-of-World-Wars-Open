//! Content-based identities of the resolved data tree, independent of paths and timestamps.
pub use aoww_data::fingerprint::{Compatibility, DataFingerprint, PackFingerprint, PortableSha256, configuration_digest};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackFingerprintSerde {
    name: String,
    enabled: bool,
    descriptor_digest: String,
    content_digest: String,
    affects_checksum: bool,
    affects_compatibility: bool,
}

impl From<&PackFingerprint> for PackFingerprintSerde {
    fn from(p: &PackFingerprint) -> Self {
        Self {
            name: p.name.clone(),
            enabled: p.enabled,
            descriptor_digest: p.descriptor_digest.clone(),
            content_digest: p.content_digest.clone(),
            affects_checksum: p.affects_checksum,
            affects_compatibility: p.affects_compatibility,
        }
    }
}

impl From<PackFingerprintSerde> for PackFingerprint {
    fn from(p: PackFingerprintSerde) -> Self {
        Self {
            name: p.name,
            enabled: p.enabled,
            descriptor_digest: p.descriptor_digest,
            content_digest: p.content_digest,
            affects_checksum: p.affects_checksum,
            affects_compatibility: p.affects_compatibility,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DataFingerprintSerde {
    schema: u32,
    simulation_digest: String,
    cosmetic_digest: String,
    configuration_digest: String,
    enabled_dlcs: Vec<String>,
    packs: Vec<PackFingerprintSerde>,
}

impl From<&DataFingerprint> for DataFingerprintSerde {
    fn from(fp: &DataFingerprint) -> Self {
        Self {
            schema: fp.schema,
            simulation_digest: fp.simulation_digest.clone(),
            cosmetic_digest: fp.cosmetic_digest.clone(),
            configuration_digest: fp.configuration_digest.clone(),
            enabled_dlcs: fp.enabled_dlcs.clone(),
            packs: fp.packs.iter().map(PackFingerprintSerde::from).collect(),
        }
    }
}

impl From<DataFingerprintSerde> for DataFingerprint {
    fn from(fp: DataFingerprintSerde) -> Self {
        Self {
            schema: fp.schema,
            simulation_digest: fp.simulation_digest,
            cosmetic_digest: fp.cosmetic_digest,
            configuration_digest: fp.configuration_digest,
            enabled_dlcs: fp.enabled_dlcs,
            packs: fp.packs.into_iter().map(PackFingerprint::from).collect(),
        }
    }
}

#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
pub(crate) fn fingerprint_to_json_vec(fp: &DataFingerprint) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(&DataFingerprintSerde::from(fp))
}

#[cfg(any(feature = "original-data", feature = "real-data-tests"))]
pub(crate) fn fingerprint_from_json_slice(bytes: &[u8]) -> Result<DataFingerprint, serde_json::Error> {
    serde_json::from_slice::<DataFingerprintSerde>(bytes).map(DataFingerprint::from)
}

/// The JSON form of a fingerprint; `aoww-data` itself carries no serde.
pub fn fingerprint_to_json_string(fp: &DataFingerprint) -> Result<String, serde_json::Error> {
    serde_json::to_string(&DataFingerprintSerde::from(fp))
}

pub fn fingerprint_from_json_str(s: &str) -> Result<DataFingerprint, serde_json::Error> {
    serde_json::from_str::<DataFingerprintSerde>(s).map(DataFingerprint::from)
}

/// Standard lowercase SHA-256.
pub(super) struct Sha256(PortableSha256);

impl Sha256 {
    pub(super) fn new() -> Self {
        Self(PortableSha256::new())
    }
    #[cfg(any(test, feature = "original-data", feature = "real-data-tests"))]
    pub(super) fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
    pub(super) fn field(&mut self, data: &[u8]) {
        self.0.field(data);
    }
    pub(super) fn hex(self) -> String {
        self.0.hex()
    }
}

#[cfg(test)]
#[path = "data_mount_fingerprint_unit_tests.rs"]
mod tests;
