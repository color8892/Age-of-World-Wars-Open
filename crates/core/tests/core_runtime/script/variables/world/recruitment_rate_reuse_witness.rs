use aoww_core::pdx::Script;
use aoww_core::script::test_runtime::variables::{Evaluation, store_temp, temp};
use aoww_core::script::test_runtime::{audit_count, audit_counts, audit_enabled};
use aoww_core::script::test_runtime::{evaluation_frames_empty, with_borrowed_frames};
use aoww_core::sim::CountryId;

#[test]
fn sea_passage_keeps_caller_temps_and_audit_counts() {
    use aoww_core::testkit::ports::{plan_scripted_ports, scripted_port_fixture};
    let audit = match std::env::var("AOWW_RATE_REUSE_TEST_CHILD").as_deref() {
        Ok("sea") => false,
        Ok("sea-audit") => true,
        _ => {
            isolated_self_run("sea", false);
            isolated_self_run("sea-audit", true);
            return;
        }
    };
    audit_count("test", "passage_policy");
    let count = || {
        audit_counts()
            .and_then(|counts| counts.get(&("unknown_trigger".to_owned(), "passage_audit_probe".to_owned())).copied())
            .unwrap_or(0)
    };
    let seed = scripted_port_fixture();
    for blocked in [false, true] {
        let run = |threads| {
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                let mut w = seed.clone();
                let _frame = Evaluation::enter(&w).unwrap();
                store_temp("block_convoys", Some(if blocked { 1.0 } else { 0.0 }));
                let before = count();
                let (deliveries, bytes) = plan_scripted_ports(&mut w);
                let reads = count() - before;
                assert_eq!(reads > 0, audit);
                assert_eq!(deliveries.is_empty(), blocked);
                (deliveries, bytes, reads)
            })
        };
        let (single, save, reads) = run(1);
        let (multi, parallel_save, parallel_reads) = run(8);
        assert_eq!(single, multi);
        assert_eq!(reads, parallel_reads);
        assert!(save == parallel_save);
    }
}

#[test]
fn malformed_array_edits_are_rejected_without_becoming_unknown_effects() {
    if std::env::var("AOWW_RATE_REUSE_TEST_CHILD").as_deref() != Ok("array-audit") {
        isolated_self_run("array-audit", true);
        return;
    }
    let (mut w, _) = aoww_core::testkit::regional::fixture();
    let effect = Script::from_block(&aoww_core::pdx::parse("add_to_array = yes").0, &Default::default());
    let before = w.script_vars.country_arrays.clone();
    aoww_core::script::effect_dispatch::run_effects(&mut w, &effect, 0);
    assert_eq!(w.script_vars.country_arrays, before);
    let invalid =
        aoww_core::testkit::script("var:missing_target = { set_variable = { leak = 1 } } set_variable = { bad = missing_operand }");
    aoww_core::script::effect_dispatch::run_effects(&mut w, &invalid, 0);
    assert!(w.script_vars.country_vars.iter().all(|v| !v.contains_key("bad") && !v.contains_key("leak")));
    let counts = audit_counts().unwrap();
    for key in ["var:missing_target", "set_variable"] {
        assert!(counts.contains_key(&("rejected_effect".into(), key.into())));
        assert!(!counts.contains_key(&("unknown_effect".into(), key.into())));
    }
    assert_eq!(counts.get(&("rejected_effect".into(), "add_to_array".into())), Some(&1));
    assert!(!counts.contains_key(&("unknown_effect".into(), "add_to_array".into())));
}

fn assert_worker_reads(expected: bool) {
    assert_eq!(aoww_core::script::test_runtime::independent_modifier_reads(), expected);
    assert_eq!(aoww_core::sim::economy_rules().independent_modifier_reads(), expected);
    assert_eq!(aoww_core::sim::naval_air_rules().independent_modifier_reads(), expected);
}

