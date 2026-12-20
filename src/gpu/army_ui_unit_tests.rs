use super::*;
use crate::sim::CountryId;

/// The armies section lays out its own buttons, so the panel's click
/// routing has something to hit.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn the_armies_section_lays_out_its_buttons() {
    let Some((mut world, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[crate::sim::Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(ger), name: "Test Army".into() })],
    );
    let army_id = world.army_command.armies.last().unwrap().id;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[crate::sim::Command::Army(crate::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(ger), name: "Test Group".into() })],
    );
    let group_id = world.army_command.army_groups.last().unwrap().id;
    let fra = data.tag("FRA").unwrap();
    let eng = data.tag("ENG").unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            crate::sim::Command::Army(crate::sim::ArmyCommand::CreateArmy { owner: CountryId(fra), name: "Foreign Army".into() }),
            crate::sim::Command::Army(crate::sim::ArmyCommand::CreateArmyGroup { owner: CountryId(fra), name: "Foreign Group".into() }),
        ],
    );
    let foreign_army_id = world.army_command.armies.last().unwrap().id;
    let foreign_group_id = world.army_command.army_groups.last().unwrap().id;
    // Both sides' battles belong to the panel; an unrelated battle does not.
    world.combat.tactics.land_tactics.fill(None);
    for province in 0..5 {
        world.combat.tactics.land_tactics[province] = Some(crate::land_tactics_runtime::BattleTacticState {
            attacker_country: if province < 3 { ger } else { fra },
            defender_country: if province == 3 { ger } else { eng },
            attacker_tactic: Some("tactic_basic_attack".into()),
            phase: if province == 1 {
                crate::land_tactics_runtime::PhaseName::Named("close_combat".into())
            } else {
                crate::land_tactics_runtime::PhaseName::Standard
            },
            ..Default::default()
        });
    }
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (mut ui, _windows) = super::super::new_ui(&dir, "simp_chinese");
    let view = crate::query::army_panel(&crate::query::RULES, &world, ger);
    assert!(!view.armies.iter().any(|a| a.id == foreign_army_id));
    assert!(!view.groups.iter().any(|g| g.id == foreign_group_id));
    assert_eq!(view.tactics.iter().map(|t| t.province).collect::<Vec<_>>(), vec![0, 1, 2, 3]);
    world.combat.tactics.land_tactics[0] = None;
    let armies = build_armies(&ui, &view);
    assert_eq!(armies.tactics.count_label, ui.loc.template("ENGINE_TACTICS_COUNT", &[("COUNT", "4")]));
    assert_eq!(armies.tactics.rows.len(), 3, "the display retains its three-row limit");
    assert!(armies.tactics.rows[0].contains(&ui.loc.resolve("tactic_basic_attack")));
    assert!(armies.tactics.rows[0].ends_with(&ui.loc.text("ENGINE_TACTIC_STANDARD")));
    assert!(armies.tactics.rows[1].ends_with(&ui.loc.resolve("close_combat")));
    assert!(!armies.generals.is_empty(), "Germany has recruited commanders");
    assert_eq!(armies.groups.len(), 1, "the country's own group is listed");
    assert!(armies.rows.iter().all(|row| row.group == "未編入集團軍"), "nothing is grouped yet");
    let mut canvas = Image::new(1600, 900);
    let seed_content = |ui: &mut Ui| {
        ui.hits.push(crate::assets::ui::Hit { name: "army_content".into(), rect: Rect { x: 500.0, y: 120.0, w: 700.0, h: 700.0 } });
    };
    seed_content(&mut ui);
    draw_armies(&mut ui, &mut canvas, &armies, None, None, None, 0, 0, 0, 0);
    for name in ["army_new", "group_new", &format!("army_add_{army_id}"), &format!("army_remove_{army_id}")] {
        assert!(ui.hits.iter().any(|h| h.name == name), "{name} has a click target");
    }
    assert!(ui.hits.iter().any(|h| h.name == format!("army_exercise_{army_id}")), "exercise has a click target");
    assert!(ui.hits.iter().any(|h| h.name == format!("army_rename_{army_id}")), "army rename has a click target");
    assert!(ui.hits.iter().any(|h| h.name == format!("group_rename_{group_id}")), "group rename has a click target");
    assert!(ui.hits.iter().any(|h| h.name == format!("army_group_{army_id}")), "an army can ask for its group");
    assert!(ui.hits.iter().any(|h| h.name == format!("group_marshal_{group_id}")), "a group can ask for its marshal");
    // The commander picker appears only while one is being chosen.
    seed_content(&mut ui);
    draw_armies(&mut ui, &mut canvas, &armies, None, None, None, 0, 0, 0, 0);
    assert!(!ui.hits.iter().any(|h| h.name.starts_with("army_pick_general_")));
    let first = armies.generals[0].0;
    seed_content(&mut ui);
    draw_armies(&mut ui, &mut canvas, &armies, Some(1), None, None, 0, 0, 0, 0);
    assert!(ui.hits.iter().any(|h| h.name == format!("army_pick_general_1_{first}")), "the picker lists a commander");
    assert!(ui.hits.iter().any(|h| h.name == "army_clear_general_1"), "the picker can dismiss a commander");
    if armies.generals.len() > 12 {
        assert!(ui.hits.iter().any(|h| h.name == "army_picker_next"));
        let last = armies.generals.last().unwrap().0;
        ui.clear_controls();
        seed_content(&mut ui);
        draw_armies(&mut ui, &mut canvas, &armies, Some(1), None, None, 0, armies.generals.len() - 12, 0, 0);
        assert!(ui.hits.iter().any(|h| h.name == format!("army_pick_general_1_{last}")), "later commanders are reachable");
    }
    // The group picker lists the army group; the marshal picker lists the
    // country's field marshals only.
    ui.clear_controls();
    seed_content(&mut ui);
    draw_armies(&mut ui, &mut canvas, &armies, None, Some(army_id), None, 0, 0, 0, 0);
    assert!(ui.hits.iter().any(|h| h.name == format!("army_pick_group_{army_id}_{group_id}")), "the group picker lists the group");
    ui.clear_controls();
    seed_content(&mut ui);
    draw_armies(&mut ui, &mut canvas, &armies, None, None, Some(group_id), 0, 0, 0, 0);
    assert!(ui.hits.iter().any(|h| h.name == format!("group_clear_marshal_{group_id}")), "the marshal picker can dismiss");
    if !armies.marshals.is_empty() {
        let fm = armies.marshals[0].0;
        assert!(
            ui.hits.iter().any(|h| h.name == format!("group_pick_marshal_{group_id}_{fm}")),
            "the marshal picker lists a field marshal"
        );
        let corps_only = armies.generals.iter().find(|(ci, _, _)| !armies.marshals.iter().any(|(mi, _, _)| mi == ci));
        if let Some((ci, _, _)) = corps_only {
            assert!(
                !ui.hits.iter().any(|h| h.name == format!("group_pick_marshal_{group_id}_{ci}")),
                "corps commanders are not marshal candidates"
            );
        }
    }
    // A long picker must expose later rows; otherwise new groups after
    // the eighth could never receive an army from this panel.
    let mut paged = armies.clone();
    for i in 0..9 {
        let mut group = paged.groups[0].clone();
        group.id = 100 + i;
        paged.groups.push(group);
    }
    let last_group = paged.groups.last().unwrap().id;
    for i in 0..7 {
        let mut row = paged.rows[0].clone();
        row.id = 200 + i;
        paged.rows.push(row);
    }
    let last_army = paged.rows.last().unwrap().id;
    ui.clear_controls();
    seed_content(&mut ui);
    draw_armies(&mut ui, &mut canvas, &paged, None, None, None, 7, 0, 0, 0);
    assert!(ui.hits.iter().any(|h| h.name == "army_list_prev"));
    assert!(ui.hits.iter().any(|h| h.name == "army_list_next"));
    assert!(ui.hits.iter().any(|h| h.name == format!("army_general_{last_army}")), "later armies remain manageable");
    ui.clear_controls();
    seed_content(&mut ui);
    draw_armies(&mut ui, &mut canvas, &paged, None, Some(army_id), None, 0, 0, 8, 0);
    assert!(ui.hits.iter().any(|h| h.name == "group_picker_prev"));
    assert!(ui.hits.iter().any(|h| h.name == "group_picker_next"));
    assert!(ui.hits.iter().any(|h| h.name == format!("army_pick_group_{army_id}_{last_group}")));
    ui.clear_controls();
    seed_content(&mut ui);
    draw_armies(&mut ui, &mut canvas, &paged, None, None, None, 0, 0, 0, 8);
    assert!(ui.hits.iter().any(|h| h.name == "group_list_prev"));
    assert!(ui.hits.iter().any(|h| h.name == "group_list_next"));
    assert!(ui.hits.iter().any(|h| h.name == format!("group_marshal_{last_group}")), "later groups remain manageable");
    if let Some(first_marshal) = paged.marshals.first().cloned() {
        for i in 0..9 {
            let mut marshal = first_marshal.clone();
            marshal.0 = 100 + i;
            paged.marshals.push(marshal);
        }
        let last_marshal = paged.marshals.last().unwrap().0;
        ui.clear_controls();
        seed_content(&mut ui);
        draw_armies(&mut ui, &mut canvas, &paged, None, None, Some(group_id), 0, 0, 8, 0);
        assert!(ui.hits.iter().any(|h| h.name == "marshal_picker_prev"));
        assert!(ui.hits.iter().any(|h| h.name == "marshal_picker_next"));
        assert!(ui.hits.iter().any(|h| h.name == format!("group_pick_marshal_{group_id}_{last_marshal}")));
    }
    // The owned view can still build and render after the World changes.
    let old_rows = build_armies(&ui, &view);
    assert_eq!(old_rows.tactics.count_label, armies.tactics.count_label);
    draw_tactics(&mut ui, &mut canvas, &old_rows.tactics);
    // A new query observes the new group and commander assignments.
    let general = view.commanders.iter().find(|c| !c.field_marshal).unwrap();
    let marshal = view.commanders.iter().find(|c| c.field_marshal).unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[
            crate::sim::Command::Army(crate::sim::ArmyCommand::SetArmyGeneral {
                owner: CountryId(ger),
                army_id,
                general: Some(general.id),
            }),
            crate::sim::Command::Army(crate::sim::ArmyCommand::SetGroupMarshal {
                owner: CountryId(ger),
                group_id,
                marshal: Some(marshal.id),
            }),
        ],
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[crate::sim::Command::Army(crate::sim::ArmyCommand::AddArmiesToGroup { owner: CountryId(ger), group_id, armies: vec![army_id] })],
    );
    let fresh_view = crate::query::army_panel(&crate::query::RULES, &world, ger);
    assert!(view.armies.iter().find(|a| a.id == army_id).unwrap().group_name.is_none(), "the previous view keeps its values");
    let armies = build_armies(&ui, &fresh_view);
    assert_eq!(armies.rows.iter().find(|row| row.id == army_id).unwrap().general, ui.loc.resolve(&general.name_key));
    assert_eq!(armies.groups[0].marshal, ui.loc.resolve(&marshal.name_key));
    assert!(armies.generals.iter().find(|(id, _, _)| *id == general.id).unwrap().2.ends_with("Test Army"));
    assert!(armies.generals.iter().find(|(id, _, _)| *id == marshal.id).unwrap().2.ends_with("Test Group"));
    assert_eq!(armies.tactics.count_label, ui.loc.template("ENGINE_TACTICS_COUNT", &[("COUNT", "3")]));
    assert_eq!(armies.rows.iter().find(|row| row.id == army_id).unwrap().group, "Test Group", "the row names its group");
    let expected = match fresh_view.groups[0].army_capacity {
        Some(capacity) => format!("軍團 1/{capacity}"),
        None => "軍團 1".to_owned(),
    };
    assert_eq!(armies.groups[0].armies_label, expected, "the group counts its member");
}

