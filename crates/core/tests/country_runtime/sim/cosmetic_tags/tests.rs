use crate::sim::CountryId;
use crate::sim::WarMode;

use crate::testkit::script;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_cosmetic_aliases_follow_set_replace_and_drop_without_transferring_states() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let sov = data.tag("SOV").unwrap();
    assert_eq!(aoww_core::sim::cosmetic_tags::cosmetic_tag(&w, CountryId(data.tag("INS").unwrap())), Some("INS_HOL"));
    let before = crate::sim::world_day::checksum(&w);
    let (owner, control, tags) = (w.state_owner.clone(), w.controller.clone(), w.st.tags.clone());
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_cosmetic_tag = SOV_left_opposition"), sov);
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_cosmetic_tag = SOV_left_opposition"), sov), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &script("SOT = { has_cosmetic_tag = SOV_left_opposition }"), sov), Some(true));
    assert_eq!(crate::script::conditions::trigger(&w, &script("SOP = { always = yes }"), sov), Some(false));
    assert_ne!(crate::sim::world_day::checksum(&w), before);
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_cosmetic_tag = SOV_right_opposition"), sov);
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_cosmetic_tag = SOV_left_opposition"), sov), Some(false));
    assert_eq!(crate::script::conditions::trigger(&w, &script("SOB = { has_cosmetic_tag = SOV_right_opposition }"), sov), Some(true));
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_cosmetic_tag = SOV_PROVISIONAL"), sov);
    assert_eq!(crate::script::conditions::trigger(&w, &script("SOP = { always = yes }"), sov), Some(true));
    crate::script::effect_dispatch::run_effects(&mut w, &script("drop_cosmetic_tag = yes"), sov);
    assert_eq!(aoww_core::sim::cosmetic_tags::cosmetic_tag(&w, CountryId(sov)), None);
    assert_eq!(crate::sim::world_day::checksum(&w), before);
    assert_eq!((w.state_owner, w.controller, w.st.tags.clone()), (owner, control, tags));
}

#[test]
#[ignore = "exports isolated real-data cosmetic presentation fixtures"]
fn export_cosmetic_fixture() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).unwrap();
    let sov = data.tag("SOV").unwrap();
    let dir = std::path::Path::new("target/verification/cosmetic-tags-v104");
    std::fs::create_dir_all(dir).unwrap();
    crate::script::effect_dispatch::run_effects(&mut w, &script("set_cosmetic_tag = SOV_left_opposition"), sov);
    crate::sim::save_state::save_to(&w, &dir.join("sov.aoww")).unwrap();
    std::fs::write(dir.join("province.txt"), w.capital[sov as usize].to_string()).unwrap();
    let dir = std::path::Path::new("target/verification/cosmetic-display-v104");
    std::fs::create_dir_all(dir).unwrap();
    let hun = data.tag("HUN").unwrap();
    let ger = data.tag("GER").unwrap();
    let fra = data.tag("FRA").unwrap();
    aoww_core::testkit::set_cosmetic_tag(&mut w, hun, Some("HUN_EMPIRE"));
    w.diplomacy.factions.leader[hun as usize] = Some(ger);
    w.diplomacy.factions.leader[ger as usize] = Some(ger);
    w.wars.declare(ger, fra);
    crate::sim::save_state::save_to(&w, &dir.join("hungary.aoww")).unwrap();
    std::fs::write(dir.join("province.txt"), w.capital[hun as usize].to_string()).unwrap();
}
