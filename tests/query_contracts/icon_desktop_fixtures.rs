//! Export native event, war and occupation worlds for desktop art validation.
use crate::query;
use crate::view::economy_ui::ProductionCategory;
use aoww_commands::Command;
use aoww_core::game_data::GameData;
use aoww_core::sim::{CountryId, ResearchEligibility, WarMode, World};
use aoww_core::testkit::real_world;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn script(text: &str) -> Result<aoww_core::pdx::Script, String> {
    let (block, warnings) = aoww_core::pdx::parse(text);
    if !warnings.is_empty() {
        return Err(format!("fixture script parse warnings: {warnings:?}"));
    }
    Ok(aoww_core::pdx::Script::from_block(&block, &Default::default()))
}

/// A real event choice maintains the sparse second-FROM source ledger.
fn drain_existing_modals(w: &mut World, owner: u16) -> Result<(), String> {
    for _ in 0..32 {
        let Some((event, from)) = w.event_queue.player_events[owner as usize].front().copied() else {
            return Ok(());
        };
        let option = aoww_core::script::event_sources::player_event_choices(w, event, aoww_types::CountryId(owner), from)
            .first()
            .copied()
            .ok_or_else(|| format!("existing modal {} has no legal choice", w.st.events.events[event as usize].id))?;
        let before = w.event_queue.player_events[owner as usize].clone();
        let _ = aoww_core::sim::world_commands::apply_commands(
            w,
            &[Command::Country(aoww_commands::CountryCommand::EventChoice { owner: aoww_core::sim::CountryId(owner), option })],
        );
        if w.event_queue.player_events[owner as usize] == before {
            return Err("existing modal choice did not consume its queue entry".into());
        }
    }
    Err("existing event chain exceeded the bounded 32-choice fixture limit".into())
}

fn optional_picker_coverage(w: &World, owner: u16) -> Value {
    let snap = query::take_snapshot_for(&aoww::query::RULES, w, Some(owner));
    let equipment = [("infantry", ProductionCategory::Infantry), ("armor", ProductionCategory::Armor), ("air", ProductionCategory::Air)]
        .into_iter().map(|(name, category)| {
            let panel = query::economy_ui::production_panel(&aoww::query::RULES, w, &snap, owner, Some(category), None);
            let legal = panel.picker.iter().filter(|row| row.error.is_none()).count();
            json!({"category":name,"status":if legal>0 {"available"}else{"unavailable"},
                "rows":panel.picker.len(),"legal_choices":legal,
                "reason":if legal>0 {None}else{Some("No legal native choice in this country's current data/state")},
                "choices":panel.picker.iter().map(|row|json!({"choice":format!("{:?}",row.choice),"blocked":row.error})).collect::<Vec<_>>()})
        }).collect::<Vec<_>>();
    let organizations = query::economy_ui::mio_panel(&aoww::query::RULES, w, owner, None).organizations;
    let enabled = organizations.iter().filter(|row| row.summary.enabled).count();
    let research = query::designers::DesignerQueries::new(w, owner).research_team_choices(0);
    json!({
        "equipment":equipment,
        "research_slots":w.research.research_slots[owner as usize],
        "active_research":w.research.current_research[owner as usize].iter().enumerate().filter_map(|(slot,row)|row.map(|(tech,done,total)|
            json!({"slot":slot,"tech_index":tech,"tech_id":w.st.tech.techs[tech as usize].id,"done":done,"total":total}))).collect::<Vec<_>>(),
        "mio_management":{"status":if enabled>0 {"available"}else{"unavailable"},"rows":organizations.len(),"enabled_rows":enabled,
            "reason":if enabled>0 {None}else{Some("No enabled native organization; catalog and availability were not altered")},
            "organizations":organizations.iter().map(|row|json!({"token":row.summary.token,"enabled":row.summary.enabled,"task_capacity":row.task_capacity,"tasks":row.tasks})).collect::<Vec<_>>()},
        "research_mio_picker":{"status":if research.is_empty() {"unavailable"}else{"available"},"legal_choices":research.len(),
            "reason":if research.is_empty() {Some("No legal native research-team preview for active slot 0; no Static grants applied")}else{None},
            "choices":research.into_iter().map(|(token,days,pp)|json!({"organization":token,"remaining_days":days,"pp_per_day":pp})).collect::<Vec<_>>()}
    })
}

