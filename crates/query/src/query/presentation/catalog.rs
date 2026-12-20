use super::{CountryInfo, ScenarioCatalog};
pub use crate::model::catalog::{faction_name_keys, load_bookmarks, load_ideologies, unit_positions};
use std::{collections::HashMap, path::Path};

pub fn load_country_info(game_dir: &Path, data: &dyn ScenarioCatalog, ideologies: &HashMap<String, String>, tag: &str) -> CountryInfo {
    let party = data
        .tag(tag)
        .and_then(|c| data.history().get(c as usize))
        .and_then(|h| h.ruling_party.clone())
        .unwrap_or_else(|| "neutrality".into());
    crate::model::catalog::load_country_info(game_dir, party, data.installed_dlcs(), ideologies, tag)
}
