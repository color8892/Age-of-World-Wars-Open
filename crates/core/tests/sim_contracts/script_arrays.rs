//! Array updates and persistence through the public interpreter.
use aoww_core::sim::{WarMode, World};
use aoww_core::testkit::strict_script as script;

fn complete_header(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("array-runtime");
    aoww_core::sim::save_state::save_to(w, &path).expect("complete strict Header writer");
    aoww_core::save::read(&path).unwrap()
}

#[test]
fn script_array_runtime_global_cross_country_loop_and_isolation() {
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"
        add_to_array={members=GER}
        add_to_array={global.members=THIS}
        POL={add_to_array={array=global.members value=THIS index=0}}
        add_to_array={array=global.members value=GER index=5}
        add_to_array={global.bad.name=THIS}
        add_to_array={global.=THIS}
    "#,
        ),
        ger,
    );
    assert_eq!(w.script_vars.global_arrays.len(), 1);
    assert_eq!(w.script_vars.global_arrays["members"], ["POL", "GER"]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"
        if={limit={is_in_array={GLOBAL.members=GER}} for_each_scope_loop={array=global.members add_to_array={global.seen=THIS}}}
        remove_from_array={array=global.members value=POL}
    "#,
        ),
        pol,
    );
    assert_eq!(w.script_vars.global_arrays["seen"], ["POL", "GER"]);
    assert_eq!(w.script_vars.global_arrays["members"], ["GER"]);
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("clear_array=global.members"), pol);
    assert!(!w.script_vars.global_arrays.contains_key("members"));
    assert_eq!(w.script_vars.country_arrays[ger as usize]["members"], ["GER"]);
}

#[test]
fn script_array_runtime_indexed_insert_duplicates_remove_and_rejection_atomicity() {
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script(
            r#"
        add_to_array={array=ordered value=613 index=0}
        add_to_array={array=ordered value=1035 index=1}
        add_to_array={array=ordered value=613 index=1}
        add_to_array={ordered=613}
    "#,
        ),
        ger,
    );
    assert_eq!(w.script_vars.country_arrays[ger as usize]["ordered"], ["613", "613", "1035", "613"]);
    let before = aoww_core::testkit::world_bytes(&w);
    for bad in [
        "add_to_array={array=ordered value=7 index=5}",
        "add_to_array={array=ordered value=7 index=-1}",
        "add_to_array={array=ordered value=7 index=1.5}",
        "add_to_array={array=ordered value=7 index=missing_index}",
        "add_to_array={array=ordered value=7 index=NaN}",
        "add_to_array={array=ordered value=event_target:missing}",
        "add_to_array={array=ordered value=var:missing}",
        "add_to_array={array=ordered value=FROM}",
        "add_to_array={array=ordered value=FROM.FROM}",
        "add_to_array={array=ordered value=FROMFROM}",
        r#"add_to_array={array=ordered value=""}"#,
        "add_to_array={array=UNKNOWN_OWNER.ordered value=7}",
        "clear_array=UNKNOWN_OWNER.ordered",
        "remove_from_array={array=ordered index=0 value=1035}",
        "remove_from_array={array=ordered index=4}",
        "add_to_array={array=absent value=7 index=1}",
    ] {
        aoww_core::script::effect_dispatch::run_effects(&mut w, &script(bad), ger);
        assert_eq!(aoww_core::testkit::world_bytes(&w), before, "{bad}");
    }
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script("remove_from_array={array=ordered value=613}"), ger);
    assert_eq!(w.script_vars.country_arrays[ger as usize]["ordered"], ["613", "1035", "613"]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("remove_from_array={array=ordered index=1} remove_from_array={array=ordered}"),
        ger,
    );
    assert_eq!(w.script_vars.country_arrays[ger as usize]["ordered"], ["613"]);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("remove_from_array={array=ordered value=613 index=0} clear_array=ordered"),
        ger,
    );
    assert!(!w.script_vars.country_arrays[ger as usize].contains_key("ordered"));
}

