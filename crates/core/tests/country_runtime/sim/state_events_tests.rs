//! Real-data regression cases for the German annexation paths: Anschluss, the Sudetenland and
//! Danzig. They run the installed focuses and events and check whole-state transfer, province
//! control, cores, claims, buildings and the save. See docs/country.md#claude-state-events.
use super::Command;
use super::CountryId;
use super::WarMode;
use super::World;
use aoww_core::script::test_runtime::fire_hourly_events;
use aoww_core::testkit::scenarios::complete_focus_by_id;
use aoww_core::testkit::scenarios::completed_focus;

use crate::testkit::script;

fn world() -> Option<(World, &'static crate::game_data::GameData)> {
    crate::testkit::real_world(WarMode::None)
}

/// Completes a German focus the way the game does (reward, events), skipping prerequisites and time.
fn complete(w: &mut World, ger: u16, focus: &str) {
    w.focus.manual[ger as usize] = true;
    let tree = w.st.focus_tree[ger as usize].unwrap();
    w.focus.done[ger as usize] = vec![false; w.st.focus.trees[tree].focuses.len()];
    complete_focus_by_id(w, ger, focus);
    assert!(completed_focus(w, ger, focus), "{focus}");
}

/// Fires the queued event `id` for `country` and answers it as that (human) country.
fn answer(w: &mut World, country: u16, id: &str, option: u16) {
    let e = w.st.events.index[id];
    w.focus.manual[country as usize] = true;
    let hour = w
        .event_queue
        .pending_hourly_events
        .iter()
        .find(|p| p.1 == e && p.2 == country)
        .unwrap_or_else(|| panic!("{id} was not sent to {}", w.st.tags[country as usize]))
        .0;
    w.day = (hour / 24) as u32;
    fire_hourly_events(w, hour);
    assert_eq!(w.event_queue.player_events[country as usize].front().map(|p| p.0), Some(e), "expected {id}");
    let _ = crate::sim::world_commands::apply_commands(
        w,
        &[Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(country), option })],
    );
}

fn state(w: &World, id: u32) -> usize {
    w.st.states.iter().position(|s| s.id == id).unwrap_or_else(|| panic!("state {id}"))
}

/// What a transfer must keep: the state's buildings, and each land province's control.
struct Snapshot {
    owners: Vec<u16>,
    controller: Vec<u16>,
    buildings: (Vec<i32>, Vec<i32>, Vec<i32>),
}

impl Snapshot {
    fn of(w: &World) -> Snapshot {
        Snapshot {
            owners: w.state_owner.iter().map(|o| o.raw()).collect(),
            controller: w.controller.iter().map(|c| c.raw()).collect(),
            buildings: (w.buildings.state_civ.clone(), w.buildings.state_mil.clone(), w.buildings.state_dock.clone()),
        }
    }

    /// Exactly the states in `moved` changed hands, to `to`, with every land province and building.
    fn assert_moved(&self, w: &World, moved: &[u32], to: u16) {
        let indices: Vec<usize> = moved.iter().map(|&id| state(w, id)).collect();
        for &i in &indices {
            assert_eq!(w.state_owner[i], to, "state {}", w.st.states[i].id);
            for &p in &w.st.states[i].provinces {
                if w.st.is_land(p as usize) {
                    assert_eq!(w.controller[p as usize], to, "province {p} of state {}", w.st.states[i].id);
                }
            }
        }
        for (i, &old) in self.owners.iter().enumerate() {
            if !indices.contains(&i) {
                assert_eq!(w.state_owner[i], old, "state {} should not have moved", w.st.states[i].id);
            }
        }
        let owned: Vec<usize> = indices.clone();
        for (p, &old) in self.controller.iter().enumerate() {
            let in_moved = w.st.states.iter().enumerate().any(|(i, s)| owned.contains(&i) && s.provinces.contains(&(p as u32)));
            if !in_moved {
                assert_eq!(w.controller[p], old, "province {p} should not have changed hands");
            }
        }
        assert_eq!(
            (&w.buildings.state_civ, &w.buildings.state_mil, &w.buildings.state_dock),
            (&self.buildings.0, &self.buildings.1, &self.buildings.2),
            "buildings stay with the states"
        );
    }
}

