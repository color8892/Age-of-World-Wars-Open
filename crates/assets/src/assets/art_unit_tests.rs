use super::*;
const META: &str = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_x\t24\t8\t3\tcornered\t2\t2\ttrue\n";
#[test]
fn metadata_and_unknown_preserve_geometry() {
    let mut r = ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", META).unwrap();
    let a = r.resolve("GFX_x", "").unwrap();
    assert_eq!(a.metadata.frame_size(), (8, 8));
    assert_eq!(a.image.width, 24);
    assert!(matches!(a.metadata.kind, SpriteKind::Cornered { tiled: true, .. }));
    let b = r.resolve("missing", "").unwrap();
    assert!(b.unknown_dimensions);
    assert!(r.stats.unknown_dimensions.contains("missing"));
    assert!(Rc::ptr_eq(&a.image, &r.resolve("GFX_x", "").unwrap().image));
}
#[test]
fn rejects_bad_metadata_and_cycles_fall_back() {
    assert_eq!(
            parse_metadata("name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nx\t10\t8\t3\tplain\t0\t0\tfalse")
                .unwrap()["x"]
                .width,
            10
        );
    let mut r = ArtResolver::new(ArtMode::Pack, Path::new("."), "icon = { id = GFX_x layers = { GFX_x } }", META).unwrap();
    assert!(r.resolve("GFX_x", "").is_some());
    assert!(!r.stats.failed_sources.is_empty());
    assert!(r.stats.placeholders.contains("GFX_x"));
}
#[test]
fn mode_and_flag_cache() {
    let mut r = ArtResolver::new(ArtMode::Original, Path::new("."), "", META).unwrap();
    assert!(r.resolve("GFX_x", "").is_none());
    let mut r = ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", META).unwrap();
    let a = r.flag("A", &[], [1, 2, 3], 12, 8).unwrap();
    let b = r.flag("A", &[], [1, 2, 3], 12, 8).unwrap();
    let c = r.flag("A", &[], [3, 2, 1], 12, 8).unwrap();
    assert!(Rc::ptr_eq(&a, &b));
    assert!(!Rc::ptr_eq(&a, &c));
}
#[test]
fn generated_flags_are_stable_opaque_and_vary_by_identity() {
    let flag = |identity| generated_flag(identity, [120, 40, 30], 48, 32);
    assert_eq!(flag("GER").rgba, flag("GER").rgba);
    assert!(flag("GER").rgba.chunks(4).all(|pixel| pixel[3] == 255));
    let tags = ["GER", "ENG", "FRA", "SOV", "ITA", "JAP", "USA", "CHI"];
    let distinct: HashSet<_> = tags.iter().map(|tag| flag(tag).rgba).collect();
    assert!(distinct.len() >= 6, "{} of {} flags differ", distinct.len(), tags.len());
    assert_eq!(generated_flag("GER", [1, 2, 3], 1, 1).rgba.len(), 4);
}
#[test]
fn control_strips_shade_each_state_but_long_strips_stay_identical() {
    let pixel = |image: &Image, meta: &Metadata, frame: u32| {
        let (fw, h) = meta.frame_size();
        image.pixel(frame * fw + fw / 2, h / 2)
    };
    let control = Metadata { width: 64, height: 16, frames: 4, kind: SpriteKind::Plain };
    let image = placeholder_with_scale("x", "interface", &control, true, 0);
    let [normal, hover, pressed, disabled] = [0, 1, 2, 3].map(|frame| pixel(&image, &control, frame));
    assert!(hover[0] > normal[0] && pressed[0] < normal[0]);
    assert_ne!(disabled, normal);
    let strip = Metadata { width: 80, height: 16, frames: 5, kind: SpriteKind::Plain };
    let image = placeholder_with_scale("x", "interface", &strip, true, 0);
    assert_eq!(pixel(&image, &strip, 0), pixel(&image, &strip, 4));
}
#[test]
fn lookup_composition_frames_and_cache() {
    let dir = std::env::temp_dir().join(format!("aoww-art-resolver-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Uncompressed 1x1 BGRA TGA, with opaque red pixel.
    let mut bytes = vec![0u8; 18];
    bytes[2] = 2;
    bytes[12] = 1;
    bytes[14] = 1;
    bytes[16] = 32;
    bytes[17] = 0x28;
    bytes.extend_from_slice(&[0, 0, 200, 255]);
    std::fs::write(dir.join("red.tga"), bytes).unwrap();
    let pack = r#"
          icon = { id = base file = red.tga tint = { 128 255 255 255 } }
          icon = { id = layered layers = { base base } }
          alias = { name = GFX_x icon = absent }
          prefix = { prefix = GFX_ icon = absent }
          prefix = { prefix = GFX_x icon = layered }
          category = { prefix = GFX_ name = category }
          default = { category = category icon = base }
          global = base
        "#;
    let mut r = ArtResolver::new(ArtMode::Pack, &dir, pack, META).unwrap();
    let a = r.resolve("GFX_x", "").unwrap();
    assert_eq!(a.image.width, 24);
    assert_eq!(a.image.height, 8);
    assert_eq!(a.image.pixel(0, 0), [100, 0, 0, 255]);
    assert_eq!(a.image.pixel(8, 0), [138, 63, 63, 255], "a single source frame is shaded for the hover state");
    assert!(r.stats.failed_sources.iter().any(|e| e.starts_with("absent:")));
    assert!(!r.stats.placeholders.contains("GFX_x"));
    assert!(Rc::ptr_eq(&a.image, &r.resolve("GFX_x", "").unwrap().image));
    let b = r.resolve("GFX_other", "").unwrap();
    assert_eq!(b.image.pixel(0, 0), [100, 0, 0, 255]);
    let c = r.flag("AAA", &[], [20, 40, 60], 12, 8).unwrap();
    assert_eq!(c.pixel(0, 0), [20, 40, 60, 255]);
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn unknown_metadata_preserves_frames() {
    let meta = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_unknown\t\t\t2\tcornered\t4\t4\tfalse\n";
    let mut r = ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", meta).unwrap();
    let out = r.resolve("GFX_unknown", "").unwrap();
    assert!(out.unknown_dimensions);
    assert_eq!(out.metadata.frame_size(), (64, 64));
    assert_eq!(out.metadata.frames, 2);
}

#[test]
fn wide_strip_preserves_logical_size_with_bounded_raster() {
    let meta = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nwide\t32000\t128\t250\tplain\t0\t0\tfalse\n";
    let mut r = ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", meta).unwrap();
    let out = r.resolve("wide", "").unwrap();
    assert!(!out.unknown_dimensions);
    assert_eq!(out.metadata.frame_size(), (128, 128));
    assert!(out.image.width <= MAX_SIDE);
    assert!(u64::from(out.image.width) * u64::from(out.image.height) <= u64::from(MAX_RASTER_PIXELS));
    let n = r.stats.requests;
    r.clear_pixel_cache();
    assert_eq!(r.stats.requests, n);
    assert!(!Rc::ptr_eq(&out.image, &r.resolve("wide", "").unwrap().image));
}

#[test]
fn precise_mapping_selects_category_without_inventing_art() {
    let pack = r#"category = { prefix = GFX_ name = interface }
            mapping = { name = GFX_x category = focus shared_target = focus_default }"#;
    let mut r = ArtResolver::new(ArtMode::Pack, Path::new("."), pack, META).unwrap();
    let result = r.resolve("GFX_x", "").unwrap();
    assert_eq!(result.image.rgba, placeholder("GFX_x", "focus", &raster_metadata(&result.metadata), true).rgba);
    assert!(r.stats.failed_sources.is_empty());
    assert!(r.stats.placeholders.contains("GFX_x"));
    let explicit = r.resolve("GFX_x", "event").unwrap();
    assert_eq!(explicit.image.rgba, placeholder("GFX_x", "event", &raster_metadata(&explicit.metadata), true).rgba);
}

#[test]
fn aliases_share_adapted_pixels_and_flag_paths_use_exact_mapping() {
    let dir = std::env::temp_dir().join(format!("aoww-art-sharing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut bytes = vec![0u8; 18];
    bytes[2] = 2;
    bytes[12] = 1;
    bytes[14] = 1;
    bytes[16] = 32;
    bytes[17] = 0x28;
    bytes.extend_from_slice(&[0, 0, 200, 255]);
    std::fs::write(dir.join("red.tga"), bytes).unwrap();
    let meta = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nA\t16\t16\t1\tplain\t0\t0\tfalse\nB\t16\t16\t1\tplain\t0\t0\tfalse\n";
    let pack = r#"icon = { id = shared file = red.tga }
            alias = { name = A icon = shared } alias = { name = B icon = shared }
            mapping = { name = "image:gfx/flags/AAA.tga" category = flag shared_target = shared }
            global = shared"#;
    let mut r = ArtResolver::new(ArtMode::Pack, &dir, pack, meta).unwrap();
    let a = r.resolve("A", "").unwrap();
    let b = r.resolve("B", "").unwrap();
    assert!(Rc::ptr_eq(&a.image, &b.image));
    let paths = vec!["gfx\\flags\\AAA.tga".to_owned()];
    let mapped = r.flag("AAA||0", &paths, [20, 40, 60], 12, 8).unwrap();
    assert_eq!(mapped.pixel(0, 0), [200, 0, 0, 255]);
    // Same identity and colour but another candidate path must not reuse the old flag.
    let missing = r.flag("AAA||0", &["gfx/flags/BBB.tga".into()], [20, 40, 60], 12, 8).unwrap();
    assert_eq!(missing.pixel(0, 0), [20, 40, 60, 255]);
    assert!(r.stats.placeholders.contains("flag:AAA||0"));
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn identical_placeholder_labels_share_raster_and_keep_metadata() {
    let meta = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_FOO_first\t16\t16\t1\tplain\t0\t0\tfalse\nGFX_FOO_second\t16\t16\t1\tplain\t0\t0\tfalse\n";
    let mut r = ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", meta).unwrap();
    let a = r.resolve("GFX_FOO_first", "focus").unwrap();
    let b = r.resolve("GFX_FOO_second", "focus").unwrap();
    assert!(Rc::ptr_eq(&a.image, &b.image));
    assert!(r.stats.placeholders.contains("GFX_FOO_first"));
    assert!(r.stats.placeholders.contains("GFX_FOO_second"));
}

#[test]
fn frame_mapping_preserves_semantic_indices_and_clamps() {
    assert_eq!((map_frame(0, 3, 4), map_frame(1, 3, 4), map_frame(2, 3, 4)), (0, 1, 2));
    assert_eq!((map_frame(0, 3, 2), map_frame(1, 3, 2), map_frame(2, 3, 2)), (0, 1, 1));
    assert_eq!((map_frame(0, 3, 1), map_frame(2, 3, 1)), (0, 0));
}

#[test]
fn frame_placeholder_has_no_letters_and_is_not_shared_with_plain_icon() {
    let metadata = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_ABC_frame\t32\t32\t1\tcornered\t4\t4\tfalse\nGFX_ABC_icon\t32\t32\t1\tplain\t0\t0\tfalse\nGFX_DEF_frame\t32\t32\t1\tcornered\t4\t4\tfalse\n";
    let mut r = ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", metadata).unwrap();
    let frame = r.resolve("GFX_ABC_frame", "interface").unwrap();
    let icon = r.resolve("GFX_ABC_icon", "interface").unwrap();
    let second_frame = r.resolve("GFX_DEF_frame", "interface").unwrap();
    assert!(!Rc::ptr_eq(&frame.image, &icon.image));
    assert!(Rc::ptr_eq(&frame.image, &second_frame.image));
    let white = [255, 255, 255, 255];
    assert!(!frame.image.rgba.as_chunks::<4>().0.contains(&white));
    assert!(icon.image.rgba.as_chunks::<4>().0.contains(&white));
    assert_eq!(frame.image.pixel(0, 1), [220, 220, 220, 255]);
    assert_eq!(frame.metadata.logical_frame_size(), (32.0, 32.0));
}

#[test]
fn placeholder_roles_separate_same_name_and_share_same_surface_recipe() {
    let meta = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_ABC\t600\t120\t2\tplain\t0\t0\tfalse\nGFX_DEF\t600\t120\t2\tplain\t0\t0\tfalse\n";
    for mode in [ArtMode::Placeholder, ArtMode::Pack] {
        let mut resolver = ArtResolver::new(mode, Path::new("."), "placeholder_role={name=GFX_ABC role=surface}", meta).unwrap();
        let surface = resolver.resolve("GFX_ABC", "").unwrap();
        let icon = resolver.resolve_with_role("GFX_ABC", "", PlaceholderRole::Icon).unwrap();
        assert!(!Rc::ptr_eq(&surface.image, &icon.image));
        assert!(!surface.image.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
        assert!(icon.image.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
        assert!(
            surface.image.rgba.as_chunks::<4>().0.iter().map(|p| p[3]).eq(icon.image.rgba.as_chunks::<4>().0.iter().map(|p| p[3])),
            "role must not change alpha coverage"
        );
        assert_eq!(surface.metadata.logical_frame_size(), (300.0, 120.0));
        assert_eq!(surface.metadata.frames, 2);
        let second = resolver.resolve_with_role("GFX_DEF", "", PlaceholderRole::Surface).unwrap();
        assert!(Rc::ptr_eq(&surface.image, &second.image));
        assert!(Rc::ptr_eq(&icon.image, &resolver.resolve_with_role("GFX_ABC", "", PlaceholderRole::Icon).unwrap().image));
    }
}
#[test]
fn genuine_icon_label_has_bounded_scale_and_cornered_always_has_no_label() {
    let meta = Metadata { width: 1024, height: 512, frames: 2, kind: SpriteKind::Plain };
    let icon = placeholder("GFX_ABC", "interface", &meta, false);
    let ys = icon
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, p)| **p == [255, 255, 255, 255])
        .map(|(i, _)| i as u32 / icon.width)
        .collect::<Vec<_>>();
    assert!(!ys.is_empty());
    assert!(ys.iter().max().unwrap() - ys.iter().min().unwrap() < 15, "five bitmap rows at max scale three");
    let mut r = ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", META).unwrap();
    assert!(
        !r.resolve_with_role("GFX_x", "", PlaceholderRole::Icon).unwrap().image.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255])
    );
    assert!(Pack::parse("placeholder_role={name=X role=invalid}").is_err());
    assert!(Pack::parse("placeholder_role={name=X role=surface} placeholder_role={name=X role=icon}").is_err());
}
#[test]
fn provided_pack_image_and_shared_source_ignore_fallback_role() {
    let dir = std::env::temp_dir().join(format!("aoww-placeholder-role-pack-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut bytes = vec![0u8; 18];
    bytes[2] = 2;
    bytes[12] = 1;
    bytes[14] = 1;
    bytes[16] = 32;
    bytes[17] = 0x28;
    bytes.extend_from_slice(&[0, 0, 200, 255]);
    std::fs::write(dir.join("source.tga"), bytes).unwrap();
    let mut r = ArtResolver::new(ArtMode::Pack, &dir, "icon={id=GFX_x file=source.tga}", META).unwrap();
    let surface = r.resolve_with_role("GFX_x", "", PlaceholderRole::Surface).unwrap();
    let icon = r.resolve_with_role("GFX_x", "", PlaceholderRole::Icon).unwrap();
    assert!(Rc::ptr_eq(&surface.image, &icon.image));
    assert_eq!(surface.image.pixel(2, 2), [200, 0, 0, 255]);
    assert!(r.stats.placeholders.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn destination_budget_keys_cache_and_does_not_change_source_metadata() {
    let meta = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_ABC\t4096\t2048\t2\tplain\t0\t0\tfalse\n";
    let mut r = ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", meta).unwrap();
    let natural = r.resolve("GFX_ABC", "").unwrap();
    assert_eq!(natural.metadata.logical_frame_size(), (2048.0, 2048.0));
    assert_eq!(natural.image.height, 512);
    assert!(!natural.image.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
    let small = r.resolve_for_height("GFX_ABC", "", PlaceholderRole::Icon, Some(64.0)).unwrap();
    let medium = r.resolve_for_height("GFX_ABC", "", PlaceholderRole::Icon, Some(512.0)).unwrap();
    assert!(!Rc::ptr_eq(&small.image, &medium.image));
    assert!(Rc::ptr_eq(&small.image, &r.resolve_for_height("GFX_ABC", "", PlaceholderRole::Icon, Some(64.0)).unwrap().image));
    assert_eq!(small.metadata.logical_frame_size(), natural.metadata.logical_frame_size());
    assert_eq!(small.metadata.frames, 2);
}

#[test]
fn repository_date_pause_fallback_is_unlettered_and_text_remains_visible() {
    use crate::assets::{
        gfx::{FontDef, GfxDb},
        gui::TextAlign,
        loc::Loc,
        ui::{Rect, Ui},
    };
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let tmp =
        std::env::temp_dir().join(format!("aoww-date-surface-{}-{}-{nonce}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir(&tmp).expect("fresh date font fixture directory");
    std::fs::create_dir(tmp.join("font")).unwrap();
    // A tiny real bitmap font exercises the existing text compositor without native files.
    let mut atlas = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 4, 0, 32, 40];
    atlas.extend([255u8; 64]);
    std::fs::write(tmp.join("font/atlas.tga"), atlas).unwrap();
    let mut font = String::from("common lineHeight=16 base=12\npage id=0 file=\"atlas.tga\"\n");
    for id in 32u32..=126 {
        font.push_str(&format!("char id={id} x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=5 page=0\n"));
    }
    std::fs::write(tmp.join("font/date.fnt"), font).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join("art");
    let pack = std::fs::read_to_string(root.join("icons.pdx")).unwrap();
    let mappings = std::fs::read_to_string(root.join("icon-mappings.pdx")).unwrap();
    let metadata = std::fs::read_to_string(root.join("sprite-metadata.tsv")).unwrap();
    let definitions = format!("{pack}\n{mappings}");
    for mode in [ArtMode::Pack, ArtMode::Placeholder] {
        let mut resolver = ArtResolver::new(mode, &root, &definitions, &metadata).unwrap();
        for (name, frames) in [("GFX_date_pause_button_bg", 1), ("GFX_date_pause_button", 2)] {
            let actual = resolver.resolve(name, "").expect("real date sprite metadata");
            assert!(actual.generated && !actual.unknown_dimensions);
            assert_eq!(actual.metadata.logical_frame_size(), (206.0, 28.0));
            assert_eq!(actual.metadata.frames, frames);
            let plain = resolver.resolve_with_role(name, "", PlaceholderRole::Surface).unwrap();
            let labeled = resolver.resolve_with_role(name, "", PlaceholderRole::Icon).unwrap();
            assert_eq!(actual.image.rgba, plain.image.rgba, "repo definition must select same surface pixels");
            assert_ne!(actual.image.rgba, labeled.image.rgba, "the old DAT mnemonic must not be painted");
            for frame in 0..frames {
                let mut gfx = GfxDb::default();
                gfx.fonts.insert("date-font".into(), FontDef { files: vec!["font/date".into()], color: [255; 4], ..Default::default() });
                let mut ui = Ui::new(&tmp, gfx, Loc { language: "l_english".into(), entries: Default::default() });
                // The font sits in a plain temporary directory, not in a mounted game install.
                ui.set_own_root(true);
                ui.configure_art(mode, &root).unwrap();
                let rect = Rect { x: 0.0, y: 0.0, w: 206.0, h: 28.0 };
                let mut canvas = Image::new(206, 28);
                ui.draw_sprite_with_role(&mut canvas, name, frame + 1, rect, PlaceholderRole::Auto);
                let background = canvas.clone();
                let mut foreground = Image::new(206, 28);
                let text_rect = Rect { x: 22.0, y: 4.0, w: 150.0, h: 16.0 };
                ui.draw_text(&mut foreground, "date-font", "1 January 1936", text_rect, TextAlign::Right, false);
                ui.draw_text(&mut canvas, "date-font", "1 January 1936", text_rect, TextAlign::Right, false);
                let mut visible = 0;
                for ((out, bg), ink) in canvas
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(background.rgba.as_chunks::<4>().0.iter())
                    .zip(foreground.rgba.as_chunks::<4>().0.iter())
                {
                    if ink[3] > 0 {
                        assert_eq!(out, ink, "date text must remain foreground over fallback");
                        assert_ne!(out, bg);
                        visible += 1;
                    }
                }
                assert!(visible > 0, "date must paint actual compositor pixels");
            }
        }
    }
    let mut original = ArtResolver::new(ArtMode::Original, &root, &definitions, &metadata).unwrap();
    assert!(original.resolve("GFX_date_pause_button", "").is_none(), "original source remains delegated");
    std::fs::remove_dir_all(&tmp).unwrap();
}