/// Select native research using existing eligibility and real command admission.
/// Absence is optional coverage, never a reason to lose another country's save.
fn prepare_native_research(w: &mut World, owner: u16) -> Value {
    let c = owner as usize;
    if w.research.research_slots[c] == 0 {
        return json!({"status":"unavailable","reason":"No native research slot"});
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::Country(aoww_commands::CountryCommand::CancelResearch { owner: aoww_core::sim::CountryId(owner), slot: 0 })],
    );
    let candidate = (0..w.production.mio.mios.len() as u32).filter(|&m| w.production.mio.mios[m as usize].country == owner).find_map(|m| {
        (0..w.st.tech.techs.len() as u16)
            .find(|&tech| {
                aoww_core::sim::research_eligibility::research_eligibility(w, CountryId(owner), tech) == ResearchEligibility::Allowed
                    && !w.research.current_research[c].iter().flatten().any(|r| r.0 == tech)
                    && aoww_core::sim::mio::mio_can_research(w, aoww_types::CountryId(owner), tech, m)
            })
            .map(|tech| (tech, Some(m)))
    });
    let candidate = candidate.or_else(|| {
        (0..w.st.tech.techs.len() as u16)
            .find(|&tech| {
                aoww_core::sim::research_eligibility::research_eligibility(w, CountryId(owner), tech) == ResearchEligibility::Allowed
                    && !w.research.current_research[c].iter().flatten().any(|r| r.0 == tech)
            })
            .map(|tech| (tech, None))
    });
    let Some((tech, compatible_mio)) = candidate else {
        return json!({"status":"unavailable","reason":"No legal native unresearched technology after freeing slot 0"});
    };
    let _ = aoww_core::sim::world_commands::apply_commands(
        w,
        &[Command::Country(aoww_commands::CountryCommand::Research { owner: aoww_core::sim::CountryId(owner), slot: 0, tech })],
    );
    if !w.research.current_research[c].first().copied().flatten().is_some_and(|row| row.0 == tech) {
        return json!({"status":"unavailable","reason":"Research command rejected under current native conditions","tech_index":tech});
    }
    json!({"status":"available","slot":0,"tech_index":tech,"tech_id":w.st.tech.techs[tech as usize].id,
        "compatible_native_mio":compatible_mio.and_then(|m| aoww_core::sim::mio::mio_def(w, m)).map(|d|d.token.clone()),
        "organization_assigned":false})
}

