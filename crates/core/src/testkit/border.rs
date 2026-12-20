pub const TAGS: [&str; 4] = ["GER", "FRA", "ENG", "USA"];
pub const GER: u16 = 0;
pub const FRA: u16 = 1;
use crate::sim::{WarMode, World};
use std::sync::Arc;
/// A state of each country (indices) and their game ids.
pub fn states(w: &World) -> (usize, usize) {
    let of = |c: u16| (0..w.st.states.len()).find(|&i| w.state_owner[i] == c).unwrap();
    (of(GER), of(FRA))
}
pub fn script(text: &str) -> crate::pdx::Script {
    crate::pdx::Script::from_block(&crate::pdx::parse(text).0, &Default::default())
}
pub fn battlefield_province(w: &World, state: usize) -> u32 {
    w.war
        .conflicts
        .border_wars
        .iter()
        .flat_map(|war| [&war.attacker, &war.defender])
        .find(|side| side.state as usize == state)
        .and_then(|side| side.battle_provinces.first().copied())
        .unwrap_or(w.st.states[state].provinces[0])
}
pub fn leaders_world() -> World {
    use crate::characters::{Character, Leader};
    let mut data = crate::testkit::grid_data(24, 6, &TAGS, 2, 2);
    for (index, (owner, skill, attack, defense, rank)) in [
        (GER, 2, 1, 1, "corps_commander"),
        (GER, 5, 5, 3, "corps_commander"),
        (GER, 8, 8, 8, "field_marshal"),
        (FRA, 3, 1, 2, "corps_commander"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("test_border_general_{index}");
        data.characters.by_id.insert(id.clone(), index as u32);
        data.characters.characters.push(Character {
            id: id.clone(),
            leader: Some(Leader { rank: rank.into(), skill, attack_skill: attack, defense_skill: defense, ..Default::default() }),
            ..Default::default()
        });
        data.history[owner as usize].recruited_characters.push(id);
    }
    crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 6, 0)), &data, WarMode::None, 1.0)
}
pub fn start_scored(w: &mut World, score: &str) -> (usize, usize) {
    let (a, d) = states(w);
    let (ia, id) = (w.st.states[a].id, w.st.states[d].id);
    crate::script::effect_dispatch::run_effects(
        w,
        &script(&format!(
            "start_border_war = {{ change_state_after_war = no minimum_duration_in_days = 100 attacker = {{ state = {ia} leader_score = {{ {score} }} }} defender = {{ state = {id} }} }}"
        )),
        GER,
    );
    (a, d)
}
