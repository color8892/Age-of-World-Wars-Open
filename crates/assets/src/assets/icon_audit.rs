//! CPU-only all-definition audit. This deliberately does not claim runtime
//! reachability, dynamic panel coverage, visual alignment, or desktop success.
use super::gui::Element;
#[cfg(feature = "gui")]
use super::{
    art::{ArtMode, ArtStats},
    gfx, gui,
    image::Image,
    loc::Loc,
    ui::{Rect, Ui},
};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "gui")]
use std::path::Path;

fn references(element: &Element, sprites: &mut BTreeSet<String>, fonts: &mut BTreeSet<String>, count: &mut usize) {
    *count += 1;
    if let Some(name) = &element.sprite
        && !name.is_empty()
    {
        sprites.insert(name.clone());
    }
    if let Some(name) = &element.background
        && !name.is_empty()
    {
        sprites.insert(name.clone());
    }
    if let Some(name) = &element.font
        && !name.is_empty()
    {
        fonts.insert(name.clone());
    }
    for child in &element.children {
        references(child, sprites, fonts, count);
    }
}

/// Diagnostics use parsed GUI baseline frames and resolved logical metadata.
/// Hover candidates are classified separately: native buttons deliberately use
/// next-frame hover and clamp when no separate hover frame exists.
fn frame_geometry_diagnostics(
    element: &Element,
    parent: &str,
    metadata: &BTreeMap<String, (u32, bool, u32, u32)>,
    clamps: &mut Vec<serde_json::Value>,
    geometry: &mut Vec<serde_json::Value>,
) {
    let path = format!("{parent}/{}", element.name);
    if !element.scale.is_finite() || element.scale <= 0.0 {
        geometry.push(serde_json::json!({"element":path,"reason":"nonpositive_or_nonfinite_scale","scale":element.scale.to_string()}));
    }
    for (role, name, requested) in [("sprite", element.sprite.as_ref(), element.frame), ("background", element.background.as_ref(), 1)] {
        let Some(name) = name else { continue };
        if name.is_empty() {
            continue;
        }
        let Some(&(frames, unknown, width, height)) = metadata.get(name) else {
            geometry.push(serde_json::json!({"element":path,"sprite":name,"role":role,"reason":"unresolved_native_geometry"}));
            continue;
        };
        if unknown || frames == 0 || width == 0 || height == 0 {
            geometry.push(serde_json::json!({"element":path,"sprite":name,"role":role,"reason":"unknown_native_geometry",
                "frames":frames,"width":width,"height":height}));
        }
        if requested < 1 || requested > frames {
            clamps.push(serde_json::json!({"element":path,"sprite":name,"role":role,"classification":"explicit_frame_out_of_range",
                "requested_frame":requested,"effective_frame":requested.clamp(1,frames.max(1)),"frames":frames,"rendered_in_baseline":true}));
        } else if role == "sprite" && matches!(element.kind.as_str(), "buttontype" | "guibuttontype" | "checkboxtype") {
            let hover = requested.saturating_add(1);
            if hover > frames {
                clamps.push(serde_json::json!({"element":path,"sprite":name,"role":role,"classification":"legal_hover_clamp_candidate",
                    "requested_frame":hover,"effective_frame":hover.clamp(1,frames.max(1)),"frames":frames,"rendered_in_baseline":false}));
            }
        }
    }
    for child in &element.children {
        frame_geometry_diagnostics(child, &path, metadata, clamps, geometry);
    }
}

#[cfg(feature = "gui")]
fn clear_window_state(ui: &mut Ui) {
    ui.clear_controls();
    ui.missing.clear();
    ui.hidden.clear();
    ui.text_overrides.clear();
    ui.image_overrides.clear();
    ui.image_override_sizes.clear();
    ui.frame_overrides.clear();
    ui.pos_offsets.clear();
    ui.clickable.clear();
    ui.hovered = None;
    ui.clear_art_pixel_cache();
    ui.clear_original_ui_pixel_cache();
    if let Some(mut art) = ui.art_mut() {
        art.stats = ArtStats::default();
    }
}