#[test]
fn active_evaluation_recruitment_signature_matches_original_temp_effects_and_raw_rates() {
    if std::env::var("AOWW_RATE_REUSE_TEST_CHILD").as_deref() != Ok("active") {
        isolated_self_run("active", false);
        return;
    }
    audit_count("test", "rate_reuse_active_off_initializer");
    assert_eq!(audit_enabled(), Some(&false));
    assert_worker_reads(true);
    let (mut w, state) = aoww_core::testkit::regional::fixture();
    aoww_core::testkit::scenarios::set_state_core(&mut w, state, CountryId(0), true);
    // fixture makes all other populations zero: only this state's rate
    // invokes the national modifier, so the exact query count is visible.
    let modifier = "rate_reuse_temp_sensitive";
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert(
        modifier.into(),
        Script::from_block(
            &aoww_core::pdx::parse(
                "enable = { add_to_temp_variable = { rate_reuse_queries = 1 } } mobilization_speed = rate_reuse_queries",
            )
            .0,
            &Default::default(),
        ),
    );
    w.countries.country_dynamic_mods[0].insert(modifier.into());
    let capture = |original| {
        let evaluation = Evaluation::enter(&w).expect("fresh active evaluation");
        assert!(
            !aoww_core::script::test_runtime::independent_modifier_reads(),
            "the active frame must disable reuse even with audit known off"
        );
        store_temp("rate_reuse_queries", Some(0.0));
        let sources = crate::sim::state_recruitment::tests::signature_rate_bits(&w, original).expect("resolved recruitment inputs");
        let queries = temp("rate_reuse_queries").expect("modifier enable updated the shared frame");
        drop(evaluation);
        assert_eq!(temp("rate_reuse_queries"), None, "each capture gets a fresh frame");
        (sources, queries.to_bits())
    };
    let original = capture(true);
    let candidate = capture(false);
    assert!(f64::from_bits(original.1) > 0.0, "the original oracle must execute the temp-mutating enable");
    // The unguarded candidate queried once and returned the first rate;
    // an active interpreter context must retain the original second query.
    assert_eq!(candidate, original, "active evaluation must preserve both temp effects and raw rate bits");
}

fn isolated_self_run(mode: &str, audit: bool) {
    let test = std::thread::current().name().expect("named libtest thread").to_owned();
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.args(["--exact", &test, "--nocapture"]).env("AOWW_RATE_REUSE_TEST_CHILD", mode);
    if audit {
        command.env("AOWW_SCRIPT_AUDIT", "1");
    } else {
        command.env_remove("AOWW_SCRIPT_AUDIT");
    }
    let output = command.output().expect("owned isolated libtest child");
    let executed_one = String::from_utf8_lossy(&output.stdout).contains("test result: ok. 1 passed; 0 failed; 0 ignored;");
    assert!(
        output.status.success() && executed_one,
        "child {mode}: {:?}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn rate_reuse_eligibility_keeps_cold_audit_and_all_active_frames_conservative() {
    let mode = std::env::var("AOWW_RATE_REUSE_TEST_CHILD").ok();
    match mode.as_deref() {
        Some("cold") => {
            assert_eq!(audit_enabled(), None);
            assert!(evaluation_frames_empty());
            assert_worker_reads(false);
            assert_eq!(audit_enabled(), None, "eligibility must not initialize audit policy");
        }
        Some("off") => {
            // Exercise the real audit-policy initializer with auditing absent
            // only in this isolated child, never mutate the parent environment.
            audit_count("test", "rate_reuse_off_initializer");
            assert_eq!(audit_enabled(), Some(&false));
            assert_worker_reads(true);
            let (world, _) = aoww_core::testkit::regional::fixture();
            let (foreign, _) = aoww_core::testkit::regional::fixture();
            for active in [&world, &foreign] {
                let evaluation = Evaluation::enter(active).unwrap();
                assert!(!evaluation_frames_empty());
                assert_worker_reads(false);
                drop(evaluation);
                assert_worker_reads(true);
            }
            with_borrowed_frames(|| {
                assert!(!evaluation_frames_empty(), "a conflicting borrow fails closed");
                assert_worker_reads(false);
            });
            assert_worker_reads(true);
        }
        _ => {
            isolated_self_run("cold", false);
            isolated_self_run("off", false);
        }
    }
}

#[test]
fn audit_enabled_recruitment_signature_preserves_masked_unknown_query_counts() {
    if std::env::var("AOWW_RATE_REUSE_TEST_CHILD").as_deref() != Ok("audit") {
        isolated_self_run("audit", true);
        return;
    }
    let (mut w, state) = aoww_core::testkit::regional::fixture();
    aoww_core::testkit::scenarios::set_state_core(&mut w, state, CountryId(0), true);
    let key = "rate_reuse_masked_unknown";
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).intel_data).visibility.dynamic_modifiers.insert(
        "rate_reuse_audit_modifier".into(),
        Script::from_block(
            &aoww_core::pdx::parse("enable = { OR = { rate_reuse_masked_unknown = yes always = yes } } mobilization_speed = 0.5").0,
            &Default::default(),
        ),
    );
    w.countries.country_dynamic_mods[0].insert("rate_reuse_audit_modifier".into());
    audit_count("test", "rate_reuse_on_initializer");
    assert_eq!(audit_enabled(), Some(&true));
    assert!(evaluation_frames_empty());
    assert_worker_reads(false);
    let count = || audit_counts().unwrap().get(&("unknown_trigger".to_owned(), key.to_owned())).copied().unwrap_or(0);
    let before = count();
    let original = crate::sim::state_recruitment::tests::signature_rate_bits(&w, true).unwrap();
    let original_delta = count() - before;
    let before = count();
    let candidate = crate::sim::state_recruitment::tests::signature_rate_bits(&w, false).unwrap();
    let candidate_delta = count() - before;
    assert!(original_delta > 0, "unknown first OR operand is evaluated before known true");
    assert_eq!(candidate, original);
    assert_eq!(candidate_delta, original_delta, "audit-on must preserve every legacy query");
}

