use aoww_core::country_ai::Ideology;
use aoww_core::sim::CountryId;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::steps::ai_license_acceptance;
use aoww_core::testkit::steps::diplomatic_opinion_milli;
use aoww_core::testkit::steps::tick_license_replies;
use aoww_sim_politics::opinion_modifiers::has_script_opinion_modifier;
#[cfg(test)]
use aoww_sim_politics::opinion_modifiers::script_opinion;
use std::sync::Arc;

const ROOT: u16 = 0;
const CHOSEN: u16 = 1;
const TEMPLATES: [(&str, Ideology); 2] = [("fascists_in_government", Ideology::Fascism), ("communists_in_government", Ideology::Communism)];

use aoww_core::testkit::script;

fn fixture(party: Ideology) -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut w.st).opinion_data = Arc::new(
        [
            ("different_party_types".into(), Some(-10)),
            ("fascists_in_government".into(), Some(15)),
            ("communists_in_government".into(), Some(15)),
        ]
        .into_iter()
        .collect(),
    );
    w.politics.ideology[ROOT as usize] = Ideology::Democratic;
    w.politics.ideology[CHOSEN as usize] = party;
    w.people.leader_roster.iter_mut().for_each(Vec::clear);
    w.session.human_country = None;
    w
}

fn scoped_effect(verb: &str, id: &str) -> aoww_core::pdx::Script {
    // The event ROOT remains GER while the effect executes inside POL.
    script(&format!("POL = {{ {verb} = {{ target = ROOT modifier = {id} }} }}"))
}

#[test]
fn participation_popularity_does_not_publish_either_opinion_template() {
    for (id, party) in TEMPLATES {
        let mut w = fixture(party);
        let party_index = if party == Ideology::Fascism { 1 } else { 2 };
        for popularity in [0.0, 0.01, 0.2, 0.8] {
            w.politics.popularity[ROOT as usize] = [0.0; 4];
            w.politics.popularity[ROOT as usize][0] = 1.0 - popularity;
            w.politics.popularity[ROOT as usize][party_index] = popularity;
            let before = aoww_core::sim::world_day::checksum(&w);
            assert_eq!(diplomatic_opinion_milli(&w, CHOSEN, ROOT), Some(-10_000), "{id}, popularity={popularity}");
            assert_eq!(script_opinion(&w, CHOSEN, ROOT), 0);
            assert!(!has_script_opinion_modifier(&w, CHOSEN, ROOT, id));
            assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "an opinion query cannot publish an effect");
        }
    }
}

#[test]
fn participation_script_effects_publish_directionally_and_remove_both_templates() {
    for (id, party) in TEMPLATES {
        let mut w = fixture(party);
        assert_eq!(diplomatic_opinion_milli(&w, CHOSEN, ROOT), Some(-10_000));
        aoww_core::script::effect_dispatch::run_effects(&mut w, &scoped_effect("add_opinion_modifier", id), ROOT);
        assert!(has_script_opinion_modifier(&w, CHOSEN, ROOT, id));
        assert!(!has_script_opinion_modifier(&w, ROOT, CHOSEN, id));
        assert_eq!(script_opinion(&w, CHOSEN, ROOT), 15);
        assert_eq!(script_opinion(&w, ROOT, CHOSEN), 0);
        assert_eq!(diplomatic_opinion_milli(&w, CHOSEN, ROOT), Some(5_000));
        assert_eq!(diplomatic_opinion_milli(&w, ROOT, CHOSEN), Some(-10_000));
        let party_index = if party == Ideology::Fascism { 1 } else { 2 };
        w.politics.popularity[ROOT as usize][party_index] = 0.0;
        assert_eq!(diplomatic_opinion_milli(&w, CHOSEN, ROOT), Some(5_000), "the published instance survives zero popularity");
        aoww_core::script::effect_dispatch::run_effects(&mut w, &scoped_effect("remove_opinion_modifier", id), ROOT);
        w.politics.popularity[ROOT as usize][party_index] = 0.5;
        assert!(!has_script_opinion_modifier(&w, CHOSEN, ROOT, id));
        assert_eq!(script_opinion(&w, CHOSEN, ROOT), 0);
        assert_eq!(diplomatic_opinion_milli(&w, CHOSEN, ROOT), Some(-10_000));
    }
}

