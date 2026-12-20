use super::*;
use crate::assets::loc::Loc;
use crate::render::Snapshot;
use crate::sim::ResearchEligibility;
use crate::tech::{TechData, Technology};
use std::collections::HashMap;

#[test]
fn research_system_ui_uses_engine_fallback_without_mock_translation_entries() {
    let tech = mock_tech_data();
    let snap = Snapshot {
        research_player: Some(0),
        research_eligibility: vec![ResearchEligibility::Allowed, ResearchEligibility::AllowDenied],
        research_preview_days: vec![Some(120), None],
        ..Default::default()
    };
    for language in ["l_english", "l_simp_chinese"] {
        let loc = Loc { language: language.into(), entries: HashMap::new() };
        let info = tech_status_info(&loc, &snap, 0, 0, &tech.techs[0]);
        assert!(info.status_text.contains("120"));
        assert!(!info.status_text.contains("ENGINE_"));
        assert!(!unavailable_reason(&loc, &snap, 0, 1).contains("ENGINE_"));
        assert!(loc.template("ENGINE_RESEARCH_BONUS_HINT", &[("BONUS", "+50%")]).contains("+50%"));
    }
}

fn mock_tech(id: &str) -> Technology {
    Technology {
        tactics: Vec::new(),
        id: id.into(),
        folder: "infantry_folder".into(),
        source_file: String::new(),
        sub_technology_parents: Vec::new(),
        x: 0,
        y: 0,
        start_year: 1936,
        research_cost: 1.0,
        prerequisites: Vec::new(),
        leads_to: Vec::new(),
        xor: Vec::new(),
        ai_weight: 1.0,
        ai_will_do: None,
        categories: Vec::new(),
        allow: None,
        research_speed: 0.0,
        factory_output: 0.0,
        civ_speed: 0.0,
        soft_attack: 0.0,
        hard_attack: 0.0,
        defense: 0.0,
        enables: Vec::new(),
        enables_subunits: Vec::new(),
        enables_modules: Vec::new(),
        enables_buildings: Vec::new(),
        refinery_rubber: 0,
        sub_unit_modifiers: Default::default(),
        country_modifiers: Default::default(),
        ideology_acceptance: Default::default(),
        special_project_speed_modifiers: Default::default(),
        special_project_specialization: Vec::new(),
    }
}

fn mock_tech_data() -> TechData {
    TechData {
        techs: vec![mock_tech("tech_0"), mock_tech("tech_1"), mock_tech("tech_2"), mock_tech("tech_3")],
        id_to_index: HashMap::new(),
    }
}

fn mock_loc() -> Loc {
    let mut entries = HashMap::new();
    entries.insert("ENGINE_RESEARCH_ELIGIBLE".into(), "可研究".into());
    entries.insert("ENGINE_RESEARCH_ALREADY_RESEARCHED".into(), "已研究".into());
    entries.insert("ENGINE_RESEARCH_CURRENTLY_RESEARCHING".into(), "正在研究".into());
    entries.insert("ENGINE_RESEARCH_PREREQUISITE_MISSING".into(), "缺少前置科技".into());
    entries.insert("ENGINE_RESEARCH_XOR_BLOCKED".into(), "已被互斥科技阻挡".into());
    entries.insert("ENGINE_RESEARCH_ALLOW_DENIED".into(), "未满足解锁条件".into());
    entries.insert("ENGINE_RESEARCH_ALLOW_UNKNOWN".into(), "条件尚未支持".into());
    entries.insert("ENGINE_RESEARCH_INVALID".into(), "无效科技".into());
    entries.insert("ENGINE_RESEARCH_DAYS".into(), "预计 $DAYS$ 天".into());
    entries.insert("ENGINE_RESEARCH_DAYS_SHORT".into(), "$DAYS$天".into());
    entries.insert("ENGINE_RESEARCH_BONUS_HINT".into(), "研究加成 $BONUS$".into());
    Loc { language: "l_simp_chinese".into(), entries }
}

#[test]
fn research_system_ui_state_and_click_allowed_vs_denied() {
    let tech_data = mock_tech_data();
    let defaults = Snapshot::default();
    let snap = Snapshot {
        research_player: Some(0),
        researched: vec![vec![false; 4]],
        current_research: vec![vec![None]],
        research_eligibility: vec![
            ResearchEligibility::Allowed,
            ResearchEligibility::AllowDenied,
            ResearchEligibility::AllowUnknown,
            ResearchEligibility::PrerequisiteMissing,
        ],
        ..defaults
    };

    let state = ResearchUi { tree_open: true, slot: 0, folder: "infantry_folder".into(), scroll: (0.0, 0.0), ..Default::default() };

    // Tech 0: Allowed -> state available -> click Action::Research
    assert_eq!(state_name(&snap, 0, &tech_data, 0), "available");
    let act = click("tech_0", false, &state, &snap, 0, &tech_data);
    assert!(matches!(act, Some(Action::Research(0, 0))));

    // Tech 1: AllowDenied -> state unavailable -> click Action::Unavailable
    assert_eq!(state_name(&snap, 0, &tech_data, 1), "unavailable");
    let act = click("tech_1", false, &state, &snap, 0, &tech_data);
    assert!(matches!(act, Some(Action::Unavailable)));

    // Tech 2: AllowUnknown -> state unavailable -> click Action::Unavailable
    assert_eq!(state_name(&snap, 0, &tech_data, 2), "unavailable");
    let act = click("tech_2", false, &state, &snap, 0, &tech_data);
    assert!(matches!(act, Some(Action::Unavailable)));
}

