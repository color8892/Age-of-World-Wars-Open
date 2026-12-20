//! Country registration and color precedence are independent of simulation state.
use crate::pdx;
use crate::world_data::{Country, parse_color, script_files};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Declaration {
    tag: String,
    path: String,
}

impl Declaration {
    pub fn load(&self, common: &Path) -> Country {
        let Self { tag, path } = self;
        let (color, ui_color) = pdx::read_text(&common.join(path))
            .ok()
            .map(|text| {
                let (root, _) = pdx::parse(&text);
                (root.get("color").and_then(parse_color).unwrap_or([128; 3]), root.get("color_ui").and_then(parse_color))
            })
            .unwrap_or(([128; 3], None));
        Country { tag: tag.clone(), color, ui_color }
    }
}

/// Resolve the accepted declarations in input order so country IDs remain stable.
/// Core uses an indexed parallel iterator. Parser tests use the same loader sequentially.
pub fn load_countries(
    game_dir: &Path,
    mut duplicate: impl FnMut(&str, &Path, &Path),
    resolve: impl FnOnce(&[Declaration], &Path) -> Vec<Country>,
) -> (Vec<Country>, HashMap<String, u16>) {
    let mut entries: Vec<Declaration> = Vec::new();
    // Native country declaration registration keeps the first accepted tag.
    // This does not certify our file enumeration as native mount order.
    // The bool limits diagnostics to one per repeated tag.
    let mut first_sources: HashMap<String, (PathBuf, bool)> = HashMap::new();
    for file in script_files(&game_dir.join("common/country_tags")) {
        let Ok(text) = pdx::read_text(&file) else { continue };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            if let (Some(tag), Some(path)) = (item.key, item.value.as_str())
                && tag.len() == 3
                && path.ends_with(".txt")
            {
                if let Some((first, warned)) = first_sources.get_mut(tag) {
                    if !*warned {
                        duplicate(tag, &file, first);
                        *warned = true;
                    }
                    continue;
                }
                first_sources.insert(tag.to_owned(), (file.clone(), false));
                entries.push(Declaration { tag: tag.to_owned(), path: path.to_owned() });
            }
        }
    }
    let common = game_dir.join("common");
    let mut countries = resolve(&entries, &common);
    let tag_index: HashMap<String, u16> = countries.iter().enumerate().map(|(i, c)| (c.tag.clone(), aoww_types::cast::to_u16(i))).collect();

    // colors.txt overrides the per-country file.
    if let Ok(text) = pdx::read_text(&common.join("countries/colors.txt")) {
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            let (Some(tag), Some(block)) = (item.key, item.value.as_block()) else { continue };
            if let (Some(&i), Some(c)) = (tag_index.get(tag), block.get("color").and_then(parse_color))
                && let Some(entry) = countries.get_mut(i as usize)
            {
                entry.color = c;
            }
            if let (Some(&i), Some(c)) = (tag_index.get(tag), block.get("color_ui").and_then(parse_color))
                && let Some(entry) = countries.get_mut(i as usize)
            {
                entry.ui_color = Some(c);
            }
        }
    }
    (countries, tag_index)
}

#[cfg(test)]
#[path = "country_declaration_tests.rs"]
mod tests;