#[test]
fn draw_armies_emits_medal_award_and_promote_leader_hits() {
    let mut ui = Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc::load(std::path::Path::new("."), "english"),
    );
    let armies = Armies {
        rows: Vec::new(),
        groups: Vec::new(),
        generals: vec![(42, "Rommel".into(), "4/3/2/1".into())],
        marshals: Vec::new(),
        tactics: Tactics { count_label: String::new(), rows: Vec::new() },
    };
    let mut canvas = Image::new(1600, 900);
    let content_rect = Rect { x: 500.0, y: 120.0, w: 700.0, h: 700.0 };

    ui.hits.push(crate::assets::ui::Hit { name: "army_content".into(), rect: content_rect });
    draw_armies(&mut ui, &mut canvas, &armies, None, None, None, 0, 0, 0, 0);
    assert!(ui.hits.iter().any(|h| h.name == "army_medal_award"));
    assert!(!ui.hits.iter().any(|h| h.name.starts_with("army_promote_leader_")));
    assert!(!ui.hits.iter().any(|h| h.name.starts_with("army_pick_general_")));

    ui.hits.clear();
    ui.hits.push(crate::assets::ui::Hit { name: "army_content".into(), rect: content_rect });
    draw_armies(&mut ui, &mut canvas, &armies, Some(7), None, None, 0, 0, 0, 0);
    assert!(ui.hits.iter().any(|h| h.name == "army_medal_award"));
    assert!(ui.hits.iter().any(|h| h.name == "army_pick_general_7_42"));
    assert!(ui.hits.iter().any(|h| h.name == "army_promote_leader_42"));
}
