use super::*;
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native font/UI assets; centralized verification only")]
fn actual_audio_button_pixels_keep_caption_and_surface_role_without_poisoning_icon_cache() {
    let game = crate::testkit::game_dir().expect("native font required, no silent skip");
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let art = std::env::temp_dir().join(format!("aoww-audio-role-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&art).unwrap();
    std::fs::write(art.join("icons.pdx"), "").unwrap();
    std::fs::write(art.join("icon-mappings.pdx"), "").unwrap();
    // Deliberately plain/known-size metadata covers the role bug even when
    // native backdrop metadata normally happens to be a nine-slice.
    std::fs::write(art.join("sprite-metadata.tsv"),"name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_standard_button_142\t48\t48\t1\tplain\t0\t0\tfalse\nGFX_tiled_bg\t48\t48\t1\tplain\t0\t0\tfalse\n").unwrap();
    for mode in [crate::assets::art::ArtMode::Placeholder, crate::assets::art::ArtMode::Pack] {
        let (mut ui, _windows) = super::super::new_ui(&game, "english");
        ui.configure_art(mode, &art).unwrap();
        let rect = Rect { x: 0.0, y: 0.0, w: 136.0, h: 28.0 };
        let mut blank = Image::new(136, 28);
        button(&mut ui, &mut blank, "actual_test_button", "", rect);
        assert!(
            !blank.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]),
            "actual captioned-button helper must not generate an icon abbreviation"
        );
        let mut caption = Image::new(136, 28);
        button(&mut ui, &mut caption, "actual_test_button", "Play", rect);
        assert!(ui.labels.iter().any(|(label, _)| label == "Play"));
        assert_ne!(caption.rgba, blank.rgba, "real native font caption must be painted");
        assert!(ui.hits.iter().any(|hit| hit.name == "actual_test_button" && hit.rect.w == 136.0));
        assert_eq!(ui.sprite_size("GFX_standard_button_142"), Some((48.0, 48.0)));
        let mut icon = Image::new(136, 28);
        ui.draw_sprite(&mut icon, "GFX_standard_button_142", 1, rect);
        assert!(
            icon.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]),
            "same-name true icon retains abbreviation through role-separated cache"
        );
        let mut audio = Controller::default();
        audio.open = true;
        let mut full = Image::new(1280, 720);
        draw(&mut ui, &mut full, &audio, false);
        assert!(ui.hits.iter().any(|hit| hit.name == "audio_close"));
        assert!(ui.hits.iter().any(|hit| hit.name == "audio_next"));
        let mut background = Image::new(760, 600);
        ui.draw_surface_sprite(&mut background, "GFX_tiled_bg", 1, Rect { x: 0.0, y: 0.0, w: 760.0, h: 600.0 });
        assert!(!background.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
        assert!(ui.art_stats().unwrap().placeholders.contains("GFX_standard_button_142"));
    }
    std::fs::remove_dir_all(art).unwrap();
}
