//! Saved resolved-content identity and explicit provenance of the active data configuration.
use super::{Bin, World};
use crate::data_mount::Compatibility;
pub use aoww_world::state::data_configuration::DataConfiguration;

pub fn data_configuration_warnings(w: &World) -> Vec<String> {
    let mut warnings = Vec::new();
    if !w.session.data_configuration.origin_verified {
        warnings.push("旧存档未记录原始资料／DLC 配置，其来源配置尚未验证".into());
    }
    if let Ok(Compatibility::CosmeticOnly { changes }) = w.st.data_fingerprint.compare(&w.session.data_configuration.fingerprint) {
        warnings.extend(changes.into_iter().map(|s| format!("素材配置差異：{s}")));
    }
    warnings
}

pub(super) fn state_data_configuration(w: &mut World, b: &mut Bin) {
    let mut manifest = if b.writing() {
        match crate::data_mount::fingerprint::fingerprint_to_json_string(&w.session.data_configuration.fingerprint) {
            Ok(value) => value,
            Err(e) => {
                b.fail(&format!("data configuration serialization failed: {e}"));
                return;
            }
        }
    } else {
        String::new()
    };
    let mut verified = u8::from(w.session.data_configuration.origin_verified);
    b.string(&mut manifest);
    b.num(&mut verified);
    if b.is_err() {
        return;
    }
    if verified > 1 {
        b.fail("invalid saved data configuration provenance flag");
        return;
    }
    let saved = match crate::data_mount::fingerprint::fingerprint_from_json_str(&manifest) {
        Ok(value) => value,
        Err(e) => {
            b.fail(&format!("invalid saved data configuration: {e}"));
            return;
        }
    };
    if let Err(e) = w.st.data_fingerprint.compare(&saved) {
        b.fail(&e);
        return;
    }
    if !b.writing() {
        w.session.data_configuration = DataConfiguration { fingerprint: saved, origin_verified: verified == 1 };
    }
}
