use aoww_world::{World, state::division_template::DivisionTemplate, template_of};
pub fn reinforcement_order(world: &World, list: &[usize]) -> Vec<usize> {
    // Higher priority first, ties by division id (unique).
    let mut list = list.to_vec();
    list.sort_by_key(|&i| {
        let Some(d) = world.divisions.get(i) else {
            return (std::cmp::Reverse(DivisionTemplate::PRIORITY_NORMAL), u32::MAX);
        };
        (std::cmp::Reverse(template_of(&world.training_state.templates, d).map_or(DivisionTemplate::PRIORITY_NORMAL, |t| t.priority)), d.id)
    });
    list
}

/// Largest affordable gain for monotone equipment and manpower costs.
pub fn funded_gain(add: i32, funded: impl Fn(i32) -> bool) -> i32 {
    let (mut low, mut high) = (0, add);
    while low < high {
        let mid = (low + high + 1) / 2;
        if funded(mid) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    low
}
