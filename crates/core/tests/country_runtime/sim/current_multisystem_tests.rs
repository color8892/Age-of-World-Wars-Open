//! Current-format full-world saves retain named operatives, targeted runtime instances
//! and aircraft models together, including identical continuation after loading.
use super::Agency;
use super::CountryId;
use super::WarMode;
use super::World;
use crate::save::Bin;
use crate::sim::operative_recruitment::recruit_candidate;
use crate::targeted_decision_candidates::TargetId;

fn write_current(w: &mut World) -> Vec<u8> {
    let mut b = Bin::writer();
    b.header(&mut aoww_core::testkit::steps::save_header(w));
    aoww_core::testkit::steps::state_all(w, &mut b);
    b.written().unwrap()
}

fn load(bytes: &[u8], _name: &str) -> Result<World, String> {
    let path = crate::testkit::TempSave::new("current-multisystem");
    std::fs::write(&path, aoww_core::testkit::scenarios::seal(bytes.to_vec())).unwrap();
    let (mut w, _) = crate::testkit::real_world(WarMode::None).unwrap();
    let result = crate::sim::save_state::load_from(&mut w, &path);
    result.map(|()| w).map_err(String::from)
}

/// Britain recruits named operatives, Austria retains active and cooling-down instances
/// with explicit native phases/timers, and Germany has designed a fighter.
fn busy_world() -> Option<(World, [u16; 3])> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let (eng, aus, ger) = (data.tag("ENG").unwrap(), data.tag("AUS").unwrap(), data.tag("GER").unwrap());
    w.people.agency[eng as usize] = Some(Agency { created: true, upgrades: vec![(0, 1)], ..Default::default() });
    let ids: Vec<u64> = w.intel.recruitment.pool().list_candidates(eng).iter().map(|k| k.id.0).collect();
    recruit_candidate(&mut w, CountryId(eng), ids[0]).unwrap();
    for _ in 0..w.st.defines.operative_recruitment_days {
        aoww_core::testkit::steps::tick_intel(&mut w);
    }
    recruit_candidate(&mut w, CountryId(eng), ids[1]).ok();
    let (category, decision) = ("AUS_subjugating_the_lands_of_old_category", "AUS_hand_bosnia_to_our_cro_puppet");
    let cro = data.tag("CRO").unwrap();
    crate::testkit::seed_targeted_runtime(&mut w, aus, category, decision, TargetId::Country(cro), 1, 5);
    crate::testkit::seed_targeted_runtime(&mut w, aus, category, decision, TargetId::Country(ger), 2, 30);
    for (i, t) in w.st.tech.techs.iter().enumerate() {
        if t.enables.iter().any(|e| e == "small_plane_airframe_1")
            || t.enables_modules.iter().any(|m| m == "light_mg_2x" || m == "engine_1_1x")
        {
            w.research.researched[ger as usize][i] = true;
        }
    }
    w.air.experience[ger as usize] = 5_000;
    let gun = std::collections::BTreeMap::from([("fixed_main_weapon_slot".to_owned(), "light_mg_2x".to_owned())]);
    crate::sim::aircraft_designs::create_aircraft_design(&mut w, CountryId(ger), "small_plane_airframe_1", "Bf 109 test", &gun).unwrap();
    Some((w, [eng, aus, ger]))
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn all_three_systems_round_trip_through_one_current_save() {
    let Some((mut w, [eng, aus, ger])) = busy_world() else {
        return;
    };
    assert!(w.intel.recruitment.total_delivered() >= 1 && w.intel.recruitment.total_in_flight() <= 1);
    let bytes = write_current(&mut w);
    let loaded = load(&bytes, "roundtrip").unwrap();
    assert_eq!(loaded.intel.recruitment, w.intel.recruitment);
    assert_eq!(
        loaded.people.agency[eng as usize].as_ref().unwrap().operatives.iter().map(|o| (o.slot, o.identity)).collect::<Vec<_>>(),
        w.people.agency[eng as usize].as_ref().unwrap().operatives.iter().map(|o| (o.slot, o.identity)).collect::<Vec<_>>()
    );
    assert_eq!(loaded.statecraft.targeted.runtime, w.statecraft.targeted.runtime);
    assert_eq!(
        (&loaded.statecraft.targeted.active, &loaded.statecraft.targeted.taken, &loaded.statecraft.targeted.cooldowns),
        (&w.statecraft.targeted.active, &w.statecraft.targeted.taken, &w.statecraft.targeted.cooldowns)
    );
    let retained = &loaded.statecraft.targeted.runtime[aus as usize];
    assert!(retained.iter().any(|row| row.state == 1 && row.timer == Some(5)));
    assert!(retained.iter().any(|row| row.state == 2 && row.timer == Some(30)));
    assert_eq!(
        loaded.equipment.equipment_designs[ger as usize].last().map(|d| d.plan.clone()),
        w.equipment.equipment_designs[ger as usize].last().map(|d| d.plan.clone())
    );
    assert_eq!(loaded.air.experience[ger as usize], w.air.experience[ger as usize]);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(&w), "one checksum for the whole world");
    // The loaded world keeps going: a day later both agree.
    let (mut a, mut b) = (w.clone(), loaded);
    crate::sim::world_day::step_day(&mut a);
    crate::sim::world_day::step_day(&mut b);
    assert_eq!(crate::sim::world_day::checksum(&a), crate::sim::world_day::checksum(&b));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_cut_or_padded_current_save_is_refused() {
    let Some((mut w, _)) = busy_world() else {
        return;
    };
    let bytes = write_current(&mut w);
    assert!(load(&bytes[..bytes.len() - 7], "cut").is_err(), "cut inside the newest section");
    assert!(load(&bytes[..bytes.len() / 2], "half").is_err());
    let mut padded = bytes.clone();
    padded.extend([0, 0, 0]);
    assert!(load(&padded, "padded").is_err());
}