fn round_trips(w: &World, name: &str) {
    let path = std::path::Path::new("target/test_saves").join(format!("state-events-{name}-{}.aoww", std::process::id()));
    std::fs::create_dir_all("target/test_saves").unwrap();
    let saved = w.clone();
    crate::sim::save_state::save_to(&saved, &path).unwrap();
    let (mut loaded, _) = world().unwrap();
    crate::sim::save_state::load_from(&mut loaded, &path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(loaded.state_owner, w.state_owner);
    assert_eq!(loaded.controller, w.controller);
    assert_eq!(loaded.state_grid.state_cores, w.state_grid.state_cores);
    assert_eq!(crate::sim::world_day::checksum(&loaded), crate::sim::world_day::checksum(w));
}

const AUSTRIA: [u32; 6] = [4, 152, 153, 848, 975, 976];

fn has_core(w: &World, id: u32, country: u16) -> bool {
    w.state_grid.state_cores[state(w, id)].contains(&country)
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn anschluss_annexes_all_austrian_states_when_austria_accepts() {
    let Some((mut w, data)) = world() else { return };
    let (ger, aus) = (data.tag("GER").unwrap(), data.tag("AUS").unwrap());
    let before = Snapshot::of(&w);
    for id in AUSTRIA {
        assert_eq!(w.state_owner[state(&w, id)], aus, "Austria holds state {id} at the start");
        assert!(!has_core(&w, id, ger), "Germany has no core on state {id} yet");
    }
    complete(&mut w, ger, "GER_anschluss");
    // germany.28 asks Austria; accepting sends germany.4 to Germany, whose option annexes the country.
    answer(&mut w, aus, "germany.28", 0);
    assert!(w.alive[aus as usize], "nothing is annexed until Germany answers germany.4");
    answer(&mut w, ger, "germany.4", 0);
    before.assert_moved(&w, &AUSTRIA, ger);
    assert!(!w.alive[aus as usize]);
    for id in AUSTRIA {
        assert!(has_core(&w, id, ger), "germany.4 adds a German core to state {id}");
        assert!(has_core(&w, id, aus), "the Austrian core stays");
    }
    assert_eq!(crate::script::conditions::trigger(&w, &script("has_country_flag = AUS_annexed"), ger), Some(true));
    round_trips(&w, "anschluss");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn austria_refusing_the_anschluss_gives_germany_a_war_goal_and_nothing_moves() {
    let Some((w0, data)) = world() else { return };
    let (ger, aus) = (data.tag("GER").unwrap(), data.tag("AUS").unwrap());
    // germany.29 offers Germany the choice; the first option creates the war goal, the second does not.
    for (choice, goal) in [(0u16, true), (1, false)] {
        let mut w = w0.clone();
        let before = Snapshot::of(&w);
        complete(&mut w, ger, "GER_anschluss");
        answer(&mut w, aus, "germany.28", 1);
        answer(&mut w, ger, "germany.29", choice);
        before.assert_moved(&w, &[], ger);
        assert!(w.alive[aus as usize]);
        assert_eq!(w.statecraft.war_goals.wargoals[ger as usize].contains(&aus), goal, "choice {choice}");
        assert!(!w.wars.at_war(ger, aus), "a war goal is not a war");
    }
}

const SUDETENLAND: [u32; 3] = [69, 972, 74];

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_munich_chain_hands_germany_the_sudetenland_states_whole() {
    let Some((mut w, data)) = world() else { return };
    let (ger, cze, eng, fra) = (data.tag("GER").unwrap(), data.tag("CZE").unwrap(), data.tag("ENG").unwrap(), data.tag("FRA").unwrap());
    let before = Snapshot::of(&w);
    for id in SUDETENLAND {
        assert_eq!(w.state_owner[state(&w, id)], cze);
        assert!(!has_core(&w, id, ger));
    }
    complete(&mut w, ger, "GER_demand_sudetenland");
    // Historical outcome: the demand goes to Britain, then France, then Czechoslovakia.
    answer(&mut w, eng, "germany.40", 0);
    answer(&mut w, fra, "germany.41", 0);
    answer(&mut w, cze, "germany.46", 0);
    before.assert_moved(&w, &[], ger);
    // Czechoslovakia's agreement sends germany.50 to Germany, whose option takes the states.
    answer(&mut w, ger, "germany.50", 0);
    before.assert_moved(&w, &SUDETENLAND, ger);
    for id in SUDETENLAND {
        assert!(has_core(&w, id, ger) && has_core(&w, id, cze), "state {id} is a core of both");
    }
    assert!(w.alive[cze as usize], "Czechoslovakia goes on without the border states");
    round_trips(&w, "sudeten");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn czechoslovakia_refusing_the_demand_keeps_its_states_and_gives_a_war_goal() {
    let Some((w0, data)) = world() else { return };
    let (ger, cze, eng, fra) = (data.tag("GER").unwrap(), data.tag("CZE").unwrap(), data.tag("ENG").unwrap(), data.tag("FRA").unwrap());
    for (choice, goal) in [(0u16, true), (1, false)] {
        let mut w = w0.clone();
        let before = Snapshot::of(&w);
        complete(&mut w, ger, "GER_demand_sudetenland");
        answer(&mut w, eng, "germany.40", 0);
        answer(&mut w, fra, "germany.41", 0);
        answer(&mut w, cze, "germany.46", 1);
        answer(&mut w, ger, "germany.49", choice);
        before.assert_moved(&w, &[], ger);
        assert_eq!(w.statecraft.war_goals.wargoals[ger as usize].contains(&cze), goal, "choice {choice}");
        assert!(!w.wars.at_war(ger, cze));
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn danzig_and_its_neighbour_state_pass_to_germany_when_poland_gives_in() {
    let Some((mut w, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let before = Snapshot::of(&w);
    for id in [85, 807] {
        assert_eq!(w.state_owner[state(&w, id)], pol);
        assert!(!has_core(&w, id, ger));
    }
    // The focus removes German claims on states 86 and 762 once the matter is settled.
    for id in [86u32, 762] {
        let i = state(&w, id);
        w.state_grid.state_claims[i].push(ger);
    }
    complete(&mut w, ger, "GER_danzig_or_war");
    answer(&mut w, pol, "germany.86", 0);
    before.assert_moved(&w, &[], ger);
    answer(&mut w, ger, "germany.87", 0);
    before.assert_moved(&w, &[85, 807], ger);
    for id in [85u32, 807] {
        assert!(has_core(&w, id, ger) && has_core(&w, id, pol), "state {id}");
    }
    for id in [86u32, 762] {
        assert!(!w.state_grid.state_claims[state(&w, id)].contains(&ger), "the claim on {id} is dropped");
    }
    assert!(w.alive[pol as usize]);
    round_trips(&w, "danzig");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn poland_refusing_danzig_keeps_it_and_gives_germany_a_war_goal() {
    let Some((w0, data)) = world() else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    for (choice, goal) in [(0u16, true), (1, false)] {
        let mut w = w0.clone();
        let before = Snapshot::of(&w);
        complete(&mut w, ger, "GER_danzig_or_war");
        answer(&mut w, pol, "germany.86", 1);
        answer(&mut w, ger, "germany.88", choice);
        before.assert_moved(&w, &[], ger);
        assert_eq!(w.statecraft.war_goals.wargoals[ger as usize].contains(&pol), goal, "choice {choice}");
        assert!(!w.wars.at_war(ger, pol));
    }
}
