//! Military attachés: sending, costs, the trigger, experience, recall and saves.
use aoww_core::diplomacy::RequestKind;
use aoww_core::sim::World;
use aoww_core::sim::relations::start_improving_relations;
use aoww_core::sim::relations::stop_improving_relations;
use aoww_core::sim::relations::tick_relations;
use aoww_core::sim::{Command, CountryId, WarMode};
use aoww_core::testkit::steps::diplomatic_opinion_milli;
use aoww_core::testkit::steps::recall_attache;
use aoww_core::testkit::steps::share_attache_experience;
use aoww_core::testkit::steps::tick_attaches;
use aoww_sim_politics::opinion_modifiers::change_opinion_modifier;
#[cfg(test)]
use aoww_sim_politics::opinion_modifiers::script_opinion;
use std::sync::Arc;

const TAGS: [&str; 4] = ["GER", "FRA", "ENG", "USA"];
const GER: u16 = 0;
const FRA: u16 = 1;
const ENG: u16 = 2;
const USA: u16 = 3;

fn world() -> World {
    let data = aoww_core::testkit::grid_data(24, 6, &TAGS, 2, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0);
    declare_war(&mut w, CountryId(GER), CountryId(FRA));
    w.politics.political_power[USA as usize] = 25_000;
    w.experience.command_power[USA as usize] = 8_000;
    w
}

fn send(w: &mut World) {
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::SendDiplomaticRequest {
            owner: CountryId(USA),
            target: FRA,
            kind: RequestKind::Attache,
        })],
    );
}

use aoww_core::testkit::encode_world as encode;

use aoww_core::testkit::decode_world as decode;

use aoww_core::testkit::script;
use aoww_core::testkit::steps::declare_war;

#[test]
fn an_attache_goes_to_a_country_at_war_and_costs_power() {
    let mut w = world();
    assert!(!aoww_core::sim::attache::can_send_attache(&w, CountryId(USA), CountryId(ENG)), "Britain is at peace");
    assert!(!aoww_core::sim::attache::can_send_attache(&w, CountryId(GER), CountryId(FRA)), "not to an enemy");
    assert!(aoww_core::sim::attache::can_send_attache(&w, CountryId(USA), CountryId(FRA)));
    send(&mut w);
    assert!(aoww_core::sim::attache::has_attache_from(&w, CountryId(FRA), CountryId(USA)));
    let d = &w.st.defines;
    assert_eq!(w.politics.political_power[USA as usize], 25_000 - (d.attache_pp_cost * 100.0) as i32, "BASE_SEND_ATTACHE_COST");
    assert_eq!(w.experience.command_power[USA as usize], 8_000 - (d.attache_cp_cost * 100.0) as i32, "BASE_SEND_ATTACHE_CP_COST");
    assert!(w.politics.ideas[FRA as usize].iter().any(|i| i == "received_attache"));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_attache_from = USA"), FRA), Some(true));
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("has_attache_from = ENG"), FRA), Some(false));
    assert!(!aoww_core::sim::attache::can_send_attache(&w, CountryId(USA), CountryId(FRA)), "one attaché per host");
    // Too little political power: none sent.
    let mut poor = world();
    poor.politics.political_power[USA as usize] = 9_900;
    send(&mut poor);
    assert!(!aoww_core::sim::attache::has_attache_from(&poor, CountryId(FRA), CountryId(USA)));
}

#[test]
fn the_sender_shares_the_hosts_combat_experience() {
    let mut w = world();
    send(&mut w);
    let before = w.experience.army_experience[USA as usize];
    let mut earned = vec![0; w.st.n_countries];
    earned[FRA as usize] = 1_000;
    share_attache_experience(&mut w, &earned);
    let share = w.st.defines.attache_xp_share as f64;
    assert_eq!(w.experience.army_experience[USA as usize] - before, (1_000.0 * share).floor() as i32, "ATTACHE_XP_SHARE");
}