fn mandatory_coverage(w: &mut World, owner: u16, enemy: u16, state: usize, event: u32) -> Result<Value, String> {
    if w.day != 0 {
        return Err(format!("fixture advanced to day {}", w.day));
    }
    if !w.wars.at_war(owner, enemy) {
        return Err("fixture war missing".into());
    }
    if w.state_owner[state] != enemy || aoww_world::state_holder(w, state) != owner {
        return Err("occupation fixture lost legal owner or actual holder".into());
    }
    let snap = query::take_snapshot_for(&aoww::query::RULES, w, Some(owner));
    let war = query::presentation::war_panel(&aoww::query::RULES, w, &snap, owner).ok_or("war panel is absent")?;
    if war.own.is_empty() || !war.enemies.iter().any(|row| row.appearance.country == enemy) {
        return Err("war panel lacks real own/enemy country rows".into());
    }
    let occupation = query::government::live_occupation_panel(w, owner);
    let native_state_id = w.st.states[state].id;
    if !occupation.entries.iter().any(|row| row.appearance.country == enemy && row.states.iter().any(|s| s.id == native_state_id)) {
        return Err("occupation panel lacks the required native enemy/state row".into());
    }
    let (queued, from) = w.event_queue.player_events[owner as usize].front().copied().ok_or("native event modal missing")?;
    if queued != event || snap.player_event != Some((event, from)) {
        return Err("another modal obscures generic.1".into());
    }
    let choices = aoww_core::script::event_sources::player_event_choices(w, event, aoww_types::CountryId(owner), from);
    if choices.is_empty() {
        return Err("generic.1 has no visible native option".into());
    }
    let def = &w.st.events.events[event as usize];
    if def.hidden || def.picture.is_none() || def.title.is_empty() || def.desc.is_empty() {
        return Err("native event is hidden or lacks native title/description/picture".into());
    }
    Ok(json!({
        "day":w.day,
        "event":{"id":def.id,"index":event,"from":from,"from_tag":w.st.tags[from as usize],"title":def.title,"description":def.desc,
            "picture":def.picture,"legal_options":choices,"queue_count":w.event_queue.player_events[owner as usize].len(),"source_records":w.event_queue.player_events[owner as usize].iter().filter(|&&(_, f)| aoww_core::sim::event_from_state(f).is_some()).count()},
        "war":{"own_rows":war.own.len(),"enemy_rows":war.enemies.len(),"own_countries":war.own.iter().map(|r|r.appearance.original_tag.clone()).collect::<Vec<_>>(),
            "enemy_countries":war.enemies.iter().map(|r|r.appearance.original_tag.clone()).collect::<Vec<_>>()},
        "occupation":{"country_rows":occupation.entries.len(),"state_rows":occupation.entries.iter().map(|r|r.states.len()).sum::<usize>(),
            "selected_state_index":state,"selected_state_id":native_state_id,"capital_province":w.st.states[state].capital,
            "legal_owner":w.st.tags[enemy as usize],"holder":w.st.tags[owner as usize],
            "rows":occupation.entries.iter().map(|r|json!({"country":r.appearance.original_tag,"law":r.law_key,"law_icon":r.law_icon,
                "states":r.states.iter().map(|s|json!({"id":s.id,"compliance":s.compliance,"resistance":s.resistance})).collect::<Vec<_>>()})).collect::<Vec<_>>()}
    }))
}

