use super::*;
#[test]
fn graphics_settings_route_quality_and_only_advertised_modes() {
    let mut s = SettingsUi::open(&Config::default(), (1280, 720), vec![]);
    s.sample_choices = vec![1, 4];
    s.refresh_choices = vec![0, 60_000, 144_000];
    for (id, expected) in [("increase_multisample_button", 4), ("increase_multisample_button", 1), ("decrease_multisample_button", 4)] {
        assert!(matches!(s.click(id),Some(Click::Action(Action::Graphics(g))) if g.samples==expected));
    }
    for id in [
        "increase_tex_quality_button",
        "decrease_tex_quality_button",
        "full_map_res_checkbox",
        "hq_shaders_checkbox",
        "cities_checkbox",
        "shadows_checkbox",
        "water_refl_checkbox",
    ] {
        assert!(matches!(s.click(id), Some(Click::Action(Action::Graphics(_)))), "{id}");
        assert!(!UNSUPPORTED.contains(&id));
    }
    assert!(matches!(s.click("increase_refreshrate_button"), Some(Click::Action(Action::RefreshRate(60_000)))));
    assert!(matches!(s.click("decrease_refreshrate_button"), Some(Click::Action(Action::RefreshRate(0)))));
    s.video_pending = true;
    assert!(matches!(s.click("increase_refreshrate_button"), Some(Click::Handled)));
    assert_eq!(s.refresh_millihertz, 0);
}