#[test]
fn a_fixed_national_prefix_never_freezes_a_temporary_value_or_a_failed_read() {
    let (mut w, _) = aoww_core::testkit::regional::fixture();
    let key = "mobilization_speed";
    let modifier = "live_mobilization";
    let idea = "fixed_mobilization";
    let st = std::sync::Arc::make_mut(&mut w.st);
    std::sync::Arc::make_mut(&mut st.idea_data)
        .ideas
        .insert(idea.into(), aoww_core::ideas_data::IdeaDef { modifiers: [(key.into(), 0.125)].into(), ..Default::default() });
    std::sync::Arc::make_mut(&mut st.intel_data).visibility.dynamic_modifiers.insert(
        modifier.into(),
        Script::from_block(&aoww_core::pdx::parse("mobilization_speed = temp_rate_operand").0, &Default::default()),
    );
    w.politics.ideas[0].push(idea.into());
    w.countries.country_dynamic_mods[0].insert(modifier.into());
    let _frame = Evaluation::enter(&w).unwrap();
    let read = aoww_core::sim::test_runtime::national_mobilization_rates(&w, false);
    for value in [None, Some(0.625), Some(-0.03125), None, Some(0.0)] {
        store_temp("temp_rate_operand", value);
        let expected = aoww_core::testkit::scenarios::country_intel_modifier(&w, CountryId(0), key);
        assert_eq!(expected, value.map(|x| 0.125 + x));
        assert_eq!(read(0).map(f64::to_bits), expected.map(f64::to_bits));
    }
}

#[test]
fn land_air_modifiers_share_the_active_script_frame_even_in_a_large_pool() {
    let names: Vec<_> = (0..64).map(|i| format!("A{i:02}")).collect();
    let tags: Vec<_> = names.iter().map(String::as_str).collect();
    let n = tags.len() * 6;
    let data = aoww_core::testkit::grid_data(n, 3, &tags, 1, 1);
    let mut w =
        aoww_core::sim::new_world(std::sync::Arc::new(aoww_core::testkit::grid_map(n, 3, 0)), &data, aoww_core::sim::WarMode::None, 1.0);
    let script = Script::from_block(
        &aoww_core::pdx::parse("enable = { add_to_temp_variable = { air_reads = 1 } } army_bonus_air_superiority_factor = air_reads").0,
        &Default::default(),
    );
    std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut w.st).intel_data)
        .visibility
        .dynamic_modifiers
        .insert("air_count".into(), script);
    for i in 0..tags.len() {
        w.alive[i] = true;
        w.countries.country_dynamic_mods[i].insert("air_count".into());
    }
    for threads in [1, 8] {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let _frame = Evaluation::enter(&w).unwrap();
            store_temp("air_reads", Some(0.0));
            let rows = aoww_sim_land::combat::cas::land_air_superiority_modifiers(&w, aoww_core::sim::land_rules());
            assert_eq!(temp("air_reads"), Some(64.0));
            for (i, row) in rows.iter().enumerate() {
                assert_eq!(row.bonus, Some((i + 1) as f32), "country {i} in pool {threads}");
            }
        });
    }
}

#[test]
fn bypassed_cache_does_not_delegate_script_reads() {
    aoww_core::testkit::cache_mode::without_caches(|| assert_worker_reads(false));
}
