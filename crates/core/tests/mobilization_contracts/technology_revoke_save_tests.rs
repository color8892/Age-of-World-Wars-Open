//! v179 admits created variants whose base technology was subsequently removed.
use aoww_core::sim::Command;
use aoww_core::sim::CountryId;
use aoww_core::sim::ResearchEligibility;
use aoww_core::sim::WarMode;

use aoww_core::testkit::script;

#[test]
fn binary_revoke_updates_prerequisite_xor_preview_and_actual_research_admission() {
    let (source, mut data, _, _, _) = crate::technology_levels_tests::named_fixture();
    data.tech.techs.push(aoww_core::tech::Technology {
        id: "eligibility_followup".into(),
        research_cost: 1.0,
        prerequisites: vec![0],
        xor: vec![1],
        ..Default::default()
    });
    data.tech.id_to_index.insert("eligibility_followup".into(), 2);
    data.history[0].research_slots = 1;
    let mut w = aoww_core::sim::new_world(source.st.map.clone(), &data, WarMode::None, 1.0);
    w.research.tech_manual.fill(true);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { land_base_unlock = 1 }"), 0);
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 2), ResearchEligibility::Allowed);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { land_base_unlock = 0 }"), 0);
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 2), ResearchEligibility::PrerequisiteMissing);
    assert!(aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 2).is_none());
    let orders = w.research.current_research.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 2 })],
    );
    assert_eq!(w.research.current_research, orders);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { land_base_unlock = 1 air_base_unlock = 1 }"), 0);
    assert_eq!(aoww_core::sim::research_eligibility::research_eligibility(&w, CountryId(0), 2), ResearchEligibility::XorBlocked);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("set_technology = { air_base_unlock = 0 }"), 0);
    let days = aoww_core::sim::research_eligibility::preview_research_days(&w, CountryId(0), 2).expect("revocation frees the XOR choice");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(aoww_core::sim::CountryCommand::Research { owner: CountryId(0), slot: 0, tech: 2 })],
    );
    assert_eq!(w.research.current_research[0][0], Some((2, 0, days)));
}
