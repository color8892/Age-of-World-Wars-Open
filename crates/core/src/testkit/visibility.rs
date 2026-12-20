use crate::{
    ideas_data::IdeaDef,
    sim::{WarMode, World},
};
use std::sync::Arc;
pub fn fixture() -> World {
    let data = crate::testkit::grid_data(24, 3, &["AAA", "BBB", "CCC", "DDD"], 2, 4);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(24, 3, 0)), &data, WarMode::None, 1.0);
    for ideas in &mut w.politics.ideas {
        ideas.clear();
    }
    w.people.country_leaders.fill(None);
    w.politics.ideology.fill(crate::country_ai::Ideology::Neutrality);
    w
}
pub fn idea(w: &mut World, owner: u16, id: &str, modifiers: &[(&str, f32)]) {
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).idea_data).ideas.insert(
        id.into(),
        IdeaDef { modifiers: modifiers.iter().map(|&(key, value)| (key.into(), value)).collect(), ..Default::default() },
    );
    w.politics.ideas[owner as usize].push(id.into());
}

pub fn factors(w: &mut World, owner: u16, id: &str, amount: f32) {
    idea(
        w,
        owner,
        id,
        &[
            ("civilian_intel_factor", amount),
            ("army_intel_factor", amount),
            ("navy_intel_factor", amount),
            ("airforce_intel_factor", amount),
        ],
    );
}
