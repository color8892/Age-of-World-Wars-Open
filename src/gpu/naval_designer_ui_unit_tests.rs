use super::*;
use crate::sim::{WarMode, World};

fn fixture() -> Option<(World, u16, NavalUi)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let owner = data.tag("GER").unwrap();
    std::sync::Arc::make_mut(&mut w.st).installed_dlcs.insert("Man the Guns".into());
    w.research.researched[owner as usize].fill(true);
    // Direct fixture grants must refresh the same serialized totals that
    // loading rebuilds from researched membership.
    crate::testkit::refresh_fixture_technology_totals(&mut w, owner);
    w.experience.navy_experience[owner as usize] = w.st.defines.branch_experience_caps[0];
    let q = NavalDesignerQueries::new(&w, owner);
    let mut state = NavalUi::open(&q);
    state.click(&q, "naval_hull_ship_hull_light_1").unwrap();
    state.name = "GUI destroyer".into();
    state.click(&q, "naval_slot_fixed_ship_battery_slot").unwrap();
    state.click(&q, "naval_module_pick_ship_light_battery_1").unwrap();
    Some((w, owner, state))
}
fn mio_fixture() -> Option<(World, u16, NavalUi)> {
    let (mut w, owner, state) = fixture()?;
    let st = std::sync::Arc::make_mut(&mut w.st);
    std::sync::Arc::make_mut(&mut st.defines).mio_design_team_change_xp_cost = 7.0;
    let mut data = st.mio.as_ref().clone();
    let (never, _) = crate::pdx::parse("always = no");
    for org in &mut data.organizations {
        org.available = Some(crate::pdx::Script::from_block(&never, &Default::default()));
    }
    let base = data.organizations.len() as u16;
    for i in 0..10 {
        let token = format!("parallel_navy_{i}");
        data.by_token.insert(token.clone(), base + i);
        data.organizations.push(crate::mio::MioDef {
            token,
            name: Some(format!("Naval organization {i}")),
            equipment_type: vec!["naval".into()],
            initial_trait: Some(crate::mio::MioTrait {
                equipment_bonus: vec![("lg_attack".into(), 0.1 * (i + 1) as f32), ("resources".into(), -0.1)],
                ..Default::default()
            }),
            ..Default::default()
        });
    }
    for (suffix, equipment) in [("tanks", "armor"), ("foreign", "naval")] {
        let index = data.organizations.len() as u16;
        let token = format!("parallel_navy_{suffix}");
        data.by_token.insert(token.clone(), index);
        data.organizations.push(crate::mio::MioDef { token, equipment_type: vec![equipment.into()], ..Default::default() });
    }
    st.mio = std::sync::Arc::new(data);
    w.production.mio.mios.extend((base..base + 11).map(|org| crate::sim::MioInstance {
        country: owner,
        org,
        policy_initialized: true,
        ..Default::default()
    }));
    w.production.mio.mios.push(crate::sim::MioInstance {
        country: if owner == 0 { 1 } else { 0 },
        org: base + 11,
        policy_initialized: true,
        ..Default::default()
    });
    w.production.mio.mios.sort_by_key(|m| (m.country, m.org));
    Some((w, owner, state))
}
fn apply(w: &mut World, owner: u16, action: &Action) {
    if let Ok(Some(command)) = crate::player::plan(w, owner, action) {
        let _ = aoww_core::sim::world_commands::apply_commands(w, &[command]);
    }
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn player_ui_naval_obsolete_toggle_targets_owned_source_and_keeps_draft() {
    let Some((mut w, owner, mut state)) = fixture() else {
        return;
    };
    let parent = save(&mut w, owner, &mut state);
    state.click(&NavalDesignerQueries::new(&w, owner), &format!("naval_parent_{}::{}", parent.hull, parent.name)).unwrap();
    let before = crate::testkit::world_bytes(&w);
    let name = state.name.clone();
    let action = state.click(&NavalDesignerQueries::new(&w, owner), "naval_obsolete").unwrap().unwrap();
    assert!(matches!(&action, Action::NavalDesignObsolete { design, obsolete: true } if *design == parent.id));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    apply(&mut w, owner, &action);
    assert!(w.naval.designs[owner as usize].iter().find(|d| d.id == parent.id).unwrap().obsolete);
    let action = state.click(&NavalDesignerQueries::new(&w, owner), "naval_obsolete").unwrap().unwrap();
    assert!(matches!(&action, Action::NavalDesignObsolete { design, obsolete: false } if *design == parent.id));
    apply(&mut w, owner, &action);
    assert!(!w.naval.designs[owner as usize].iter().find(|d| d.id == parent.id).unwrap().obsolete);
    assert_eq!(state.name, name, "source metadata changes preserve the staged derived design");
    let foreign = if owner == 0 { 1 } else { 0 };
    assert!(state.click(&NavalDesignerQueries::new(&w, foreign), "naval_obsolete").is_err());
}
fn save(w: &mut World, owner: u16, state: &mut NavalUi) -> crate::sim::naval_construction::NavalDesign {
    let before = crate::testkit::world_bytes(w);
    let xp = w.experience.navy_experience[owner as usize];
    let count = w.naval.designs[owner as usize].len();
    let q = NavalDesignerQueries::new(w, owner);
    let preview = state.preview(&q);
    assert!(preview.blocker.is_none(), "{:?}", preview.blocker);
    let action = state.click(&q, "naval_save").unwrap().unwrap();
    assert_eq!(crate::testkit::world_bytes(w), before, "draft selection, preview and command creation are read-only");
    apply(w, owner, &action);
    assert_eq!(w.naval.designs[owner as usize].len(), count + 1);
    assert_eq!(w.experience.navy_experience[owner as usize], xp - preview.xp_cost.unwrap());
    let design = w.naval.designs[owner as usize].last().unwrap().clone();
    assert_eq!(design.name, state.name.trim());
    design
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn parallel_projects_naval_gui_creates_derives_prices_mio_and_saves_usable_models() {
    let Some((mut w, owner, mut state)) = mio_fixture() else {
        return;
    };
    let unassigned = state.preview(&NavalDesignerQueries::new(&w, owner));
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_mio_pick_parallel_navy_0").unwrap();
    let assigned = state.preview(&NavalDesignerQueries::new(&w, owner));
    assert_eq!(assigned.xp_cost.unwrap() - unassigned.xp_cost.unwrap(), 700);
    assert!(assigned.stats.as_ref().unwrap().lg_attack > unassigned.stats.as_ref().unwrap().lg_attack);
    assert!(assigned.resources["steel"] < unassigned.resources["steel"]);
    let selected_org = w.st.mio.by_token["parallel_navy_0"];
    let foreign_org = w.st.mio.by_token["parallel_navy_foreign"];
    // Removing another country's idle instance shifts runtime indices. A
    // draft retains its token and resolves the correct live instance anew.
    w.production.mio.mios.retain(|m| m.org != foreign_org);
    let Action::NavalDesign { mio: Some(mio), .. } = state.command(&NavalDesignerQueries::new(&w, owner)).unwrap() else {
        panic!("the selected team must be submitted");
    };
    assert_eq!(w.production.mio.mios[mio as usize].org, selected_org);
    assert_eq!(w.production.mio.mios[mio as usize].country, owner);
    let parent = save(&mut w, owner, &mut state);
    state.click(&NavalDesignerQueries::new(&w, owner), &format!("naval_parent_{}::{}", parent.hull, parent.name)).unwrap();
    assert_eq!(state.source.as_deref(), Some(parent.name.as_str()));
    assert_eq!(state.mio.as_deref(), Some("parallel_navy_0"));
    assert_eq!(state.preview(&NavalDesignerQueries::new(&w, owner)).xp_cost, Some(0));
    let same = save(&mut w, owner, &mut state);
    assert_eq!(same.modules, parent.modules);
    assert_eq!(same.snapshot, parent.snapshot);
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_reset").unwrap();
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_slot_fixed_ship_torpedo_slot").unwrap();
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_module_pick_ship_torpedo_1").unwrap();
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_mio_pick_parallel_navy_1").unwrap();
    let switched = save(&mut w, owner, &mut state);
    assert_ne!(switched.id, parent.id);
    assert_eq!(switched.snapshot.design_org, Some(w.st.mio.by_token["parallel_navy_1"]));
    assert_eq!(w.naval.designs[owner as usize].iter().find(|d| d.id == parent.id).unwrap().snapshot, parent.snapshot);
    assert_eq!(w.naval.designs[owner as usize].iter().find(|d| d.id == parent.id).unwrap().modules, parent.modules);
    let yard = crate::query::presentation::naval_yard(&crate::query::RULES, &w, owner);
    assert!(yard.designs.iter().any(|d| d.hull == switched.hull && d.variant.as_deref() == Some(switched.name.as_str())));
    let port = yard.ports.first().unwrap().0;
    let work = aoww_core::sim::naval_construction::work_orders::queue_named_ship(
        &mut w,
        crate::sim::CountryId(owner),
        &switched.hull,
        Some(&switched.name),
        "GUI build verification",
        port,
        1,
    )
    .unwrap();
    assert!(w.naval.work.iter().any(|q| q.id == work && q.variant.as_deref() == Some(switched.name.as_str())));
    let path = crate::testkit::TempSave::new("parallel-naval");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let expected = crate::testkit::world_bytes(&w);
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(crate::testkit::world_bytes(&loaded), expected);
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_new").unwrap();
    assert!(!state.deriving && state.source.is_none() && state.mio.is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn parallel_projects_naval_gui_rejects_stale_locked_invalid_and_unaffordable_drafts() {
    let Some((mut w, owner, mut state)) = mio_fixture() else {
        return;
    };
    assert!(state.click(&NavalDesignerQueries::new(&w, owner), "naval_mio_pick_parallel_navy_tanks").is_err());
    assert!(state.click(&NavalDesignerQueries::new(&w, owner), "naval_mio_pick_parallel_navy_foreign").is_err());
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_slot_fixed_ship_battery_slot").unwrap();
    assert!(state.click(&NavalDesignerQueries::new(&w, owner), "naval_module_pick_heavy_ship_engine_1").is_err());
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_module_pick_empty").unwrap();
    assert_eq!(state.preview(&NavalDesignerQueries::new(&w, owner)).blocker.as_deref(), Some("ENGINE_TANK_INCOMPLETE"));
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_slot_fixed_ship_battery_slot").unwrap();
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_module_pick_ship_light_battery_1").unwrap();
    let action = state.command(&NavalDesignerQueries::new(&w, owner)).unwrap();
    w.experience.navy_experience[owner as usize] = 0;
    let before = crate::testkit::world_bytes(&w);
    assert_eq!(state.command(&NavalDesignerQueries::new(&w, owner)).unwrap_err(), "ENGINE_NAVAL_XP_LOW");
    apply(&mut w, owner, &action);
    assert_eq!(crate::testkit::world_bytes(&w), before, "queued commands revalidate live experience");
    w.experience.navy_experience[owner as usize] = w.st.defines.branch_experience_caps[0];
    let parent = save(&mut w, owner, &mut state);
    assert_eq!(state.command(&NavalDesignerQueries::new(&w, owner)).unwrap_err(), "ENGINE_TANK_DUPLICATE");
    state.name = " ".into();
    assert_eq!(state.command(&NavalDesignerQueries::new(&w, owner)).unwrap_err(), "ENGINE_TANK_NAME_EMPTY");
    state.click(&NavalDesignerQueries::new(&w, owner), &format!("naval_parent_{}::{}", parent.hull, parent.name)).unwrap();
    let foreign = if owner == 0 { 1 } else { 0 };
    assert!(state.command(&NavalDesignerQueries::new(&w, foreign)).is_err());
    w.naval.designs[owner as usize].iter_mut().find(|d| d.id == parent.id).unwrap().retired = true;
    assert!(state.command(&NavalDesignerQueries::new(&w, owner)).is_err());
    w.research.researched[owner as usize].fill(false);
    assert_eq!(state.click(&NavalDesignerQueries::new(&w, owner), "naval_hull_ship_hull_light_4").unwrap_err(), "ENGINE_TANK_LOCKED");
    state.draft.source = None;
    state.slot = Some("fixed_ship_engine_slot".into());
    assert_eq!(
        state.click(&NavalDesignerQueries::new(&w, owner), "naval_module_pick_light_ship_engine_4").unwrap_err(),
        "ENGINE_TANK_LOCKED"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn parallel_projects_naval_gui_legacy_upgrade_path_obeys_backend_and_level_caps() {
    let Some((mut w, owner, mut state)) = fixture() else {
        return;
    };
    std::sync::Arc::make_mut(&mut w.st).installed_dlcs.remove("Man the Guns");
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_hull_destroyer_1").unwrap();
    assert!(!NavalDesignerQueries::new(&w, owner).modular());
    assert!(state.click(&NavalDesignerQueries::new(&w, owner), "naval_slot_fixed_ship_battery_slot").is_err());
    let base = state.preview(&NavalDesignerQueries::new(&w, owner));
    assert!(base.blocker.is_none(), "{:?}", base.blocker);
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_upgrade_destroyer_engine_upgrade:1").unwrap();
    let upgraded = state.preview(&NavalDesignerQueries::new(&w, owner));
    assert!(upgraded.xp_cost.unwrap() > base.xp_cost.unwrap());
    assert!(upgraded.stats.as_ref().unwrap().naval_speed > base.stats.as_ref().unwrap().naval_speed);
    let max = w.st.naval_catalog.upgrades["destroyer_engine_upgrade"].max_level;
    for _ in 1..max {
        state.click(&NavalDesignerQueries::new(&w, owner), "naval_upgrade_destroyer_engine_upgrade:1").unwrap();
    }
    assert!(state.click(&NavalDesignerQueries::new(&w, owner), "naval_upgrade_destroyer_engine_upgrade:1").is_err());
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_upgrade_destroyer_engine_upgrade:-1").unwrap();
    let design = save(&mut w, owner, &mut state);
    assert_eq!(design.upgrades["destroyer_engine_upgrade"], max - 1);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn parallel_projects_naval_gui_renders_modules_parents_mios_and_slot_pages_in_both_languages() {
    let Some((mut w, owner, mut state)) = mio_fixture() else {
        return;
    };
    state.click(&NavalDesignerQueries::new(&w, owner), "naval_mio_pick_parallel_navy_0").unwrap();
    let parent = save(&mut w, owner, &mut state);
    for _ in 0..9 {
        state.click(&NavalDesignerQueries::new(&w, owner), &format!("naval_parent_{}::{}", parent.hull, parent.name)).unwrap();
        save(&mut w, owner, &mut state);
    }
    let dir = crate::testkit::game_dir().unwrap();
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, _) = super::super::new_ui(&dir, language);
        for (name, mode, page) in [
            ("new", 0, 0),
            ("modules", 1, 0),
            ("derived", 2, 0),
            ("derived-page", 2, 1),
            ("mio", 3, 0),
            ("mio-page", 3, 1),
            ("slots-page", 4, 1),
            ("stats-page", 5, 1),
        ] {
            let q = NavalDesignerQueries::new(&w, owner);
            let mut draft = state.clone();
            draft.click(&q, &format!("naval_parent_{}::{}", parent.hull, parent.name)).unwrap();
            match mode {
                0 => {
                    draft.deriving = false;
                }
                1 => {
                    draft.slot = Some("fixed_ship_battery_slot".into());
                }
                2 => {
                    draft.bases_page = page;
                }
                3 => {
                    draft.choosing_mio = true;
                    draft.page = page;
                }
                4 => {
                    draft.click(&q, "naval_hull_ship_hull_heavy_4").unwrap();
                    draft.slots_page = page;
                    assert!(q.slots(&draft.draft).len() > PAGE);
                }
                _ => {
                    draft.stats_page = page;
                }
            }
            let before = crate::testkit::world_bytes(&w);
            let mut canvas = Image::new(width, height);
            draw(&mut ui, &mut canvas, &draft, &q);
            assert_eq!(crate::testkit::world_bytes(&w), before, "render queries must not mutate the world");
            assert!(
                ui.hits.iter().all(|h| h.name == "naval_background"
                    || (h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= width as f32 && h.rect.y + h.rect.h <= height as f32)),
                "{language} {name}"
            );
            assert!(ui.hits.iter().any(|h| h.name == "naval_close"));
            match mode {
                1 => assert!(ui.hits.iter().any(|h| h.name == "naval_module_pick_ship_light_battery_1")),
                2 => assert!(ui.hits.iter().any(|h| h.name == if page == 0 { "naval_list_next" } else { "naval_list_prev" })),
                3 => {
                    assert!(ui.hits.iter().any(|h| h.name == format!("naval_mio_pick_parallel_navy_{}", page * PAGE)))
                }
                4 => assert!(ui.hits.iter().any(|h| h.name == "naval_slots_prev")),
                5 => assert!(ui.hits.iter().any(|h| h.name == "naval_stats_prev")),
                _ => assert!(ui.hits.iter().any(|h| h.name == "naval_save")),
            }
            if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
                let file = std::fs::File::create(std::path::Path::new(&out).join(format!("naval-{name}-{language}.png"))).unwrap();
                let mut enc = png::Encoder::new(std::io::BufWriter::new(file), canvas.width, canvas.height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
            }
        }
    }
}
