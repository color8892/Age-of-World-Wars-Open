//! Cosmetic appearances preserve country IDs, diplomacy and ownership.
use super::World;
use crate::save::Bin;
use crate::sim::CountryId;

pub(crate) fn valid_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 128 && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub use aoww_world::inspection::cosmetic_tag;

pub use aoww_world::inspection::country_color;

pub use aoww_world::inspection::country_ui_color;

pub(crate) fn set_cosmetic_tag(w: &mut World, country: CountryId, tag: Option<&str>) -> bool {
    if tag.is_some_and(|tag| !valid_tag(tag)) {
        return false;
    }
    let Some(slot) = w.politics.cosmetic_tags.get_mut(country.index()) else {
        return false;
    };
    *slot = tag.map(str::to_owned);
    true
}

pub(crate) fn state_cosmetic_tags(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.politics.cosmetic_tags);
    if w.politics.cosmetic_tags.len() != w.st.n_countries || w.politics.cosmetic_tags.iter().flatten().any(|tag| !valid_tag(tag)) {
        b.fail("invalid cosmetic country tags");
    }
}
