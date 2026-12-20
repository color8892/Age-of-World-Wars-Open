//! `.gui` window layouts: a tree of typed elements with positions relative to
//! their parent, anchored by `Orientation` (on the parent) and `origo` (on the
//! element itself).

use super::gfx::{get, get_str};
use crate::pdx::{self, Block, Value};
use std::collections::HashMap;
#[cfg(feature = "gui")]
use std::path::Path;

/// A length that is either absolute pixels or a percentage of the parent.
#[derive(Clone, Copy, Debug, Default)]
pub enum Len {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

impl Len {
    fn parse(v: &Value) -> Len {
        let Some(s) = v.as_str() else { return Len::Auto };
        let s = s.trim();
        if let Some(p) = s.strip_suffix("%%").or_else(|| s.strip_suffix('%')) {
            p.parse().map(Len::Percent).unwrap_or(Len::Auto)
        } else {
            s.parse().map(Len::Px).unwrap_or(Len::Auto)
        }
    }
    pub fn resolve(self, parent: f32, auto: f32) -> f32 {
        match self {
            Len::Auto => auto,
            Len::Px(v) => v,
            Len::Percent(p) => parent * p / 100.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Anchor(pub f32, pub f32);

impl Anchor {
    fn parse(s: &str) -> Anchor {
        match s.to_ascii_lowercase().as_str() {
            "upper_right" => Anchor(1.0, 0.0),
            "lower_left" => Anchor(0.0, 1.0),
            "lower_right" => Anchor(1.0, 1.0),
            "center" | "centre" => Anchor(0.5, 0.5),
            "center_up" | "centre_up" => Anchor(0.5, 0.0),
            "center_down" | "centre_down" => Anchor(0.5, 1.0),
            "left" | "center_left" => Anchor(0.0, 0.5),
            "right" | "center_right" => Anchor(1.0, 0.5),
            _ => Anchor(0.0, 0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TextAlign {
    #[default]
    Left,
    Centre,
    Right,
}

#[derive(Clone, Debug, Default)]
pub struct Element {
    /// Element type in lower case, e.g. `containerwindowtype`, `icontype`.
    pub kind: String,
    pub name: String,
    pub pos: (Len, Len),
    pub size: (Len, Len),
    pub orientation: Anchor,
    pub origo: Anchor,
    pub sprite: Option<String>,
    pub frame: u32,
    pub click_sound: Option<String>,
    pub hover_sound: Option<String>,
    pub scale: f32,
    pub background: Option<String>,
    /// A non-empty `web_link` entry points outside the local game UI.
    pub external_link: bool,
    pub font: Option<String>,
    pub text: Option<String>,
    pub align: TextAlign,
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    pub text_offset: (f32, f32),
    pub children: Vec<Element>,
}

fn parse_element(kind: &str, b: &Block) -> Element {
    let xy = |key: &str| -> (Len, Len) {
        get(b, key)
            .and_then(|v| v.as_block())
            .map(|blk| {
                let x = get(blk, "x").or_else(|| get(blk, "width")).map(Len::parse).unwrap_or(Len::Px(0.0));
                let y = get(blk, "y").or_else(|| get(blk, "height")).map(Len::parse).unwrap_or(Len::Px(0.0));
                (x, y)
            })
            .unwrap_or_default()
    };
    let num = |key: &str| get(b, key).and_then(|v| v.as_f64()).map(aoww_types::cast::f64_to_f32);
    let mut e = Element {
        kind: kind.to_ascii_lowercase(),
        name: get_str(b, "name").unwrap_or("").to_owned(),
        // Sliding panels are positioned off-screen until shown; draw them shown.
        pos: {
            let (x, y) = if get(b, "show_position").is_some() { xy("show_position") } else { xy("position") };
            (if matches!(x, Len::Auto) { Len::Px(0.0) } else { x }, if matches!(y, Len::Auto) { Len::Px(0.0) } else { y })
        },
        size: xy("size"),
        orientation: get_str(b, "orientation").map(Anchor::parse).unwrap_or_default(),
        // `centerPosition = yes`: the position is the element's centre.
        origo: if get_str(b, "centerPosition").is_some_and(|v| v.eq_ignore_ascii_case("yes")) {
            Anchor(0.5, 0.5)
        } else {
            get_str(b, "origo").map(Anchor::parse).unwrap_or_default()
        },
        sprite: get_str(b, "spriteType").or_else(|| get_str(b, "quadTextureSprite")).map(str::to_owned),
        click_sound: get_str(b, "clicksound").map(str::to_owned),
        hover_sound: get_str(b, "oversound").map(str::to_owned),
        frame: aoww_types::cast::f32_to_u32(num("frame").unwrap_or(1.0).max(1.0)),
        scale: num("scale").unwrap_or(1.0),
        background: get(b, "background")
            .and_then(|v| v.as_block())
            .and_then(|bg| get_str(bg, "quadTextureSprite").or_else(|| get_str(bg, "spriteType")))
            .map(str::to_owned),
        external_link: get_str(b, "web_link").is_some_and(|url| !url.trim().is_empty()),
        font: get_str(b, "font").or_else(|| get_str(b, "buttonFont")).map(str::to_owned),
        text: get_str(b, "text").or_else(|| get_str(b, "buttonText")).map(str::to_owned),
        align: match get_str(b, "format").unwrap_or("").to_ascii_lowercase().as_str() {
            "centre" | "center" => TextAlign::Centre,
            "right" => TextAlign::Right,
            _ => TextAlign::Left,
        },
        max_width: num("maxWidth"),
        max_height: num("maxHeight"),
        text_offset: get(b, "text_offset")
            .and_then(|v| v.as_block())
            .map(|o| {
                (
                    aoww_types::cast::f64_to_f32(get(o, "x").and_then(|v| v.as_f64()).unwrap_or(0.0)),
                    aoww_types::cast::f64_to_f32(get(o, "y").and_then(|v| v.as_f64()).unwrap_or(0.0)),
                )
            })
            .unwrap_or((0.0, 0.0)),
        children: Vec::new(),
    };
    if e.kind == "buttontype" || e.kind == "guibuttontype" || e.kind == "checkboxtype" {
        e.align = TextAlign::Centre;
    }
    for item in &b.items {
        if let (Some(k), Some(child)) = (item.key, item.value.as_block())
            && k.to_ascii_lowercase().ends_with("type")
            && get_str(child, "name").is_some()
        {
            e.children.push(parse_element(k, child));
        }
    }
    e
}

/// All top-level windows from every `.gui` file, by name.
#[cfg(feature = "gui")]
pub fn load_all(game_dir: &Path) -> HashMap<String, Element> {
    use rayon::prelude::{IntoParallelRefIterator, ParallelIterator};
    let mut files = Vec::new();
    super::gfx::collect_files(&game_dir.join("interface"), "gui", &mut files);
    files.sort();
    let parsed: Vec<Vec<Element>> = files
        .par_iter()
        .map(|f| {
            let Ok(text) = pdx::read_text(f) else { return Vec::new() };
            let (root, _) = pdx::parse(&text);
            let mut elems = Vec::new();
            for item in &root.items {
                let Some(types) = item.value.as_block() else { continue };
                if !item.key.is_some_and(|k| k.eq_ignore_ascii_case("guiTypes")) {
                    continue;
                }
                for w in &types.items {
                    if let (Some(k), Some(b)) = (w.key, w.value.as_block()) {
                        let e = parse_element(k, b);
                        if !e.name.is_empty() {
                            elems.push(e);
                        }
                    }
                }
            }
            elems
        })
        .collect();
    let mut out = HashMap::new();
    for elems in parsed {
        for e in elems {
            out.insert(e.name.clone(), e);
        }
    }
    out
}

/// Remove named elements from the loaded GUI tree, including named top-level
/// windows. This edits only the runtime copy of the original layouts.
pub fn remove_named_elements(windows: &mut HashMap<String, Element>, names: &[&str]) -> usize {
    let mut removed = 0;
    windows.retain(|name, root| {
        if names.contains(&name.as_str()) || names.contains(&root.name.as_str()) {
            removed += 1;
            false
        } else {
            removed += remove_named_children(root, names);
            true
        }
    });
    removed
}

/// Remove named elements whose names begin with one of `prefixes`.
pub fn remove_named_prefixes(windows: &mut HashMap<String, Element>, prefixes: &[&str]) -> usize {
    let mut removed = 0;
    windows.retain(|name, root| {
        if prefixes.iter().any(|prefix| name.starts_with(prefix) || root.name.starts_with(prefix)) {
            removed += 1;
            false
        } else {
            removed += remove_named_prefix_children(root, prefixes);
            true
        }
    });
    removed
}

fn remove_named_prefix_children(parent: &mut Element, prefixes: &[&str]) -> usize {
    let old_len = parent.children.len();
    parent.children.retain(|child| !prefixes.iter().any(|prefix| child.name.starts_with(prefix)));
    let mut removed = old_len - parent.children.len();
    for child in &mut parent.children {
        removed += remove_named_prefix_children(child, prefixes);
    }
    removed
}

/// Remove elements that declare an external browser URL.
pub fn remove_external_links(windows: &mut HashMap<String, Element>) -> usize {
    let mut removed = 0;
    windows.retain(|_, root| {
        if root.external_link {
            removed += 1;
            false
        } else {
            removed += remove_external_link_children(root);
            true
        }
    });
    removed
}

fn remove_external_link_children(parent: &mut Element) -> usize {
    let old_len = parent.children.len();
    parent.children.retain(|child| !child.external_link);
    let mut removed = old_len - parent.children.len();
    for child in &mut parent.children {
        removed += remove_external_link_children(child);
    }
    removed
}

fn remove_named_children(parent: &mut Element, names: &[&str]) -> usize {
    let old_len = parent.children.len();
    parent.children.retain(|child| !names.contains(&child.name.as_str()));
    let mut removed = old_len - parent.children.len();
    for child in &mut parent.children {
        removed += remove_named_children(child, names);
    }
    removed
}

#[cfg(test)]
#[path = "gui_unit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "gui_audio_metadata_tests.rs"]
mod audio_metadata_tests;