fn country_fixture(base: &World, data: &GameData, out: &Path, tag: &str, enemy_tag: &str) -> Result<Value, String> {
    let owner = data.tag(tag).ok_or_else(|| format!("missing native tag {tag}"))?;
    let enemy = data.tag(enemy_tag).ok_or_else(|| format!("missing native tag {enemy_tag}"))?;
    let mut w = base.clone();
    if w.day != 0 || !w.alive[owner as usize] || !w.alive[enemy as usize] {
        return Err("expected live day-zero countries".into());
    }
    let setup = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[
            Command::Country(aoww_commands::CountryCommand::SetHumanCountry { owner: aoww_core::sim::CountryId(owner) }),
            Command::Country(aoww_commands::CountryCommand::ManualFocus { owner: aoww_core::sim::CountryId(owner) }),
        ],
    );
    if !setup.rejected.is_empty() {
        return Err(format!("human country setup rejected: {:?}", setup.rejected));
    }
    drain_existing_modals(&mut w, owner)?;
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(&format!("{tag} = {{ declare_war_on = {{ target = {enemy_tag} type = annex_everything }} }}"))?,
        owner,
    );
    let state = (0..w.st.states.len())
        .find(|&s| {
            w.state_owner[s] == enemy
                && aoww_world::state_holder(&w, s) == enemy
                && aoww_core::sim::value_flags::resisting_country(&w, s) == enemy
                && !aoww_world::state_has_core(&w, aoww_core::sim::CountryId(owner), s)
                && w.st.states[s].capital != w.capital[enemy as usize]
        })
        .ok_or("no native non-capital enemy state suitable for an occupation row")?;
    for province in w.st.states[state].provinces.clone() {
        w.controller[province as usize] = aoww_types::CountryId(owner);
    }
    let research_setup = prepare_native_research(&mut w, owner);
    let event = w.st.events.index_of("generic.1").ok_or("native generic.1 not loaded")?;
    // Same-government FROM gives generic.1 a legal native option. Do not alter EventDef.
    let from = (0..w.st.n_countries as u16)
        .find(|&c| c != owner && w.alive[c as usize] && w.politics.ideology[c as usize] == w.politics.ideology[owner as usize])
        .ok_or("no other live same-government country for native event FROM")?;
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script(&format!("{tag} = {{ country_event = {{ id = generic.1 }} }}"))?, from);
    // Even a zero-delay event enters the hourly queue. Deliver due events at
    // the current boundary without advancing the day or bypassing the trigger.
    aoww_core::testkit::scenarios::fire_events(&mut w);
    let before = mandatory_coverage(&mut w, owner, enemy, state, event)?;
    let optional_before = optional_picker_coverage(&w, owner);
    let stage = out.join(format!(".staging-{}-{tag}.aoww", std::process::id()));
    let roundtrip = out.join(format!(".roundtrip-{}-{tag}.aoww", std::process::id()));
    let final_path = out.join(format!("{tag}.aoww"));
    if stage.exists() || roundtrip.exists() || final_path.exists() {
        return Err("fixture destination exists; use a fresh output directory".into());
    }
    aoww_core::sim::save_state::save_to(&w, &stage)?;
    let mut loaded = base.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &stage)?;
    let after = mandatory_coverage(&mut loaded, owner, enemy, state, event)?;
    let optional_after = optional_picker_coverage(&loaded, owner);
    if before != after || optional_before != optional_after {
        return Err("full-reader roundtrip changed UI coverage".into());
    }
    aoww_core::sim::save_state::save_to(&loaded, &roundtrip)?;
    let bytes = std::fs::read(&stage).map_err(|e| e.to_string())?;
    let reread = std::fs::read(&roundtrip).map_err(|e| e.to_string())?;
    if bytes != reread {
        return Err("complete save_to/load_from/save_to bytes differ".into());
    }
    if bytes.get(..5) != Some(&b"AOWWS"[..])
        || bytes.get(5..9).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes) != Some(aoww_core::save::version())
    {
        return Err("complete save header is not the current version".into());
    }
    // Publish only this country's fully read/validated fixture. Other countries
    // still run when this country's optional native picker has no choices.
    std::fs::rename(&stage, &final_path).map_err(|e| e.to_string())?;
    Ok(json!({"country":tag,"enemy":enemy_tag,"status":"ready","required_complete":true,
        "path":final_path,"save_version":aoww_core::save::version(),"bytes":bytes.len(),"sha256":aoww_core::sha256_hex(&bytes),
        "checksum":format!("{:016x}",aoww_core::sim::world_day::checksum(&loaded)),"required":after,"optional":optional_after,
        "research_setup":research_setup,"full_reader_verified":true,"roundtrip_bytes_identical":true,"roundtrip_path":roundtrip}))
}