#[test]
fn attaches_are_recalled_by_script_and_when_the_war_ends() {
    let mut w = world();
    send(&mut w);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("recall_attache = FRA"), USA);
    assert!(!aoww_core::sim::attache::has_attache_from(&w, CountryId(FRA), CountryId(USA)));
    assert!(!w.politics.ideas[FRA as usize].iter().any(|i| i == "received_attache"), "the last attaché takes the idea");
    w.politics.political_power[USA as usize] = 25_000;
    w.experience.command_power[USA as usize] = 8_000;
    send(&mut w);
    assert!(aoww_core::sim::attache::has_attache_from(&w, CountryId(FRA), CountryId(USA)));
    w.wars.end(GER, FRA);
    tick_attaches(&mut w);
    assert!(!aoww_core::sim::attache::has_attache_from(&w, CountryId(FRA), CountryId(USA)), "the host is at peace");
    // The player's command too.
    declare_war(&mut w, CountryId(GER), CountryId(FRA));
    w.politics.political_power[USA as usize] = 25_000;
    w.experience.command_power[USA as usize] = 8_000;
    send(&mut w);
    aoww_core::testkit::assert_statecraft_matches_preview(
        &w,
        &Command::Diplomacy(aoww_core::sim::DiplomacyCommand::RecallAttache { owner: CountryId(USA), target: FRA }),
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::RecallAttache { owner: CountryId(USA), target: FRA })],
    );
    assert!(w.people.attaches.is_empty());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn real_attaches_use_the_games_costs_opinions_and_modifiers() {
    let Some((mut w, data)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    let d = &w.st.defines;
    assert_eq!((d.attache_pp_cost, d.attache_cp_cost, d.attache_xp_share), (100.0, 50.0, 0.15));
    assert_eq!((d.attache_accept_base, d.attache_accept_opinion_threshold, d.attache_accept_opinion_penalty), (50.0, 20.0, -100.0));
    assert_eq!(w.st.intel_data.attache_sent_modifiers, vec![("war_support_factor".to_owned(), 0.1)]);
    let (ger, pol, usa) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("USA").unwrap());
    declare_war(&mut w, CountryId(ger), CountryId(pol));
    w.politics.political_power[usa as usize] = 20_000;
    w.experience.command_power[usa as usize] = 10_000;
    let support = w.countries.country_mods[usa as usize].war_support;
    // Poland's opinion of the USA (different governments, -10) is below 20: it refuses.
    assert_eq!(diplomatic_opinion_milli(&w, pol, usa), Some(-10_000));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::SendDiplomaticRequest {
            owner: CountryId(usa),
            target: pol,
            kind: RequestKind::Attache,
        })],
    );
    assert!(!aoww_core::sim::attache::has_attache_from(&w, CountryId(pol), CountryId(usa)));
    // Ten months of improving relations bring it to 20, and it accepts.
    w.politics.political_power[usa as usize] = 100_000;
    start_improving_relations(&mut w, usa, pol).unwrap();
    for month in 1..=10 {
        w.day = month * 30;
        tick_relations(&mut w);
    }
    stop_improving_relations(&mut w, usa, pol);
    assert_eq!(diplomatic_opinion_milli(&w, pol, usa), Some(20_000));
    w.politics.political_power[usa as usize] = 20_000;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::SendDiplomaticRequest {
            owner: CountryId(usa),
            target: pol,
            kind: RequestKind::Attache,
        })],
    );
    assert!(aoww_core::sim::attache::has_attache_from(&w, CountryId(pol), CountryId(usa)));
    assert_eq!(script_opinion(&w, pol, usa), 15, "attache_sent");
    assert_eq!(script_opinion(&w, ger, usa), -20, "attache_sent_to_enemy");
    assert!((w.countries.country_mods[usa as usize].war_support - support - 0.1).abs() < 1e-6, "the attache_sent static modifier");
    // The vanilla decision against an enemy's attaché can now see it.
    assert_eq!(aoww_core::script::conditions::trigger(&w, &script("any_enemy_country = { has_attache_from = USA }"), ger), Some(true));
    // A receiver whose scripted opinion is below the threshold refuses.
    let eng = data.tag("ENG").unwrap();
    change_opinion_modifier(&mut w, pol, eng, "attache_sent_to_enemy", false);
    w.politics.political_power[eng as usize] = 20_000;
    w.experience.command_power[eng as usize] = 10_000;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Diplomacy(aoww_core::sim::DiplomacyCommand::SendDiplomaticRequest {
            owner: CountryId(eng),
            target: pol,
            kind: RequestKind::Attache,
        })],
    );
    assert!(!aoww_core::sim::attache::has_attache_from(&w, CountryId(pol), CountryId(eng)));
}