#[test]
fn research_system_ui_researched_and_busy_have_priority() {
    let tech_data = mock_tech_data();
    let defaults = Snapshot::default();
    let snap = Snapshot {
        research_player: Some(0),
        researched: vec![vec![true, false, false, false]],
        current_research: vec![vec![Some((1, 10, 100))]],
        // Even if eligibility says Allowed, researched & current_research take priority
        research_eligibility: vec![ResearchEligibility::Allowed; 4],
        ..defaults
    };

    let state = ResearchUi { tree_open: true, slot: 0, folder: "infantry_folder".into(), scroll: (0.0, 0.0), ..Default::default() };

    assert_eq!(state_name(&snap, 0, &tech_data, 0), "researched");
    assert!(matches!(click("tech_0", false, &state, &snap, 0, &tech_data), Some(Action::Unavailable)));

    assert_eq!(state_name(&snap, 0, &tech_data, 1), "currently_researching");
    assert!(matches!(click("tech_1", false, &state, &snap, 0, &tech_data), Some(Action::Unavailable)));
}

#[test]
fn research_system_ui_mismatched_player_defaults_to_unavailable() {
    let tech_data = mock_tech_data();
    let defaults = Snapshot::default();
    let mut snap = Snapshot {
        researched: vec![vec![false; 4]],
        current_research: vec![vec![None]],
        research_eligibility: vec![ResearchEligibility::Allowed; 4],
        // Snapshot holds player 1 data, but UI is checking player 0
        research_player: Some(1),
        ..defaults
    };

    let state = ResearchUi { tree_open: true, slot: 0, folder: "infantry_folder".into(), scroll: (0.0, 0.0), ..Default::default() };

    assert_eq!(state_name(&snap, 0, &tech_data, 0), "unavailable");
    assert!(matches!(click("tech_0", false, &state, &snap, 0, &tech_data), Some(Action::Unavailable)));

    // If Snapshot has None for research_player
    snap.research_player = None;
    assert_eq!(state_name(&snap, 0, &tech_data, 0), "unavailable");
    assert!(matches!(click("tech_0", false, &state, &snap, 0, &tech_data), Some(Action::Unavailable)));
}

#[test]
fn research_system_ui_lock_reason_and_status_info() {
    let tech_data = mock_tech_data();
    let loc = mock_loc();
    let defaults = Snapshot::default();
    let snap = Snapshot {
        research_player: Some(0),
        researched: vec![vec![false; 4]],
        current_research: vec![vec![None]],
        research_eligibility: vec![
            ResearchEligibility::Allowed,
            ResearchEligibility::PrerequisiteMissing,
            ResearchEligibility::XorBlocked,
            ResearchEligibility::AllowDenied,
        ],
        research_preview_days: vec![Some(120), None, None, None],
        research_bonus_desc: vec![Some("+50%".into()), None, None, None],
        ..defaults
    };

    // Allowed tech info
    let info0 = tech_status_info(&loc, &snap, 0, 0, &tech_data.techs[0]);
    assert_eq!(info0.state, "available");
    assert_eq!(info0.preview_days, Some(120));
    assert_eq!(info0.bonus_hint.as_deref(), Some("+50%"));
    assert!(info0.status_text.contains("120"));

    // Prerequisite missing info
    let info1 = tech_status_info(&loc, &snap, 0, 1, &tech_data.techs[1]);
    assert_eq!(info1.state, "unavailable");
    assert_eq!(info1.status_text, "缺少前置科技");

    // XOR blocked info
    let info2 = tech_status_info(&loc, &snap, 0, 2, &tech_data.techs[2]);
    assert_eq!(info2.state, "unavailable");
    assert_eq!(info2.status_text, "已被互斥科技阻挡");

    // Allow denied info
    let info3 = tech_status_info(&loc, &snap, 0, 3, &tech_data.techs[3]);
    assert_eq!(info3.state, "unavailable");
    assert_eq!(info3.status_text, "未满足解锁条件");
    assert_eq!(unavailable_reason(&loc, &snap, 0, 3), "未满足解锁条件");
}