#[test]
fn script_array_runtime_complete_header_reader_and_one_eight_continuation() {
    let (mut seed, data) = aoww_core::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let state = seed.state_owner.iter().position(|&c| c == ger).unwrap();
    let id = seed.st.states[state].id;
    aoww_core::script::effect_dispatch::run_effects(
        &mut seed,
        &script(&format!("add_to_array={{array=locations value={id}}} add_to_array={{array=locations value={id} index=0}}")),
        ger,
    );
    let before = aoww_core::sim::world_day::checksum(&seed);
    aoww_core::script::effect_dispatch::run_effects(&mut seed, &script("add_to_array={global.locations=THIS}"), ger);
    assert_ne!(aoww_core::sim::world_day::checksum(&seed), before);
    assert_eq!(seed.script_vars.global_arrays["locations"], ["GER"]);
    let initial = complete_header(&seed);
    let mut loaded = seed.clone();
    aoww_core::testkit::load_complete(&mut loaded, initial.clone()).unwrap();
    assert_eq!(complete_header(&loaded), initial);
    assert_eq!(seed.script_vars.country_arrays, loaded.script_vars.country_arrays);
    assert_eq!(seed.script_vars.global_arrays, loaded.script_vars.global_arrays);
    let mut invalid = initial.clone();
    invalid[5..9].copy_from_slice(&(aoww_core::save::version() - 1).to_le_bytes());
    assert!(aoww_core::testkit::load_complete(&mut loaded, invalid).is_err());
    assert_eq!(complete_header(&loaded), initial);
    let mut one = seed;
    let mut eight = loaded;
    for (w, n) in [(&mut one, 1), (&mut eight, 8)] {
        rayon::ThreadPoolBuilder::new().num_threads(n).build().unwrap().install(|| aoww_core::sim::world_day::step_day(w));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&eight));
    assert_eq!(aoww_core::testkit::world_bytes(&one), aoww_core::testkit::world_bytes(&eight));
    let after = complete_header(&one);
    assert_eq!(after, complete_header(&eight));
    let mut reloaded = one.clone();
    aoww_core::testkit::load_complete(&mut reloaded, after.clone()).unwrap();
    assert_eq!(complete_header(&reloaded), after);
    for w in [&mut one, &mut reloaded] {
        rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap().install(|| aoww_core::sim::world_day::step_day(w));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&one), aoww_core::sim::world_day::checksum(&reloaded));
    assert_eq!(complete_header(&one), complete_header(&reloaded));
}

#[test]
fn malformed_array_keys_cannot_replace_the_active_world() {
    let (mut live, _) = aoww_core::testkit::world(WarMode::None);
    let initial = complete_header(&live);
    for global in [true, false] {
        let mut seeded = live.clone();
        let arrays = if global { &mut seeded.script_vars.global_arrays } else { &mut seeded.script_vars.country_arrays[0] };
        arrays.insert("unique_array_fixture".into(), vec!["GER".into()]);
        let mut bytes = complete_header(&seeded);
        let key = b"unique_array_fixture";
        let index = bytes.windows(key.len()).position(|s| s == key).unwrap();
        bytes[index + 6] = b'.';
        assert!(aoww_core::testkit::load_complete(&mut live, bytes).is_err());
        assert_eq!(complete_header(&live), initial);
    }
}

#[test]
fn invalid_script_arrays_are_rejected_before_publishing_a_save() {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let path = aoww_core::testkit::TempSave::new("invalid-arrays");
    for (key, value) in [("bad.name", "GER"), ("members", "")] {
        w.script_vars.global_arrays.insert(key.into(), vec![value.into()]);
        assert!(aoww_core::sim::save_state::save_to(&w, &path).is_err());
        w.script_vars.global_arrays.clear();
        let arrays = w.script_vars.country_arrays.first_mut().unwrap();
        arrays.insert(key.into(), vec![value.into()]);
        assert!(aoww_core::sim::save_state::save_to(&w, &path).is_err());
        w.script_vars.country_arrays.first_mut().unwrap().clear();
    }
    w.script_vars.country_arrays.pop();
    assert!(aoww_core::sim::save_state::save_to(&w, &path).is_err());
}

#[test]
fn any_state_in_reads_global_ids_across_countries_and_after_reload() {
    use aoww_core::script::conditions::trigger;
    use aoww_core::script::effect_dispatch::run_effects;
    let (mut w, data) = aoww_core::testkit::world(WarMode::None);
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let id = w.st.states[0].id;
    let other = w.st.states[1].id;
    let matches =
        |w: &World, key: &str, state, country| trigger(w, &script(&format!("any_state_in = {{ array = {key} state = {state} }}")), country);
    run_effects(&mut w, &script(&format!("add_to_array = {{ picked = {other} }}")), ger);
    assert_eq!(matches(&w, "global.picked", other, ger), Some(false));
    assert_eq!(matches(&w, "global.bad.name", other, ger), None);
    run_effects(&mut w, &script(&format!("add_to_array = {{ global.picked = {id} }}")), pol);
    let mut restored = w.clone();
    aoww_core::testkit::load_complete(&mut restored, complete_header(&w)).unwrap();
    for world in [&w, &restored] {
        assert_eq!(matches(world, "GLOBAL.picked", id, ger), Some(true));
        assert_eq!(matches(world, "global.picked", other, pol), Some(false));
        assert_eq!(matches(world, "picked", other, ger), Some(true));
        assert_eq!(matches(world, "picked", id, pol), Some(false));
    }
    run_effects(&mut restored, &script("clear_array = global.picked"), ger);
    assert_eq!(matches(&restored, "global.picked", id, pol), Some(false));
    assert_eq!(matches(&w, "global.picked", id, pol), Some(true));
}
