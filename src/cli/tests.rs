//! The line shell only translates words to player JSON: queries are read-only, both
//! action spellings reach the same receipt path, and refusals leave the world unchanged.
use super::*;
use crate::sim::{Division, NO_HOP, NONE, WarMode};

fn cli() -> Cli {
    let (mut w, data) = crate::testkit::coastal_world(WarMode::None);
    let owner = data.tag("GER").unwrap();
    w.divisions = [10, 11]
        .into_iter()
        .map(|id| {
            let mut d = Division::default();
            (d.id, d.owner, d.loc, d.strength, d.org, d.army, d.order, d.front) =
                (id, aoww_types::CountryId(owner), 1, 1000, 1000, NONE, NO_HOP, aoww_types::CountryId(NONE));
            d
        })
        .collect();
    Cli::new(w, owner, "english", std::path::Path::new("missing-cli-loc")).unwrap()
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn rejected_control_keeps_the_previous_player_and_world() {
    let mut cli = cli();
    let player = cli.player;
    let before = crate::testkit::world_bytes(&cli.world);
    assert!(cli.take_control(NONE).is_err());
    assert_eq!(cli.player, player);
    assert_eq!(crate::testkit::world_bytes(&cli.world), before);
}

#[test]
fn reads_are_json_and_do_not_change_the_world() {
    let mut cli = cli();
    let before = crate::testkit::world_bytes(&cli.world);
    assert_eq!(json(&cli.exec("observe").unwrap())["country"], "GER");
    let rows = json(&cli.exec("query divisions limit=1").unwrap());
    assert_eq!((rows["total"].as_u64(), rows["items"][0]["id"].as_u64()), (Some(2), Some(10)));
    let help = cli.exec("help").unwrap();
    assert!(help.contains("`army_create`") && help.contains("owned_provinces"), "{help}");
    assert!(cli.exec("query no_such_topic").unwrap_err().contains("unknown query topic"));
    assert!(cli.exec("query divisions limit").unwrap_err().contains("FIELD=VALUE"));
    assert_eq!(crate::testkit::world_bytes(&cli.world), before);
}

#[test]
fn word_and_json_actions_share_player_validation() {
    let mut cli = cli();
    let id = cli.world.army_command.next_army_id;
    let receipt = json(&cli.exec(r#"army-create name="First Army" divisions=[10]"#).unwrap());
    assert_eq!((receipt["accepted"].as_bool(), receipt["action"]["kind"].as_str()), (Some(true), Some("army_create")));
    cli.exec(&format!(r#"{{"kind":"army_assign","army_id":{id},"divisions":[11]}}"#)).unwrap();
    assert_eq!(cli.world.army_command.armies[0].divisions, vec![10, 11]);
    for refused in ["army_create name=Second divisions=[999]", "army_create name=Second", "no_such_kind", r#"{"kind":"army_delete"}"#] {
        let before = crate::testkit::world_bytes(&cli.world);
        assert!(cli.exec(refused).is_err(), "{refused}");
        assert_eq!(crate::testkit::world_bytes(&cli.world), before, "{refused}");
    }
    cli.exec(&format!("army_delete army_id={id}")).unwrap();
    assert!(cli.world.army_command.armies.is_empty());
}

#[test]
fn step_save_and_load_use_quoted_paths_and_keep_progress_on_failure() {
    let mut cli = cli();
    let day = cli.world.day;
    assert_eq!(json(&cli.exec("step 2").unwrap())["advanced"], 2);
    let save = crate::testkit::TempSave::new("cli quoted save");
    cli.exec(&format!("save \"{}\"", save.display())).unwrap();
    cli.exec("step").unwrap();
    assert_eq!(json(&cli.exec(&format!("load '{}'", save.display())).unwrap())["day"], day + 2);
    let before = crate::testkit::world_bytes(&cli.world);
    assert!(cli.exec("load \"missing cli save.aoww\"").is_err());
    assert_eq!(crate::testkit::world_bytes(&cli.world), before);
    cli.exec("army_create name=After divisions=[10]").unwrap();
}

#[test]
fn former_cli_only_orders_are_player_actions() {
    let mut cli = cli();
    let id = cli.world.army_command.next_army_id;
    ok(&mut cli, "army_create name=First divisions=[10]");
    assert!(cli.exec(&format!("army_plan_execute army_id={id} executing=true")).unwrap_err().contains("no plan"));
    assert!(cli.exec(&format!("army_plan army_id={id} enemy=POL province=3")).is_err());
    ok(&mut cli, &format!("army_plan army_id={id} province=3"));
    assert!(cli.world.army_command.armies[0].plan.as_ref().is_some_and(|p| p.executing && p.target == 3));
    ok(&mut cli, &format!("army_plan_execute army_id={id} executing=false"));
    assert!(cli.world.army_command.armies[0].plan.as_ref().is_some_and(|p| !p.executing));
    let cost = cli.world.st.defines.directive_cost_pp;
    cli.world.experience.command_power[cli.player as usize] = cost;
    ok(&mut cli, "divisions_directive divisions=[10] directive=ForceAttack");
    assert_eq!(cli.world.divisions[0].directive, crate::sim::TacticalDirective::ForceAttack);
    let before = crate::testkit::world_bytes(&cli.world);
    // Player planning reports the precise rule without staging a probe world.
    let active = cli.world.pools.conscription_law[cli.player as usize];
    assert!(cli.exec(&format!("conscription_set law={active:?}")).unwrap_err().contains("already active"));
    assert!(cli.exec("conscription_set law=ScrapingTheBarrel").unwrap_err().contains("conscription rejected"));
    assert_eq!(crate::testkit::world_bytes(&cli.world), before);
}

fn ok(cli: &mut Cli, line: &str) -> Value {
    json(&cli.exec(line).unwrap_or_else(|e| panic!("`{line}`: {e}")))
}

#[cfg(feature = "real-data-tests")]
fn land_divisions(cli: &Cli) -> String {
    let ids: Vec<String> = (cli.world.divisions.iter())
        .filter(|d| d.owner == cli.player && d.strength > 0 && !crate::query::client::division_at_sea(&cli.world, d.id))
        .take(1000)
        .map(|d| d.id.to_string())
        .collect();
    format!("[{}]", ids.join(","))
}

/// The former `scripts/accept-route.txt` and `accept-p1-peace.txt` CLI routes on the installed
/// data: Germany builds up, survives a save/load, goes to war with Poland, collapses it and
/// takes a state at the conference across another save/load.
#[cfg(feature = "real-data-tests")]
#[test]
#[cfg_attr(not(feature = "slow-tests"), ignore = "about 800 game days (20 min); run with --features real-data-tests,slow-tests")]
fn real_data_route_germany_collapses_poland_through_the_line_shell() {
    let Some((w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let mut cli = Cli::new(w, ger, "english", std::path::Path::new("missing-cli-route-loc")).unwrap();
    for line in [
        "auto-events on",
        "focus_start focus=GER_prioritize_economic_growth",
        "research_start slot=0 technology=interwar_artillery",
        "research_start slot=1 technology=basic_medium_tank",
    ] {
        ok(&mut cli, line);
    }
    // Germany starts with every military factory assigned; add a line only from free capacity.
    let free = ok(&mut cli, "observe")["production"]["free"].as_u64().unwrap();
    if free > 0 {
        ok(&mut cli, &format!("production_add equipment=infantry_equipment factories={}", free.min(3)));
    }
    let template = cli.world.training_state.templates[ger as usize][0].id;
    // The first explicit queue switches recruitment to manual for the campaign.
    // Queue a full training run through the public command before saving.
    ok(&mut cli, &format!("recruit template=0 expected_template_id={template} count=24"));
    let divisions = land_divisions(&cli);
    ok(&mut cli, &format!("army_create name=First divisions={divisions}"));
    assert_eq!(ok(&mut cli, "step 20")["advanced"], 20);
    let save = crate::testkit::TempSave::new("cli route");
    ok(&mut cli, &format!("save \"{}\"", save.display()));
    let day = cli.world.day;
    ok(&mut cli, "step 5");
    assert_eq!(ok(&mut cli, &format!("load \"{}\"", save.display()))["day"], day);
    ok(&mut cli, "step 30");
    ok(&mut cli, "diplomacy_justify target=POL");
    ok(&mut cli, "step 130");
    ok(&mut cli, "diplomacy_declare_war target=POL");
    let divisions = land_divisions(&cli);
    ok(&mut cli, &format!("divisions_front divisions={divisions} enemy=POL"));
    let start = cli.world.day;
    let mut peace = Value::Null;
    for _ in 0..6 {
        let progress = ok(&mut cli, "step 100");
        peace = ok(&mut cli, "query peace")["items"][0].clone();
        if !peace.is_null() {
            break;
        }
        assert_eq!(progress["advanced"], 100, "unexpected stop before conference: {progress}");
    }
    assert_eq!(
        peace["defeated"],
        "POL",
        "no Polish conference after {} days, remaining divisions: {}",
        cli.world.day - start,
        land_divisions(&cli)
    );
    let state = (peace["states"].as_array().unwrap().iter())
        .find(|s| {
            s["demands"].as_array().unwrap().iter().any(|d| d["recipient"] == "GER" && d["action"] == "take" && d["available"] == true)
        })
        .expect("no state Germany can take")["state"]
        .as_u64()
        .unwrap();
    ok(&mut cli, &format!("peace_demand defeated=POL state={state} recipient=GER action=take"));
    ok(&mut cli, &format!("save \"{}\"", save.display()));
    ok(&mut cli, &format!("load \"{}\"", save.display()));
    ok(&mut cli, "peace_done defeated=POL");
    ok(&mut cli, "step 1");
    let index = crate::query::client::state_index(&cli.world, state as u32).unwrap();
    assert_eq!(crate::query::client::state_owner(&cli.world, index), ger);
}

/// The former final-accept rejection scripts: each refusal is an error that changes nothing.
#[cfg(feature = "real-data-tests")]
#[test]
fn real_data_refusals_change_nothing() {
    let Some((w, data)) = crate::testkit::real_world(WarMode::None) else { return };
    let mut cli = Cli::new(w, data.tag("GER").unwrap(), "english", std::path::Path::new("missing-cli-refusal-loc")).unwrap();
    ok(&mut cli, "agency_create");
    for line in [
        "agency_create",
        "air_deploy state=49 wing_type=fighter count=1000000",
        "diplomacy_justify target=POL",
        "decision_take decision=no_such_decision",
        "peace_done defeated=POL",
        "advisor_set character=no_such_character advisor=army_chief seat=0",
    ] {
        let before = crate::testkit::world_bytes(&cli.world);
        assert!(cli.exec(line).is_err(), "{line}");
        assert_eq!(crate::testkit::world_bytes(&cli.world), before, "{line}");
    }
}
