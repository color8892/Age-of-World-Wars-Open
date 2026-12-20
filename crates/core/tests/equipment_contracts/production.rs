//! Player picker, command and reset share exact anonymous production admission.
use aoww_core::sim::equipment_designs::set_production_design;
use aoww_core::sim::{Command, CountryId, EquipmentType, NONE, WarMode, World};
use std::sync::Arc;

fn fixture(condition: &str) -> World {
    static SEQUENCE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let temp = std::env::temp_dir();
    let root = temp.join(format!("aoww-admission-{}-{}", std::process::id(), SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    assert!(root.starts_with(&temp));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("models.txt"),
        format!(
            "equipments={{
        infantry_equipment={{is_archetype=yes build_cost_ic=0.5}}
        infantry_equipment_1={{archetype=infantry_equipment year=1936}}
        artillery_equipment={{is_archetype=yes build_cost_ic=4}}
        artillery_equipment_1={{archetype=artillery_equipment year=1939 {condition}}}
        train_equipment={{is_archetype=yes build_cost_ic=50 type=train}}
        train_equipment_1={{archetype=train_equipment year=1936}}
    }}"
        ),
    )
    .unwrap();
    let st = Arc::make_mut(&mut w.st);
    st.equipment = Arc::new(aoww_core::equipment::load(&root).unwrap());
    st.tech = Arc::new(aoww_core::tech::TechData {
        techs: ["infantry_equipment_1", "artillery_equipment_1", "train_equipment_1"]
            .into_iter()
            .map(|id| aoww_core::tech::Technology { id: id.into(), enables: vec![id.into()], ..Default::default() })
            .collect(),
        ..Default::default()
    });
    std::fs::remove_dir_all(root).unwrap();
    w.research.researched.iter_mut().for_each(|r| *r = vec![true; 3]);
    w.production.production_lines.iter_mut().for_each(Vec::clear);
    w.production.production_manual.fill(false);
    w.commerce.equipment_market.licenses.clear();
    w
}

fn effects(w: &mut World, text: &str) {
    let (b, e) = aoww_core::pdx::parse(text);
    assert!(e.is_empty());
    aoww_core::script::effect_dispatch::run_effects(w, &aoww_core::pdx::Script::from_block(&b, &Default::default()), 0);
}

#[test]
fn production_picker_and_command_reject_locked_unknown_and_nonexistent_retools_atomically() {
    for condition in ["", "can_be_produced={unresolved_native_gate=yes}"] {
        let mut w = fixture(condition);
        w.research.researched[0][1] = !condition.is_empty();
        w.research.researched[0][2] = false;
        for kind in [EquipmentType::Artillery, EquipmentType::Train] {
            let before = aoww_core::testkit::world_bytes(&w);
            aoww_core::testkit::diplomacy::apply(
                &mut w,
                &Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
                    owner: CountryId(0),
                    equipment_type: kind,
                    factories: 1,
                }),
            );
            assert_eq!(aoww_core::testkit::world_bytes(&w), before);
        }
        aoww_core::testkit::diplomacy::apply(
            &mut w,
            &Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
                owner: CountryId(0),
                equipment_type: EquipmentType::InfantryWeapons,
                factories: 1,
            }),
        );
        let line = w.production.production_lines[0][0].id;
        for id in [line, u32::MAX] {
            let before = aoww_core::testkit::world_bytes(&w);
            aoww_core::testkit::diplomacy::apply(
                &mut w,
                &Command::Economy(aoww_core::sim::EconomyCommand::SetProductionLine {
                    owner: CountryId(0),
                    line_id: id,
                    equipment_type: EquipmentType::Artillery,
                    factories: 1,
                }),
            );
            assert_eq!(aoww_core::testkit::world_bytes(&w), before);
        }
        w.production.next_line_id = u32::MAX;
        let before = aoww_core::testkit::world_bytes(&w);
        aoww_core::testkit::diplomacy::apply(
            &mut w,
            &Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
                owner: CountryId(0),
                equipment_type: EquipmentType::InfantryWeapons,
                factories: 1,
            }),
        );
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "ID exhaustion rejects before enabling manual production");
    }
}