#[cfg(feature = "gui")]
pub fn write_report(game: &Path, language: &str, mode: ArtMode, art_dir: &Path, size: (u32, u32), out: &Path) -> Result<(), String> {
    if size.0 == 0 || size.1 == 0 || u64::from(size.0) * u64::from(size.1) > 16_777_216 {
        return Err("art audit size must be nonzero and at most 16777216 pixels".into());
    }
    let (layout, own) = super::ui_source::active_root(game);
    let windows = gui::load_all(&layout);
    if windows.is_empty() {
        return Err(format!("art audit found no GUI windows in {}", layout.display()));
    }
    let mut ui = Ui::from_active_layout(game, gfx::load_for_ui(game), Loc::load_for_ui(game, language));
    ui.configure_art(mode, art_dir)?;
    let mut reports = BTreeMap::new();
    let (mut requested, mut resolved, mut fallback, mut unknown, mut failed, mut missing, mut font_missing, mut reads) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0u64);
    let (mut explicit_frame_errors, mut legal_hover_clamps, mut unknown_geometry, mut invalid_borders) = (0usize, 0usize, 0usize, 0usize);
    let mut names: Vec<_> = windows.iter().collect();
    names.sort_by(|a, b| a.0.cmp(b.0));
    for (name, window) in names {
        clear_window_state(&mut ui);
        let before_reads = ui.original_ui_image_reads();
        let mut sprite_names = BTreeSet::new();
        let mut font_names = BTreeSet::new();
        let mut elements = 0;
        references(window, &mut sprite_names, &mut font_names, &mut elements);
        // Preflight each distinct definition reference through the same resolver
        // used below. Counts describe unique names per window, not blit calls.
        let mut unresolved = BTreeSet::new();
        let mut metadata = BTreeMap::new();
        let mut invalid_border_names = BTreeSet::new();
        for name in &sprite_names {
            if let Some(sprite) = ui.resolve_sprite(name) {
                if !sprite.unknown_dimensions && sprite.metadata.border_exceeds() {
                    invalid_border_names.insert(name.clone());
                }
                metadata.insert(
                    name.clone(),
                    (sprite.metadata.frames, sprite.unknown_dimensions, sprite.metadata.width, sprite.metadata.height),
                );
            } else {
                unresolved.insert(name.clone());
            }
        }
        let (mut frame_diagnostics, mut geometry_diagnostics) = (Vec::new(), Vec::new());
        frame_geometry_diagnostics(window, "", &metadata, &mut frame_diagnostics, &mut geometry_diagnostics);
        let explicit_errors =
            frame_diagnostics.iter().filter(|d| d.get("classification").is_some_and(|v| v == "explicit_frame_out_of_range")).count();
        let hover_clamps = frame_diagnostics.len() - explicit_errors;
        explicit_frame_errors += explicit_errors;
        legal_hover_clamps += hover_clamps;
        unknown_geometry += geometry_diagnostics.len();
        invalid_borders += invalid_border_names.len();
        let bad_fonts: BTreeSet<_> = font_names.iter().filter(|name| ui.font(name).is_none()).cloned().collect();
        let mut canvas = Image::new(size.0, size.1);
        ui.draw_element(&mut canvas, window, Rect { x: 0.0, y: 0.0, w: size.0 as f32, h: size.1 as f32 });
        let nonfont_missing: BTreeSet<_> = ui
            .missing
            .iter()
            .filter(|s| !s.starts_with("font "))
            .cloned()
            .chain(unresolved.iter().map(|n| format!("sprite {n}")))
            .collect();
        let font_errors: BTreeSet<_> = ui
            .missing
            .iter()
            .filter(|s| s.starts_with("font "))
            .cloned()
            .chain(bad_fonts.iter().map(|n| format!("font {n}: unavailable")))
            .collect();
        let (placeholders, dimensions, sources, resolver_requests) = if let Some(stats) = ui.art_stats() {
            (
                stats.placeholders.iter().cloned().collect::<BTreeSet<_>>(),
                stats.unknown_dimensions.iter().cloned().collect::<BTreeSet<_>>(),
                stats.failed_sources.iter().cloned().collect::<BTreeSet<_>>(),
                stats.requests,
            )
        } else {
            (BTreeSet::new(), BTreeSet::new(), BTreeSet::new(), 0)
        };
        let image_reads = ui.original_ui_image_reads() - before_reads;
        let good = sprite_names.len() - unresolved.len();
        requested += sprite_names.len();
        resolved += good;
        fallback += placeholders.len();
        unknown += dimensions.len();
        failed += sources.len();
        missing += nonfont_missing.len();
        font_missing += font_errors.len();
        reads += image_reads;
        reports.insert(name.clone(),serde_json::json!({
            "elements":elements,"requested":sprite_names.len(),"resolved":good,"fallback":placeholders.len(),
            "unknown_dimensions":dimensions.len(),"failed_sources":sources.len(),"original_UI_image_reads":image_reads,
            "missing":nonfont_missing.len(),"font_missing":font_errors.len(),"resolver_requests":resolver_requests,
            "explicit_frame_out_of_range":explicit_errors,"clamped_baseline_frames":explicit_errors,"legal_hover_clamp_candidates":hover_clamps,"unknown_geometry":geometry_diagnostics.len(),
            "clamped_frame_diagnostics":frame_diagnostics,"unknown_geometry_details":geometry_diagnostics,
            "invalid_borders":invalid_border_names.len(),"invalid_border_names":invalid_border_names,
            "requested_names":sprite_names,"unresolved_names":unresolved,"fallback_names":placeholders,
            "unknown_dimension_names":dimensions,"failed_source_details":sources,"missing_details":nonfont_missing,"font_missing_details":font_errors,
            "visual_alignment":"NOT_VERIFIED"
        }));
    }
    let report = serde_json::json!({
        "schema":2,"scope":"headless/all-definition","runtime_dynamic_states":"NOT_RUN",
        "visual_alignment":"NOT_VERIFIED","desktop":"NOT_RUN","mode":format!("{mode:?}").to_ascii_lowercase(),
        "ui_source": if own { "own" } else { "original" },
        "art_dir":art_dir.to_string_lossy(),"size":[size.0,size.1],"window_count":reports.len(),
        "count_semantics":"sum of distinct names per window; resolver_requests includes sizing, preflight and draw calls; image reads count Ui cache misses, excluding fonts",
        "requested":requested,"resolved":resolved,"fallback":fallback,"unknown_dimensions":unknown,"failed_sources":failed,
        "original_UI_image_reads":reads,"missing":missing,"font_missing":font_missing,"windows":reports,
        "explicit_frame_out_of_range":explicit_frame_errors,"clamped_baseline_frames":explicit_frame_errors,"legal_hover_clamp_candidates":legal_hover_clamps,"unknown_geometry":unknown_geometry,"invalid_borders":invalid_borders,
        "frame_count_semantics":"element/reference occurrences; hover candidates are not baseline draws",
        "frame_validation":"STATIC_PARSED_BASELINE_RANGES_ONLY; GUI loader already normalizes frames below 1; missing=0 does not imply valid frames or layout",
        "geometry_validation":"native metadata, border and scale diagnostics only; final positions/clipping/visual alignment NOT_VERIFIED",
        "hover_semantics":"next-frame clamp is retained; hover candidates are predicted and not rendered by baseline all-definition drawing"
    });
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(out, serde_json::to_string_pretty(&report).map_err(|e| e.to_string())? + "\n").map_err(|e| e.to_string())?;
    println!("art audit: {} windows, {} unresolved, {} unknown dimensions; wrote {}", windows.len(), missing, unknown, out.display());
    Ok(())
}

#[cfg(test)]
#[path = "icon_audit_unit_tests.rs"]
mod tests;
