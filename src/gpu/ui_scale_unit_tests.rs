use super::*;
#[test]
fn validation_rejects_nonfinite_and_outside_values() {
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0, 0.79, 1.51, f32::MAX] {
        assert_eq!(validated(v), 1.0);
    }
    for v in [0.8, 1.0, 1.25, 1.5] {
        assert_eq!(validated(v), v);
    }
}
#[test]
fn desktop_scale_keeps_the_minimum_workspace() {
    for (width, height) in [(1920, 1080), (2560, 1440)] {
        let full = Viewport::new((width, height), 1.0);
        assert!(full.identity());
        let scaled = Viewport::new((width, height), 1.5);
        assert_eq!(scaled.logical, ((2 * width).div_ceil(3), (2 * height).div_ceil(3)));
        assert_eq!(
            scaled.logical_pixel(Vec2::new((width - 1) as f32, (height - 1) as f32)),
            Some((scaled.logical.0 - 1, scaled.logical.1 - 1))
        );
    }
    assert_eq!(Viewport::new((1280, 720), 1.5).logical, (1280, 720));
}
#[test]
fn default_preserves_pixels_and_nondefault_render_hit_share_bounds() {
    let identity = Viewport::new((1600, 900), 1.0);
    assert!(identity.identity());
    let mut logical = Image::new(1600, 900);
    logical.rgba[0..4].copy_from_slice(&[80, 20, 60, 255]);
    assert_eq!(identity.present(&logical).rgba, logical.rgba);
    for scale in [0.8, 1.05, 1.25] {
        let v = Viewport::new((1601, 901), scale);
        let mut src = Image::new(v.logical.0, v.logical.1);
        for y in 20..40 {
            for x in 10..30 {
                let off = ((y * src.width + x) * 4) as usize;
                src.rgba[off..off + 4].copy_from_slice(&[255, 30, 10, 255]);
            }
        }
        let r = v.physical_rect([10.0, 20.0, 20.0, 20.0]);
        let center = Vec2::new(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let p = v.logical_point(center);
        assert!(assets::ui::Rect { x: 10.0, y: 20.0, w: 20.0, h: 20.0 }.contains(p.x, p.y));
        assert_eq!(v.present(&src).pixel(center.x as u32, center.y as u32)[3], 255);
    }
}
#[test]
fn small_window_keeps_workspace_reachable() {
    for physical in [(800, 600), (480, 320), (1, 1)] {
        let v = Viewport::new(physical, 1.25);
        assert!(v.logical.0 >= 1280 && v.logical.1 >= 720);
        let r = v.physical_rect([0.0, 0.0, 1280.0, 720.0]);
        assert!(r[2] <= physical.0 as f32 && r[3] <= physical.1 as f32);
    }
}
#[test]
fn scaled_layers_keep_physical_world_position_and_premultiplied_alpha() {
    let v = Viewport::new((1600, 900), 1.25);
    let mut lower = Image::new(v.logical.0, v.logical.1);
    lower.rgba[0..4].copy_from_slice(&[50, 25, 0, 128]);
    let mut physical = v.present(&lower);
    // This physical marker represents an already projected map annotation.
    let off = ((400 * physical.width + 600) * 4) as usize;
    physical.rgba[off..off + 4].copy_from_slice(&[0, 255, 0, 255]);
    let mut upper = Image::new(v.logical.0, v.logical.1);
    upper.rgba[0..4].copy_from_slice(&[0, 0, 40, 128]);
    v.blend(&mut physical, &upper);
    v.blend(&mut lower, &upper);
    assert_eq!(physical.pixel(600, 400), [0, 255, 0, 255]);
    assert_eq!(physical.pixel(0, 0), [24, 12, 40, 191]);
    assert_eq!(lower.pixel(480, 320)[3], 0, "world marker is absent from UI hit mask");
}
#[test]
fn alpha_sampler_matches_display_at_adjacent_pixels_and_subpixel_cursors() {
    for physical in [(1600, 900), (1601, 901), (480, 320)] {
        for scale in [0.8, 1.05, 1.25] {
            let v = Viewport::new(physical, scale);
            let mut ui = Image::new(v.logical.0, v.logical.1);
            // Frequent independent vertical/horizontal opaque edges, not
            // a center-only or a forward/inverse geometry identity test.
            for y in 0..ui.height.min(100) {
                for x in 0..ui.width.min(100) {
                    if (x % 3 == 2) ^ (y % 5 == 1) {
                        let off = ((y * ui.width + x) * 4) as usize;
                        ui.rgba[off..off + 4].copy_from_slice(&[210, 40, 80, 255]);
                    }
                }
            }
            let displayed = v.present(&ui);
            for y in 0..48 {
                for x in 0..64 {
                    for fraction in [0.0, 0.01, 0.49, 0.99] {
                        let cursor = Vec2::new(x as f32 + fraction, y as f32 + fraction);
                        let (sx, sy) = v.logical_pixel(cursor).unwrap();
                        assert_eq!(ui.pixel(sx, sy)[3], displayed.pixel(x, y)[3], "physical={physical:?} scale={scale} cursor={cursor:?}");
                    }
                }
            }
            for cursor in [
                Vec2::new(-0.01, 0.0),
                Vec2::new(0.0, -0.01),
                Vec2::new(physical.0 as f32, 0.0),
                Vec2::new(0.0, physical.1 as f32),
                Vec2::splat(f32::NAN),
                Vec2::splat(f32::INFINITY),
            ] {
                assert!(v.logical_pixel(cursor).is_none());
            }
        }
    }
    let v = Viewport::new((1600, 900), 1.25);
    assert_eq!(v.logical_pixel(Vec2::new(2.0, 0.0)), Some((2, 0)), "regression: displayed logical 2 must not sample logical 1");
}
#[test]
fn generated_glyph_logical_cap_scales_with_player_viewport_presentation() {
    use crate::assets::{
        art::ArtMode,
        gfx::GfxDb,
        loc::Loc,
        ui::{Rect, Ui},
    };
    let dir = std::env::temp_dir().join(format!("aoww-logical-placeholder-scale-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("icons.pdx"), "").unwrap();
    std::fs::write(dir.join("icon-mappings.pdx"), "").unwrap();
    std::fs::write(
        dir.join("sprite-metadata.tsv"),
        "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_ABC\t2048\t2048\t1\tplain\t0\t0\tfalse\n",
    )
    .unwrap();
    let mut ui =
        Ui::new(std::path::Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    ui.configure_art(ArtMode::Placeholder, &dir).unwrap();
    let span = |image: &Image| {
        let rows = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, p)| **p == [255, 255, 255, 255])
            .map(|(i, _)| i as u32 / image.width)
            .collect::<Vec<_>>();
        if rows.is_empty() { 0 } else { rows.last().unwrap() - rows[0] + 1 }
    };
    for scale in [0.8, 1.0, 1.25] {
        let viewport = Viewport::new((1600, 900), scale);
        let mut logical = Image::new(viewport.logical.0, viewport.logical.1);
        ui.draw_sprite(&mut logical, "GFX_ABC", 1, Rect { x: 40.0, y: 40.0, w: 64.0, h: 64.0 });
        let logical_span = span(&logical);
        assert!(logical_span > 0 && logical_span <= 15);
        let physical = viewport.present(&logical);
        let ratio = viewport.physical.1 as f32 / viewport.logical.1 as f32;
        let expected = logical_span as f32 * ratio;
        assert!((span(&physical) as f32 - expected).abs() <= 1.0, "player UI scale applies after logical cap");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn large_panels_stay_inside_full_hd_at_maximum_scale() {
    for min in [(1856, 900), (1280, 800)] {
        let v = Viewport::fit((1920, 1080), 1.5, min);
        assert!(v.logical.0 >= min.0 && v.logical.1 >= min.1);
    }
    assert_eq!(Viewport::new((1920, 1080), 1.5).logical, (1280, 720));
}

#[test]
fn settings_show_fitted_scale_in_the_existing_value_field() {
    let small = Viewport::fit((1280, 720), 1.0, (1280, 800));
    assert_eq!(scale_label(small, 1.0), "100% → 90%");
    assert_eq!(scale_label(Viewport::new((1920, 1080), 1.0), 1.0), "100%");
}