#[test]
fn production_reset_cannot_erase_a_named_line_until_an_anonymous_model_is_admitted() {
    let mut w = fixture("");
    effects(&mut w, "create_equipment_variant={name=ExistingGun type=artillery_equipment_1 allow_without_tech=yes}");
    let model = w.equipment.equipment_designs[0].last().unwrap().id;
    let line = aoww_core::sim::equipment_designs::add_design_production(&mut w, CountryId(0), model, 1, 0.5, None, true).unwrap();
    w.research.researched[0][1] = false;
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(set_production_design(&mut w, CountryId(0), line, 0).is_err());
    aoww_core::testkit::diplomacy::apply(
        &mut w,
        &Command::Economy(aoww_core::sim::EconomyCommand::SetProductionDesign { owner: CountryId(0), line_id: line, design_id: 0 }),
    );
    assert_eq!(aoww_core::testkit::world_bytes(&w), before, "no progress, design, conversion or manual-state mutation");
    w.research.researched[0][1] = true;
    w.countries.country_mods[0].production_start_efficiency = 0.5;
    set_production_design(&mut w, CountryId(0), line, 0).unwrap();
    assert_eq!(w.production.production_lines[0][0].efficiency, 150);
    assert_eq!(w.production.production_lines[0][0].design_id, 0);
    assert_eq!(w.production.production_lines[0][0].progress, 0);
    assert_eq!(aoww_core::sim::equipment_designs::line_profile(&w, 0, &w.production.production_lines[0][0]).0, 400);
}

#[test]
fn player_edits_reject_overallocation_without_partial_changes() {
    use aoww_core::sim::{CommandError, EconomyCommand, world_commands::try_apply_command};
    let mut w = fixture("");
    let capacity = aoww_core::sim::cmd_economy::military_factory_counts(&w)[0];
    assert!(capacity > 0);
    let add = |factories| {
        Command::Economy(EconomyCommand::AddProductionLine {
            owner: CountryId(0),
            equipment_type: EquipmentType::InfantryWeapons,
            factories,
        })
    };
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(matches!(try_apply_command(&mut w, &add(capacity + 1)), Err(CommandError::Insufficient("military factories"))));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    try_apply_command(&mut w, &add(capacity)).unwrap();
    let line_id = w.production.production_lines[0][0].id;
    let set = |factories| {
        Command::Economy(EconomyCommand::SetProductionLine {
            owner: CountryId(0),
            line_id,
            equipment_type: EquipmentType::InfantryWeapons,
            factories,
        })
    };
    let before = aoww_core::testkit::world_bytes(&w);
    assert!(matches!(try_apply_command(&mut w, &set(capacity + 1)), Err(CommandError::Insufficient("military factories"))));
    assert_eq!(aoww_core::testkit::world_bytes(&w), before);
    try_apply_command(&mut w, &set(capacity - 1)).unwrap();
    assert_eq!(w.production.production_lines[0][0].factories, capacity - 1);
}

#[test]
fn explicit_commands_cannot_overassign_and_can_repair_old_lines() {
    let mut w = fixture("");
    let owner = 0;
    let capacity = aoww_core::sim::cmd_economy::military_factory_counts(&w)[0];
    assert!(capacity > 0);
    w.production.production_lines[0].clear();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(owner),
            equipment_type: EquipmentType::InfantryWeapons,
            factories: u32::MAX,
        })],
    );
    let id = w.production.production_lines[0][0].id;
    assert_eq!(w.production.production_lines[0][0].factories, capacity);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
            owner: CountryId(owner),
            equipment_type: EquipmentType::Artillery,
            factories: 10,
        })],
    );
    assert_eq!(w.production.production_lines[0][1].factories, 0);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetProductionLine {
            owner: CountryId(owner),
            line_id: id,
            equipment_type: EquipmentType::InfantryWeapons,
            factories: u32::MAX,
        })],
    );
    assert_eq!(w.production.production_lines[0][0].factories, capacity);
    // An old save or territorial loss may already be overallocated.
    w.production.production_lines[0][0].factories = capacity + 20;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetProductionLine {
            owner: CountryId(owner),
            line_id: id,
            equipment_type: EquipmentType::InfantryWeapons,
            factories: capacity + 30,
        })],
    );
    assert_eq!(w.production.production_lines[0][0].factories, capacity + 20);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetProductionLine {
            owner: CountryId(owner),
            line_id: id,
            equipment_type: EquipmentType::InfantryWeapons,
            factories: 0,
        })],
    );
    assert_eq!(w.production.production_lines[0][0].factories, 0);
    let second = w.production.production_lines[0][1].id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(aoww_core::sim::EconomyCommand::SetProductionLine {
            owner: CountryId(owner),
            line_id: second,
            equipment_type: EquipmentType::Artillery,
            factories: capacity,
        })],
    );
    assert_eq!(w.production.production_lines[0][1].factories, capacity);
    let before = w.production.production_lines.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Economy(aoww_core::sim::EconomyCommand::SetProductionLine {
                owner: CountryId(NONE),
                line_id: id,
                equipment_type: EquipmentType::Tanks,
                factories: 10,
            }),
            Command::Economy(aoww_core::sim::EconomyCommand::AddProductionLine {
                owner: CountryId(NONE),
                equipment_type: EquipmentType::Tanks,
                factories: 10,
            }),
        ],
    );
    assert_eq!(w.production.production_lines, before);
}
