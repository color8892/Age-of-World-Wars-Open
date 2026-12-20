//! Naval search contacts live in `aoww_navy::naval_search`; Core keeps the
//! defines adapter and the World-side identity and visibility queries.
pub use aoww_navy::naval_search::{
    ContactQuality, NavalSearchRuntime, SearchAccess, SearchHourInput, SearchIdentity, SearchRules, SearchTarget,
};

pub fn search_rules_from_defines(d: &aoww_data::defines::Defines) -> SearchRules {
    let r = &d.naval_search;
    SearchRules {
        base: r.base,
        radar_base: r.radar,
        navy_base: r.navy,
        air_base: r.air,
        decryption_base: r.crypto,
        navy_detection_factor: r.navy_detection,
        air_detection_factor: r.air_detection,
        normalized_airwing_size: r.airwing_size,
        minimum_hourly_progress: r.minimum,
        low_threshold: r.low,
        medium_threshold: r.medium,
        drop_hours: [r.drop_hours, d.air_recon.naval_spot_drop_hours as u64],
    }
}
