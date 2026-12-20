use super::*;
use crate::assets::art::{ArtMode, ArtResolver};
use crate::view::presentation::CountryAppearance;
#[test]
fn placeholder_flags_follow_identity_colour_and_handle_changes() {
    let path = Path::new("missing-art-test-game");
    let mut front = Frontend::new(path);
    let meta = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\n";
    let resolver = Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, path, "", meta).unwrap()));
    front.set_art(Some(resolver.clone()));
    let mut a = CountryAppearance {
        country: 0,
        original_tag: "AAA".into(),
        cosmetic_tag: None,
        party: "x".into(),
        name_keys: Vec::new(),
        flag_paths: vec!["not-present".into()],
        flag_cache_key: "AAA||x".into(),
        ui_color: [10, 20, 30],
    };
    let first = front.live_flag(path, &a).unwrap();
    assert!(Rc::ptr_eq(&first, &front.live_flag(path, &a).unwrap()));
    a.ui_color = [50, 60, 70];
    let second = front.live_flag(path, &a).unwrap();
    assert_ne!(first.pixel(0, 0), second.pixel(0, 0));
    a.flag_cache_key = "AAA|NEW|x".into();
    let third = front.live_flag(path, &a).unwrap();
    assert!(!Rc::ptr_eq(&second, &third));
    front.set_art(None);
    assert!(front.live_flag(path, &a).is_none());
    front.set_art(Some(resolver));
    assert!(front.live_flag(path, &a).is_some());
}
