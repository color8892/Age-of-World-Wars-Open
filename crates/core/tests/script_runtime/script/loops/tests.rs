use crate::sim::WarMode;
use crate::testkit::script;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_swiss_loop_reaches_the_requested_template_level() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let swi = data.tag("SWI").unwrap();
    assert!(w.st.decision_data.scripted_effects.contains_key("swi_bring_professionalized_divisions_to_the_correct_level"));
    crate::script::effect_dispatch::run_effects(
        &mut w,
        &script("set_variable = { SWI_militia_template_level = 5 } SWI_bring_professionalized_divisions_to_the_correct_level = yes"),
        swi,
    );
    assert_eq!(w.script_vars.country_vars[swi as usize].get("SWI_infantry_template_level"), Some(&5.0));
}