#[test]
#[ignore = "exports bounded native desktop icon fixtures; main validation queue only"]
fn export_icon_desktop_fixtures() {
    let out = std::env::var_os("AOWW_ICON_DESKTOP_FIXTURES").map(PathBuf::from).expect("AOWW_ICON_DESKTOP_FIXTURES required");
    assert!(out.is_absolute(), "fixture output must be an explicit absolute directory");
    let source = std::env::var("AOWW_FIXTURE_SOURCE_SHA256").expect("frozen current source identity required");
    assert!(source.len() == 64 && source.bytes().all(|c| c.is_ascii_hexdigit()), "source identity must be SHA256");
    std::fs::create_dir_all(&out).expect("create fixture output");
    let (base, data) = real_world(WarMode::None).expect("native real data required; missing data must not silently pass");
    assert_eq!(base.day, 0, "bounded fixture generator never advances simulation");
    let executable = std::env::current_exe().expect("test executable path");
    let executable_hash = aoww_core::sha256_hex(&std::fs::read(&executable).expect("test executable identity"));
    let mut rows = Vec::new();
    for (tag, enemy) in [("GER", "POL"), ("ENG", "ITA"), ("CHI", "JAP")] {
        rows.push(match country_fixture(&base, data, &out, tag, enemy) {
            Ok(row) => row,
            Err(error) => json!({"country":tag,"enemy":enemy,"status":"failed","required_complete":false,"error":error}),
        });
    }
    let complete = rows.iter().all(|row| row["required_complete"] == json!(true));
    let manifest = json!({"schema":"native-icon-desktop-fixtures-v1","complete":complete,
        "meaning":"complete covers mandatory native event/war/occupation and full-save roundtrip; optional native picker availability is separately reported",
        "source_sha256":source,"test_binary":executable,"test_binary_sha256":executable_hash,
        "data_fingerprint":serde_json::from_str::<serde_json::Value>(&aoww_core::data_mount::fingerprint::fingerprint_to_json_string(&base.st.data_fingerprint).expect("fingerprint serializes")).expect("fingerprint JSON parses"),"save_version":aoww_core::save::version(),"day":0,
        "generator":"testkit::icon_desktop_fixtures::export_icon_desktop_fixtures","on_startup_fired":false,
        "setup":"native initial World, fixture war/controller state, lawful research commands, native generic.1 event; no Static catalog edits and no day stepping",
        "countries":rows});
    std::fs::write(out.join("coverage.json"), serde_json::to_vec_pretty(&manifest).expect("coverage JSON")).expect("write coverage");
    assert!(complete, "mandatory fixture generation failed; see coverage.json (other countries were still attempted)");
}

fn icon_roundtrip_expected_checksum(case: &serde_json::Value, side: &str) -> Result<u64, String> {
    let nested = case.get("checksums").and_then(|v| v.get(side)).and_then(serde_json::Value::as_str);
    let flat_name = format!("{side}_checksum");
    let flat = case.get(&flat_name).and_then(serde_json::Value::as_str);
    if nested.is_some() && flat.is_some() && nested != flat {
        return Err(format!("conflicting {side} checksum fields"));
    }
    let text = nested.or(flat).ok_or_else(|| format!("missing checksums.{side}"))?;
    if text.len() != 16 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{side} checksum must have exactly 16 hexadecimal digits"));
    }
    u64::from_str_radix(text, 16).map_err(|e| e.to_string())
}

