use super::*;
use crate::query::economy_ui::state_details as inspect;
use crate::sim::WarMode;

#[test]
fn state_live_card_pages_damage_and_hides_foreign_operation_hits() {
    use crate::country_ai::BuildingKind;
    use crate::view::state_details::{BuildingCondition, StateOccupation};
    // A real tiny BMFont fixture lets the normal compositor emit text.
    // Empty GfxDb had no font, so draw_text_page correctly returned early.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "aoww-state-card-font-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root.join("font")).unwrap();
    let mut atlas = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 4, 0, 32, 40];
    atlas.extend([255u8; 64]);
    std::fs::write(root.join("font/atlas.tga"), atlas).unwrap();
    let mut font = String::from("common lineHeight=16 base=12\npage id=0 file=\"atlas.tga\"\n");
    let glyphs = (32u32..=126)
        .chain("目前徵募權利已動員（含現役）本地非核心修正州資料不可用".chars().map(u32::from))
        .collect::<std::collections::BTreeSet<_>>();
    for id in glyphs {
        font.push_str(&format!("char id={id} x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=5 page=0\n"));
    }
    std::fs::write(root.join("font/card.fnt"), font).unwrap();
    let mut gfx = crate::assets::gfx::GfxDb::default();
    gfx.fonts
        .insert("hoi_16mbs".into(), crate::assets::gfx::FontDef { files: vec!["font/card".into()], color: [255; 4], ..Default::default() });
    let mut ui = Ui::new(&root, gfx, crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() });
    // The font sits in a plain temporary directory, not in a mounted game install.
    ui.set_own_root(true);
    assert!(ui.font("hoi_16mbs").is_some(), "test must have a decoded bitmap font");
    let recruitment = crate::sim::StateRecruitmentReport {
        daily_rate_micro: 0,
        daily_rate_submicro_billionths: 0,
        daily_budget_micro: 0,
        daily_spent_micro: 0,
        target_micro: 12_345_678_901,
        mobilized_micro: 9_876_500_000,
        own_mobilized_micro: 6_000_000_000,
        local_non_core_millionths: 125_000,
        non_core_access_millionths: 100_000,
    };
    let live = StateLiveDetails {
        state: 7,
        id: 64,
        province: 123,
        state_controlled: true,
        weather: Some(crate::sim::WeatherCondition::Mud),
        repair_error: None,
        recruitment: Some(recruitment.clone()),
        recruitment_error: None,
        buildings: Some(
            [
                BuildingKind::CivilFactory,
                BuildingKind::MilitaryFactory,
                BuildingKind::Dockyard,
                BuildingKind::AirBase,
                BuildingKind::Refinery,
                BuildingKind::Infrastructure,
                BuildingKind::LandFort,
            ]
            .into_iter()
            .map(|kind| BuildingCondition { kind, working_thousandths: 2000, damaged_thousandths: 1000, queued_repairs: 0 })
            .collect(),
        ),
        occupation: Some(StateOccupation {
            country: 8,
            law_key: "civilian_oversight".into(),
            template_name: Some("Garrison".into()),
            compliance: 1200,
            resistance: 3400,
            resistance_target: 4500,
            garrison_coverage: 765,
        }),
    };
    let mut state = StateInfo {
        live,
        name: "State".into(),
        id: 64,
        province: 123,
        province_name: None,
        province_count: 1,
        terrain: "plains".into(),
        province_vp: 0,
        owner: None,
        capital_controller: "Controller".into(),
        controller: None,
        controllers: vec![],
        cores: String::new(),
        claims: String::new(),
        manpower: Some(0),
        victory_points: 0,
        compliance: None,
        buildings: vec![],
        resources: Some(vec![]),
    };
    let mut canvas = Image::new(1280, 800);
    let at = Rect { x: 0.0, y: 304.0, w: 780.0, h: 496.0 };
    draw_live(&mut ui, &mut canvas, &state, at, 0);
    for text in ["Recruitment entitlement: 12345.7", "Mobilized (incl. fielded): 9876.5", "Local non-core modifier: +12.5%"] {
        let (_, rect) =
            ui.labels.iter().find(|(label, _)| label == text).expect("actual state card must consume the recruitment projection");
        assert!(rect.y + rect.h <= at.y + 81.0, "recruitment may not overlap old weather/building/control area");
    }
    for hit in ["state_buildings_next", "state_repair", "state_occupation_law_8", "state_garrison_template"] {
        assert!(ui.hits.iter().any(|h| h.name == hit), "missing {hit}");
    }
    assert!(ui.hits.iter().all(|h| h.rect.x + h.rect.w <= 1280.0 && h.rect.y + h.rect.h <= 800.0));
    assert!(matches!(repair_action(&state), Some(crate::player::Action::StateRepairs { state: 64 })));
    ui.hits.clear();
    draw_live(&mut ui, &mut canvas, &state, at, 1);
    assert!(ui.hits.iter().any(|h| h.name == "state_buildings_prev"));
    assert!(!ui.hits.iter().any(|h| h.name == "state_buildings_next"));
    state.live.buildings = None;
    state.live.occupation = None;
    state.live.repair_error = Some("no controlled damage".into());
    state.live.state_controlled = false; // Even a stale supplied report may not leak to a foreign view.
    ui.labels.clear();
    ui.hits.clear();
    draw_live(&mut ui, &mut canvas, &state, at, 0);
    assert!(ui.hits.iter().all(|h| h.name == "state_details_background"));
    assert!(repair_action(&state).is_none());
    assert!(
        !ui.labels
            .iter()
            .any(|(text, _)| text.contains("Recruitment entitlement") || text.contains("Mobilized") || text.contains("Local non-core"))
    );
    state.live.state_controlled = true;
    state.live.recruitment = None;
    state.live.recruitment_error = Some("Unknown active local manpower source".into());
    ui.labels.clear();
    draw_live(&mut ui, &mut canvas, &state, at, 0);
    assert!(
        ui.labels
            .iter()
            .any(|(text, _)| text.contains("State recruitment unavailable") && text.contains("Unknown") && text.contains("source"))
    );
    assert!(!ui.labels.iter().any(|(text, _)| text.contains("Recruitment entitlement:")));
    state.live.state_controlled = false;
    ui.labels.clear();
    draw_live(&mut ui, &mut canvas, &state, at, 0);
    assert!(!ui.labels.iter().any(|(text, _)| text.contains("recruitment unavailable")));
    ui.loc.language = "l_simp_chinese".into();
    state.live.state_controlled = true;
    state.live.recruitment_error = None;
    state.live.recruitment = Some(recruitment);
    ui.labels.clear();
    draw_live(&mut ui, &mut canvas, &state, at, 0);
    for expected in ["目前徵募權利: 12345.7", "已動員（含現役）: 9876.5", "本地非核心修正: +12.5%"] {
        assert!(ui.labels.iter().any(|(text, _)| text == expected), "missing Chinese recruitment projection: {expected}");
    }
    assert_eq!(recruitment_people(u64::MAX), "18446744073709.6");
    assert_eq!(recruitment_percent(-1), "+0%");
    assert_eq!(recruitment_percent(-1_500), "-0.2%");
    assert_eq!(level_text(1250), "1.3");
    assert_eq!(level_text(2000), "2");
    std::fs::remove_file(root.join("font/card.fnt")).unwrap();
    std::fs::remove_file(root.join("font/atlas.tga")).unwrap();
    std::fs::remove_dir(root.join("font")).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn state_live_card_emits_factory_conversion_hits_only_when_controlled_and_unoccupied() {
    use crate::country_ai::BuildingKind;
    use crate::view::state_details::{BuildingCondition, StateOccupation};

    let mut ui = Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc::load(std::path::Path::new("."), "english"),
    );
    let mut canvas = Image::new(1280, 800);
    let at = Rect { x: 0.0, y: 304.0, w: 780.0, h: 496.0 };
    let mut state = StateInfo {
        live: StateLiveDetails {
            state: 7,
            id: 64,
            province: 123,
            state_controlled: true,
            weather: Some(crate::sim::WeatherCondition::Clear),
            repair_error: None,
            recruitment: None,
            recruitment_error: None,
            buildings: Some(vec![BuildingCondition {
                kind: BuildingKind::CivilFactory,
                working_thousandths: 1000,
                damaged_thousandths: 0,
                queued_repairs: 0,
            }]),
            occupation: None,
        },
        name: "State".into(),
        id: 64,
        province: 123,
        province_name: None,
        province_count: 1,
        terrain: "plains".into(),
        province_vp: 0,
        owner: None,
        capital_controller: "Controller".into(),
        controller: None,
        controllers: vec![],
        cores: String::new(),
        claims: String::new(),
        manpower: Some(0),
        victory_points: 0,
        compliance: None,
        buildings: vec![],
        resources: Some(vec![]),
    };

    draw_live(&mut ui, &mut canvas, &state, at, 0);
    assert!(ui.hits.iter().any(|h| h.name == "state_convert_to_mil"));
    assert!(ui.hits.iter().any(|h| h.name == "state_convert_to_civ"));

    state.live.occupation = Some(StateOccupation {
        country: 8,
        law_key: "civilian_oversight".into(),
        template_name: None,
        compliance: 0,
        resistance: 0,
        resistance_target: 0,
        garrison_coverage: 0,
    });
    ui.hits.clear();
    draw_live(&mut ui, &mut canvas, &state, at, 0);
    assert!(!ui.hits.iter().any(|h| h.name == "state_convert_to_mil"));
    assert!(!ui.hits.iter().any(|h| h.name == "state_convert_to_civ"));

    state.live.occupation = None;
    state.live.state_controlled = false;
    ui.hits.clear();
    draw_live(&mut ui, &mut canvas, &state, at, 0);
    assert!(!ui.hits.iter().any(|h| h.name == "state_convert_to_mil"));
    assert!(!ui.hits.iter().any(|h| h.name == "state_convert_to_civ"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn clicked_province_control_is_independent_of_state_owner_and_capital() {
    let Some((mut world, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = crate::query::client::state_index(&world, 64).unwrap();
    let st = crate::query::client::state_inspection(&world, state).unwrap();
    let (capital, p) = (st.capital, *st.provinces.iter().find(|&&p| p != st.capital).unwrap());
    world.controller[p as usize] = aoww_types::CountryId(pol);
    let snap = crate::query::take_snapshot(&crate::query::RULES, &world);
    let before = aoww_core::sim::world_day::checksum(&world);
    let clicked = inspect(&crate::query::RULES, &world, &snap, ger, p).unwrap();
    let other = inspect(&crate::query::RULES, &world, &snap, ger, capital).unwrap();
    assert_eq!(clicked.owner, ger);
    assert_eq!(clicked.capital_controller, ger);
    assert_eq!(clicked.province_controller, pol);
    assert_eq!(other.province_controller, ger);
    assert_eq!(clicked.controllers, vec![(ger, 15), (pol, 1)]);
    assert_eq!(clicked.state, other.state);
    assert_eq!(clicked.province_count, 16);
    assert_eq!(aoww_core::sim::world_day::checksum(&world), before, "inspecting provinces is read-only");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn state_panel_follows_live_transfer_cores_and_claims() {
    let Some((mut world, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let (ger, sov, pol) = (data.tag("GER").unwrap(), data.tag("SOV").unwrap(), data.tag("POL").unwrap());
    let state = crate::query::client::state_index(&world, 64).unwrap();
    let p = crate::query::client::state_inspection(&world, state).unwrap().provinces[0];
    let effects = crate::pdx::Script::from_block(
        &crate::pdx::parse("64 = { add_core_of = SOV } POL = { add_state_claim = 64 } SOV = { transfer_state = 64 }").0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut world, &effects, ger);
    let details = inspect(&crate::query::RULES, &world, &crate::query::take_snapshot(&crate::query::RULES, &world), sov, p).unwrap();
    assert_eq!(details.owner, sov);
    assert_eq!(details.capital_controller, sov);
    assert_eq!(details.province_controller, sov);
    assert_eq!(details.controllers, vec![(sov, 16)]);
    assert!(details.cores.contains(&sov));
    assert!(details.claims.contains(&pol));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn province_inspection_rejects_sea_and_counts_uncontrolled_land() {
    let Some((mut world, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let state = crate::query::client::state_index(&world, 64).unwrap();
    let p = crate::query::client::state_inspection(&world, state).unwrap().provinces[0];
    world.controller[p as usize] = aoww_types::CountryId(NONE);
    let snap = crate::query::take_snapshot(&crate::query::RULES, &world);
    let details = inspect(&crate::query::RULES, &world, &snap, ger, p).unwrap();
    assert_eq!(details.province_controller, NONE);
    assert_eq!(details.controllers.iter().map(|&(_, n)| n).sum::<usize>(), 16);
    assert!(details.controllers.contains(&(NONE, 1)));
    let sea = world.st.map.defs.iter().position(|d| d.kind == crate::map::ProvKind::Sea).unwrap() as u32;
    assert!(inspect(&crate::query::RULES, &world, &snap, ger, sea).is_none());
    assert!(inspect(&crate::query::RULES, &world, &snap, ger, u32::MAX).is_none());
}

#[test]
#[ignore = "writes isolated saves for GPU and desktop state-panel acceptance"]
fn write_state_panel_fixtures() {
    let (mut world, data) = crate::testkit::real_world(WarMode::None).unwrap();
    let (ger, pol, sov) = (data.tag("GER").unwrap(), data.tag("POL").unwrap(), data.tag("SOV").unwrap());
    let state = crate::query::client::state_index(&world, 64).unwrap();
    let st = crate::query::client::state_inspection(&world, state).unwrap();
    let (capital, provinces) = (st.capital, st.provinces);
    let p = *provinces.iter().find(|&&p| p != capital).unwrap();
    world.divisions.retain(|d| !provinces.contains(&d.loc));
    let mut claims =
        inspect(&crate::query::RULES, &world, &crate::query::take_snapshot(&crate::query::RULES, &world), ger, p).unwrap().claims;
    claims.push(pol);
    claims.sort_unstable();
    claims.dedup();
    crate::testkit::set_state_claims(&mut world, state, claims);
    world.focus.manual[ger as usize] = true;
    let dir = std::path::Path::new("target/verification/state-panel-20261002");
    std::fs::create_dir_all(dir).unwrap();
    aoww_core::sim::save_state::save_to(&world, &dir.join("owned.aoww")).unwrap();
    world.controller[p as usize] = aoww_types::CountryId(pol);
    aoww_core::sim::save_state::save_to(&world, &dir.join("split.aoww")).unwrap();
    crate::testkit::transfer_fixture_state(&mut world, state, sov);
    aoww_core::sim::save_state::save_to(&world, &dir.join("transferred.aoww")).unwrap();
    let coords = world.st.map.centroid[p as usize];
    let rich = crate::query::client::owned_states(&world, ger)
        .into_iter()
        .find(|s| aoww_core::sim::resource_effects::state_resource_deposits(&world, s.index).iter().any(|&n| n > 0))
        .unwrap()
        .index;
    let resource_province = crate::query::client::state_inspection(&world, rich).unwrap().capital;
    std::fs::write(
        dir.join("fixture-provinces.txt"),
        format!(
            "state=64\ncapital={capital}\nselected={p}\nresource_province={resource_province}\nmap_x={}\nmap_z={}\n",
            coords.0, coords.1
        ),
    )
    .unwrap();
}