#[test]
fn participation_publication_reaches_saved_pending_license_reply_exactly_once() {
    for (id, party) in TEMPLATES {
        let mut w = fixture(party);
        assert_eq!(ai_license_acceptance(&w, CountryId(CHOSEN), CountryId(ROOT), None), -4.0);
        let denied = aoww_core::sim::licenses::license_versions::request_license_access(
            &mut w,
            aoww_types::CountryId(ROOT),
            aoww_types::CountryId(CHOSEN),
        )
        .unwrap();
        w.day += 1;
        tick_license_replies(&mut w);
        assert!(!aoww_core::sim::licenses::license_versions::has_license_access(
            &w,
            aoww_types::CountryId(ROOT),
            aoww_types::CountryId(CHOSEN)
        ));
        assert!(w.commerce.equipment_market.production_licensing.requests.iter().all(|r| r.id != denied));

        aoww_core::script::effect_dispatch::run_effects(&mut w, &scoped_effect("add_opinion_modifier", id), ROOT);
        assert_eq!(ai_license_acceptance(&w, CountryId(CHOSEN), CountryId(ROOT), None), 2.0);
        let pending = aoww_core::sim::licenses::license_versions::request_license_access(
            &mut w,
            aoww_types::CountryId(ROOT),
            aoww_types::CountryId(CHOSEN),
        )
        .unwrap();
        let before = aoww_core::testkit::world_bytes(&w);
        let path = aoww_core::testkit::TempSave::new("participation");
        aoww_core::sim::save_state::save_to(&w, &path).unwrap();
        let mut restored = fixture(party);
        aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
        assert_eq!(aoww_core::testkit::world_bytes(&restored), before);
        assert_eq!(aoww_core::sim::world_day::checksum(&restored), aoww_core::sim::world_day::checksum(&w));
        assert!(has_script_opinion_modifier(&restored, CHOSEN, ROOT, id));
        assert!(!has_script_opinion_modifier(&restored, ROOT, CHOSEN, id));
        for current in [&mut w, &mut restored] {
            current.day += 1;
            tick_license_replies(current);
            assert!(current.commerce.equipment_market.production_licensing.requests.iter().all(|r| r.id != pending));
            assert!(aoww_core::sim::licenses::license_versions::has_license_access(
                current,
                aoww_types::CountryId(ROOT),
                aoww_types::CountryId(CHOSEN)
            ));
            assert!(!aoww_core::sim::licenses::license_versions::has_license_access(
                current,
                aoww_types::CountryId(CHOSEN),
                aoww_types::CountryId(ROOT)
            ));
            let once = aoww_core::testkit::world_bytes(current);
            tick_license_replies(current);
            assert_eq!(aoww_core::testkit::world_bytes(current), once);
        }
        assert_eq!(aoww_core::testkit::world_bytes(&w), aoww_core::testkit::world_bytes(&restored));
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_election_options_publish_to_selected_faction_leader_not_event_root() {
    let Some((seed, data)) = aoww_core::testkit::real_world(WarMode::None) else {
        return;
    };
    let root = data.tag("POL").unwrap();
    let chosen = data.tag("GER").unwrap();
    for ((id, party), event_id) in TEMPLATES.into_iter().zip(["election.7", "election.8"]) {
        let mut w = seed.clone();
        assert_eq!(w.st.opinion_data.get(id), Some(&Some(15)));
        let event = &w.st.events.events[w.st.events.index_of(event_id).unwrap() as usize];
        let effects = event.options.iter().find(|o| o.name == format!("{event_id}.a")).unwrap().effects.clone();
        // Execute the actual loaded option with one eligible random candidate.
        // This tests publication, not MTTH polling, AI option choice, or RNG parity.
        w.politics.ideology.fill(Ideology::Neutrality);
        w.politics.ideology[root as usize] = Ideology::Democratic;
        w.politics.ideology[chosen as usize] = party;
        w.diplomacy.factions.leader[chosen as usize] = Some(chosen);
        assert!(!w.wars.at_war(chosen, root));
        assert!(!w.diplomacy.opinions.modifiers.iter().any(|(_, _, key)| key == id));
        let forward_before = script_opinion(&w, chosen, root);
        let reverse_before = script_opinion(&w, root, chosen);
        aoww_core::script::effect_dispatch::run_effects(&mut w, &effects, root);
        let instances: Vec<_> = w.diplomacy.opinions.modifiers.iter().filter(|(_, _, key)| key == id).cloned().collect();
        assert_eq!(instances, vec![(chosen, root, id.to_owned())]);
        assert_eq!(script_opinion(&w, chosen, root), forward_before + 15);
        assert_eq!(script_opinion(&w, root, chosen), reverse_before);
        aoww_core::script::effect_dispatch::run_effects(
            &mut w,
            &script(&format!("remove_opinion_modifier = {{ target = POL modifier = {id} }}")),
            chosen,
        );
        assert!(!has_script_opinion_modifier(&w, chosen, root, id));
    }
}
