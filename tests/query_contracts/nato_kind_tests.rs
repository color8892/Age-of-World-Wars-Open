use crate::query::presentation::visible_counters;
#[test]
fn counter_kind_is_owned_or_existing_contact_authorized_and_mixed_stays_unknown() {
    let (mut world, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    let mut division = *world.divisions.first().unwrap();
    division.owner = aoww_types::CountryId(0);
    division.kind = aoww_core::sim::DivisionKind::Armor;
    division.strength = 1000;
    let province = division.loc;
    world.divisions = vec![division];
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &world);
    let flags = vec![1; world.controller.len()];
    let first = visible_counters(&aoww::query::RULES, &world, &snap, &flags, 0);
    assert_eq!(first[0].kind, Some(aoww_core::sim::DivisionKind::Armor));
    division.id += 100000;
    division.kind = aoww_core::sim::DivisionKind::Infantry;
    world.divisions.push(division);
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &world);
    assert_eq!(visible_counters(&aoww::query::RULES, &world, &snap, &flags, 0)[0].kind, None);
    world.divisions.truncate(1);
    world.divisions[0].owner = aoww_types::CountryId(1);
    world.wars.declare(0, 1);
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &world);
    let contact = crate::query::app::province_flags(&world, &snap, 0, true);
    let rows = visible_counters(&aoww::query::RULES, &world, &snap, &flags, 0);
    let row = rows.iter().find(|row| row.province == province as usize).expect("own-controlled province supplies current local contact");
    assert_eq!(
        row.kind,
        aoww_sim_intel::intel_visibility::country_intel_capabilities(aoww_core::sim::intel_rules(), &world, 0, 1)
            .basic_templates
            .then_some(aoww_core::sim::DivisionKind::Armor)
    );
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut world.st).idea_data).ideas.insert(
        "r2-kind-visible".into(),
        aoww_core::ideas_data::IdeaDef { modifiers: [("army_intel_to_others".into(), 100.0)].into(), ..Default::default() },
    );
    world.politics.ideas[1].push("r2-kind-visible".into());
    assert!(aoww_sim_intel::intel_visibility::country_intel_capabilities(aoww_core::sim::intel_rules(), &world, 0, 1).basic_templates);
    let snap = crate::query::take_snapshot(&aoww::query::RULES, &world);
    assert_eq!(visible_counters(&aoww::query::RULES, &world, &snap, &flags, 0)[0].kind, Some(aoww_core::sim::DivisionKind::Armor));
    let none = vec![0; flags.len()];
    assert!(visible_counters(&aoww::query::RULES, &world, &snap, &none, 0).is_empty());
    let _ = contact;
}
