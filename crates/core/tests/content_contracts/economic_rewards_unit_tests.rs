use aoww_core::testkit::script;
#[test]
fn economic_rewards_transfer_existing_stock_and_set_live_factories() {
    let (mut w, _) = aoww_core::testkit::world(aoww_core::sim::WarMode::None);
    let source = 0;
    let target = 1;
    let tag = w.st.tag_lookup.iter().find(|(_, c)| **c == target).unwrap().0.clone();
    w.equipment.stockpiles[0][0] = 12;
    w.equipment.stockpiles[1][0] = 0;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("send_equipment = {{ equipment = infantry_equipment amount = 50 target = {tag} }}")),
        source,
    );
    assert_eq!(w.equipment.stockpiles[0][0], 0);
    assert_eq!(w.equipment.stockpiles[1][0], 12);
    let id = w.st.states[0].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ set_building_level = {{ type = arms_factory level = 7 instant_build = yes }} }}")),
        source,
    );
    assert_eq!(w.buildings.state_mil[0], 7);
    let before = w.buildings.state_mil[0];
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ set_building_level = {{ type = arms_factory level = 99 instant_build = no }} }}")),
        source,
    );
    assert_eq!(w.buildings.state_mil[0], before);
    assert!(w.event_queue.script_reward_failures.iter().any(|(c, key)| *c == source && key == "set_building_level"));
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{id} = {{ set_building_level = {{ type = arms_factory level = 99 instant_build = no }} }}")),
        source,
    );
    assert_eq!(w.event_queue.script_reward_failures.iter().filter(|(c, key)| *c == source && key == "set_building_level").count(), 1);
}