fn icon_roundtrip_case(
    base: &aoww_core::sim::World,
    case: &serde_json::Value,
    index: usize,
    serialized_dir: &std::path::Path,
) -> Result<serde_json::Value, String> {
    let input_path = |key: &str| -> Result<std::path::PathBuf, String> {
        let path = std::path::PathBuf::from(case.get(key).and_then(serde_json::Value::as_str).ok_or_else(|| format!("missing {key}"))?);
        if !path.is_absolute() {
            return Err(format!("{key} must be absolute"));
        }
        path.canonicalize().map_err(|e| format!("{key}: {e}"))
    };
    let before_path = input_path("before_path")?;
    let after_path = input_path("after_path")?;
    if before_path == after_path {
        return Err("before_path and after_path must preserve two distinct raw files".into());
    }
    let expected_before = icon_roundtrip_expected_checksum(case, "before")?;
    let expected_after = icon_roundtrip_expected_checksum(case, "after")?;
    let mut before = base.clone();
    let mut after = base.clone();
    // Full reader includes Header, data identity, validation, and derived-state rebuild.
    aoww_core::sim::save_state::load_from(&mut before, &before_path)?;
    aoww_core::sim::save_state::load_from(&mut after, &after_path)?;
    let before_checksum = aoww_core::sim::world_day::checksum(&before);
    let after_checksum = aoww_core::sim::world_day::checksum(&after);
    if before_checksum != expected_before || after_checksum != expected_after {
        return Err(format!(
            "full-reader checksums do not match observed snapshots: before={before_checksum:016x}/{expected_before:016x}, after={after_checksum:016x}/{expected_after:016x}"
        ));
    }
    let before_revision = before.session.player_command_journal.revision;
    let after_revision = after.session.player_command_journal.revision;
    if before_revision.checked_add(1) != Some(after_revision) {
        return Err(format!("journal revision is not exactly +1: {before_revision} -> {after_revision}"));
    }
    if let Some(revisions) = case.get("revisions") {
        for (side, actual) in [("before", before_revision), ("after", after_revision)] {
            if revisions.get(side).and_then(serde_json::Value::as_u64) != Some(actual) {
                return Err(format!("observed revisions.{side} does not match full-reader journal {actual}"));
            }
        }
    }
    if before.day != after.day || before.day != 0 {
        return Err(format!("paused icon fixture must remain day0: {} -> {}", before.day, after.day));
    }
    // The sole alignment is this known persisted revision field, in a clone.
    // Keep both loaded raw worlds and both input files unchanged. Do not clear
    // receipts, replay_floor, other journals, human/manual flags, or game state.
    let mut aligned_after = after.clone();
    aligned_after.session.player_command_journal.revision = before_revision;
    let aligned_checksum = aoww_core::sim::world_day::checksum(&aligned_after);
    let serialized_before = serialized_dir.join(format!("case-{index:03}-before-reserialized.aoww"));
    let serialized_after = serialized_dir.join(format!("case-{index:03}-after-revision-aligned.aoww"));
    if serialized_before.exists() || serialized_after.exists() {
        return Err("serialized comparison output exists; use a fresh receipt location/process".into());
    }
    aoww_core::sim::save_state::save_to(&before, &serialized_before)?;
    aoww_core::sim::save_state::save_to(&aligned_after, &serialized_after)?;
    // Read only serializer-created comparison copies. Never patch input bytes.
    let left = std::fs::read(&serialized_before).map_err(|e| e.to_string())?;
    let right = std::fs::read(&serialized_after).map_err(|e| e.to_string())?;
    if left != right || aligned_checksum != before_checksum {
        let first = left
            .iter()
            .zip(&right)
            .position(|(a, b)| a != b)
            .or_else(|| (left.len() != right.len()).then_some(left.len().min(right.len())));
        return Err(format!(
            "revision-only alignment did not close all differences: first_file_byte={first:?}, sizes={}/{}, checksums={aligned_checksum:016x}/{before_checksum:016x}; comparison files retained at {} and {}",
            left.len(),
            right.len(),
            serialized_before.display(),
            serialized_after.display()
        ));
    }
    Ok(serde_json::json!({
        "case":case,"status":"PASS","before_path":before_path,"after_path":after_path,
        "before_checksum":format!("{before_checksum:016x}"),"after_checksum":format!("{after_checksum:016x}"),
        "before_revision":before_revision,"after_revision":after_revision,"revision_delta":1,
        "day":before.day,"save_version":aoww_core::save::version(),
        "alignment":"after clone player_command_journal.revision only, reset to before revision",
        "aligned_checksum":format!("{aligned_checksum:016x}"),"all_other_complete_save_bytes_equal":true,
        "receipts_and_replay_floor_covered_by_complete_byte_comparison":true,
        "serialized_before":serialized_before,"serialized_aligned_after":serialized_after,
        "serialized_bytes":left.len(),"serialized_sha256":aoww_core::sha256_hex(&left),
        "raw_files_modified":false
    }))
}