#[test]
fn backend_rules_batch_attaches_accumulate_daily_autonomy_and_stop_after_recall() {
    let mut w = world();
    w.diplomacy.subjects.overlord[FRA as usize] = Some(USA);
    w.diplomacy.subjects.autonomy_state[FRA as usize] = "autonomy_puppet".into();
    w.diplomacy.subjects.autonomy_freedom[FRA as usize] = 5_000;
    send(&mut w);
    let initial = w.diplomacy.subjects.autonomy_freedom[FRA as usize];
    for _ in 0..100 {
        tick_attaches(&mut w);
    }
    // Five autonomy score points, with the default 3000-point full scale.
    let lost = (5.0 * 10_000.0 / w.st.defines.autonomous_total_score as f64).round() as u16;
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[FRA as usize], initial - lost);
    let saved = encode(&w).unwrap();
    let mut loaded = world();
    decode(&mut loaded, saved).unwrap();
    assert_eq!(loaded.diplomacy.subjects.autonomy_freedom_remainder, w.diplomacy.subjects.autonomy_freedom_remainder);
    tick_attaches(&mut loaded);
    tick_attaches(&mut w);
    assert_eq!(
        (loaded.diplomacy.subjects.autonomy_freedom[FRA as usize], loaded.diplomacy.subjects.autonomy_freedom_remainder[FRA as usize]),
        (w.diplomacy.subjects.autonomy_freedom[FRA as usize], w.diplomacy.subjects.autonomy_freedom_remainder[FRA as usize])
    );
    recall_attache(&mut w, CountryId(USA), CountryId(FRA));
    let after = (w.diplomacy.subjects.autonomy_freedom.clone(), w.diplomacy.subjects.autonomy_freedom_remainder.clone());
    tick_attaches(&mut w);
    assert_eq!((w.diplomacy.subjects.autonomy_freedom.clone(), w.diplomacy.subjects.autonomy_freedom_remainder.clone()), after);

    // A subject visiting its master gains autonomy instead. Unrelated countries do neither.
    let mut w = world();
    w.diplomacy.subjects.overlord[USA as usize] = Some(FRA);
    w.diplomacy.subjects.autonomy_state[USA as usize] = "autonomy_puppet".into();
    w.diplomacy.subjects.autonomy_freedom[USA as usize] = 5_000;
    send(&mut w);
    for _ in 0..100 {
        tick_attaches(&mut w);
    }
    assert_eq!(w.diplomacy.subjects.autonomy_freedom[USA as usize], 5_000 + lost);
    let mut neutral = world();
    send(&mut neutral);
    let before = neutral.diplomacy.subjects.autonomy_freedom.clone();
    tick_attaches(&mut neutral);
    assert_eq!(neutral.diplomacy.subjects.autonomy_freedom, before);
    // Losing the subject relationship stops the effect without recalling the attaché.
    w.diplomacy.subjects.overlord[USA as usize] = None;
    let before = w.diplomacy.subjects.autonomy_freedom.clone();
    tick_attaches(&mut w);
    assert_eq!(w.diplomacy.subjects.autonomy_freedom, before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn backend_rules_batch_real_attache_autonomy_defines() {
    let Some((w, _)) = aoww_core::testkit::real_world(WarMode::None) else { return };
    assert_eq!((w.st.defines.attache_to_subject, w.st.defines.attache_to_overlord), (-0.05, 0.05));
}
