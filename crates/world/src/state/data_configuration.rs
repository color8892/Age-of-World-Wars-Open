use aoww_data::fingerprint::DataFingerprint;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataConfiguration {
    pub fingerprint: DataFingerprint,
    /// False after reading a format that never recorded its original data configuration.
    pub origin_verified: bool,
}