#[test]
#[ignore = "validates captured paused GUI save/load pairs; centralized exact test only"]
fn validate_icon_desktop_roundtrips() {
    let manifest_path = std::env::var_os("AOWW_ICON_ROUNDTRIP_MANIFEST")
        .map(std::path::PathBuf::from)
        .expect("explicit AOWW_ICON_ROUNDTRIP_MANIFEST required");
    assert!(manifest_path.is_absolute(), "roundtrip manifest path must be absolute");
    let input = std::fs::read(&manifest_path).expect("read explicit roundtrip manifest");
    let manifest: serde_json::Value = serde_json::from_slice(&input).expect("parse roundtrip manifest");
    let cases = manifest.get("cases").and_then(serde_json::Value::as_array).expect("manifest.cases array required");
    assert!(!cases.is_empty(), "empty case set cannot pass");
    let receipt_path = manifest
        .get("receipt_path")
        .and_then(serde_json::Value::as_str)
        .map(std::path::PathBuf::from)
        .expect("explicit manifest.receipt_path required");
    assert!(receipt_path.is_absolute(), "receipt path must be absolute and in the designated validation directory");
    assert!(!receipt_path.exists(), "preserve existing receipt; choose a new receipt_path");
    let receipt_parent = receipt_path.parent().expect("receipt parent");
    std::fs::create_dir_all(receipt_parent).expect("create designated receipt directory");
    let serialized_dir = receipt_parent.join(format!("roundtrip-serialized-{}", std::process::id()));
    std::fs::create_dir(&serialized_dir).expect("create fresh serializer-only comparison directory");
    let (base, _) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None)
        .expect("real data required; missing installation cannot silently pass");
    let executable = std::env::current_exe().expect("test executable path");
    let binary_hash = aoww_core::sha256_hex(&std::fs::read(&executable).expect("test binary identity"));
    let rows = cases
        .iter()
        .enumerate()
        .map(|(index, case)| match icon_roundtrip_case(&base, case, index, &serialized_dir) {
            Ok(value) => value,
            Err(error) => serde_json::json!({"case":case,"status":"FAIL","error":error,"raw_files_modified":false}),
        })
        .collect::<Vec<_>>();
    let passed = rows.iter().filter(|row| row["status"] == "PASS").count();
    let source = manifest.get("source_sha256").cloned().unwrap_or(serde_json::Value::Null);
    let receipt = serde_json::json!({
        "schema":"icon-desktop-roundtrip-validation-v1","status":if passed==rows.len(){"PASS"}else{"FAIL"},
        "manifest":manifest_path,"manifest_sha256":aoww_core::sha256_hex(&input),
        "test":"testkit::icon_desktop_fixtures::validate_icon_desktop_roundtrips",
        "test_binary":executable,"test_binary_sha256":binary_hash,"source_sha256":source,
        "data_fingerprint":serde_json::from_str::<serde_json::Value>(&aoww_core::data_mount::fingerprint::fingerprint_to_json_string(&base.st.data_fingerprint).expect("fingerprint serializes")).expect("fingerprint JSON parses"),"save_version":aoww_core::save::version(),
        "passed":passed,"failed":rows.len()-passed,"cases":rows,
        "scope":"Full load_from observed checksum verification, exact journal revision +1, then complete formal save bytes equality after aligning only that revision in an after-world clone",
        "production_load_or_checksum_changed":false,"raw_files_modified":false
    });
    let bytes = serde_json::to_vec_pretty(&receipt).expect("serialize receipt");
    let mut output = std::fs::OpenOptions::new().create_new(true).write(true).open(&receipt_path).expect("create fresh receipt");
    std::io::Write::write_all(&mut output, &bytes).expect("write receipt");
    assert_eq!(passed, cases.len(), "full-state revision-only roundtrip proof failed; receipt and comparison saves retained");
}
