//! File-backed menu and map projections independent of the simulation engine.
use crate::view::presentation::{Bookmark, BookmarkCountry, CountryInfo};
use aoww_script as pdx;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

/// Template name keys in the original sorted, recursive file order.
/// Localisation availability and the direct-id preference belong to the renderer.
pub fn faction_name_keys(game_dir: &Path, faction_id: &str) -> Vec<String> {
    fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                collect(&p, out);
            } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    collect(&game_dir.join("common/factions/templates"), &mut files);
    let mut keys = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let (root, _) = pdx::parse(&text);
        for item in &root.items {
            if item.key.is_some_and(|k| k.eq_ignore_ascii_case(faction_id))
                && let Some(b) = item.value.as_block()
                && let Some(name) =
                    b.items.iter().find(|i| i.key.is_some_and(|k| k.eq_ignore_ascii_case("name"))).and_then(|i| i.value.as_str())
            {
                keys.push(name.to_owned());
            }
        }
    }
    keys
}

fn names(b: Option<&pdx::Block>) -> Vec<String> {
    b.map(|b| b.items.iter().filter(|i| i.key.is_none()).filter_map(|i| i.value.as_str()).map(str::to_owned).collect()).unwrap_or_default()
}

/// Loads the bookmarks the engine can start: only 1936, the only start date
/// whose history it simulates.
pub fn load_bookmarks(game_dir: &Path) -> Vec<Bookmark> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(game_dir.join("common/bookmarks")) else { return out };
    let mut files: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    files.sort();
    for f in files {
        let Ok(src) = pdx::read_text(&f) else { continue };
        let (root, _) = pdx::parse(&src);
        let Some(list) = root.get_block("bookmarks") else { continue };
        for item in list.get_all("bookmark") {
            let Some(b) = item.as_block() else { continue };
            let date: Vec<u32> = b.get_str("date").unwrap_or("").split('.').filter_map(|p| p.parse().ok()).collect();
            if date.first() != Some(&1936) {
                continue;
            }
            let mut countries: Vec<BookmarkCountry> = Vec::new();
            for c in &b.items {
                let (Some(tag), Some(cb)) = (c.key, c.value.as_block()) else { continue };
                // Each tag once (the game lists a version per DLC), no placeholder.
                if tag.len() != 3 || tag == "---" || countries.iter().any(|x| x.tag == tag) {
                    continue;
                }
                countries.push(BookmarkCountry {
                    tag: tag.to_owned(),
                    minor: cb.get_str("minor").is_some_and(|v| v == "yes"),
                    history: cb.get_str("history").unwrap_or("").to_owned(),
                    ideas: names(cb.get_block("ideas")),
                    focuses: names(cb.get_block("focuses")),
                });
            }
            countries.sort_by_key(|c| c.minor);
            out.push(Bookmark {
                name: b.get_str("name").unwrap_or("").to_owned(),
                desc: b.get_str("desc").unwrap_or("").to_owned(),
                date: (date.first().copied().unwrap_or(1936), date.get(1).copied().unwrap_or(1), date.get(2).copied().unwrap_or(1)),
                picture: b.get_str("picture").unwrap_or("GFX_select_date_1936").to_owned(),
                default_country: b
                    .get_str("default_country")
                    .map_or_else(|| countries.first().map(|c| c.tag.clone()).unwrap_or_default(), str::to_owned),
                countries,
            });
        }
    }
    out
}

/// Sub-ideology -> ideology, from `common/ideologies`.
pub fn load_ideologies(game_dir: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(rd) = std::fs::read_dir(game_dir.join("common/ideologies")) else { return out };
    for f in rd.flatten() {
        let Ok(src) = pdx::read_text(&f.path()) else { continue };
        let (root, _) = pdx::parse(&src);
        let Some(list) = root.get_block("ideologies") else { continue };
        for item in &list.items {
            let (Some(party), Some(b)) = (item.key, item.value.as_block()) else { continue };
            for t in b.get_block("types").map(|t| &t.items[..]).unwrap_or(&[]) {
                if let Some(sub) = t.key {
                    out.insert(sub.to_owned(), party.to_owned());
                }
            }
        }
    }
    out
}

/// Characters the country's history file recruits at the start.
fn recruited_characters(game_dir: &Path, tag: &str) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(game_dir.join("history/countries")) else { return Vec::new() };
    for f in rd.flatten() {
        if !f.file_name().to_string_lossy().starts_with(&format!("{tag} ")) {
            continue;
        }
        let Ok(src) = pdx::read_text(&f.path()) else { break };
        let (root, _) = pdx::parse(&src);
        return root
            .items
            .iter()
            .filter(|i| i.key == Some("recruit_character"))
            .filter_map(|i| i.value.as_str())
            .map(str::to_owned)
            .collect();
    }
    Vec::new()
}

/// The country's 1936 leader: the first character in its character file
/// recruited by its history file (`recruit_character`, outside dated
/// blocks) whose country leader role belongs to the ruling party.
pub fn load_country_info(
    game_dir: &Path,
    party: String,
    installed_dlcs: &HashSet<String>,
    ideologies: &HashMap<String, String>,
    tag: &str,
) -> CountryInfo {
    let mut info = CountryInfo { party: party.clone(), ideology: party.clone(), elections: true, leader: None };
    if let Ok(src) = pdx::read_text(&game_dir.join(format!("common/characters/{tag}.txt"))) {
        let (root, _) = pdx::parse(&src);
        let chars = root.get_block("characters").map(|b| &b.items[..]).unwrap_or(&[]);
        // In the history file's order: the first recruited leader of the
        // ruling party is the one in office.
        let recruited = recruited_characters(game_dir, tag);
        let chosen: Vec<_> = if recruited.is_empty() {
            chars.iter().collect()
        } else {
            recruited.iter().filter_map(|r| chars.iter().find(|c| c.key == Some(r.as_str()))).collect()
        };
        for (outer, ch) in chosen.into_iter().filter_map(|c| {
            let outer = c.value.as_block()?;
            let active = aoww_data::characters::select_active_instance(outer, installed_dlcs)?;
            Some((outer, active))
        }) {
            let Some(role) = ch.get_block("country_leader").or_else(|| outer.get_block("country_leader")) else { continue };
            let sub = role.get_str("ideology").unwrap_or("");
            if ideologies.get(sub) != Some(&party) {
                continue;
            }
            let portraits = ch.get_block("portraits").or_else(|| outer.get_block("portraits"));
            let portrait = ["civilian", "army", "navy"]
                .iter()
                .find_map(|k| portraits.and_then(|p| p.get_block(k)).and_then(|p| p.get_str("large")))
                .unwrap_or("GFX_leader_unknown");
            info.leader = Some((ch.get_str("name").or_else(|| outer.get_str("name")).unwrap_or("").to_owned(), portrait.to_owned()));
            info.ideology = sub.to_owned();
            break;
        }
    }
    // `elections_allowed = no` in the history file's politics.
    if let Ok(rd) = std::fs::read_dir(game_dir.join("history/countries")) {
        for f in rd.flatten() {
            if f.file_name().to_string_lossy().starts_with(&format!("{tag} ")) {
                let text = pdx::read_text(&f.path()).unwrap_or_default();
                info.elections =
                    !text.split('\n').any(|l| l.split('#').next().unwrap_or("").replace([' ', '\t'], "") == "elections_allowed=no");
                break;
            }
        }
    }
    info
}

/// Unit anchor per province: the game's standing-unit position from
/// `map/unitstacks.txt` (type 0), else the province centroid. The file's z axis
/// counts up from the bottom of the map.
pub fn unit_positions(game_dir: &Path, map: &aoww_data::map::MapData) -> Vec<[f32; 3]> {
    let mut pos: Vec<[f32; 3]> = map.centroid.iter().map(|&(x, z)| [x, 9.5, z]).collect();
    if let Ok(text) = pdx::read_text(&game_dir.join("map/unitstacks.txt")) {
        for line in text.lines() {
            let f: Vec<&str> = line.split(';').collect();
            let [p_str, type_str, x_str, y_str, z_str, ..] = f.as_slice() else {
                continue;
            };
            if type_str.trim() != "0" {
                continue;
            }
            let (Ok(p), Ok(x), Ok(y), Ok(z)) =
                (p_str.trim().parse::<usize>(), x_str.trim().parse::<f32>(), y_str.trim().parse::<f32>(), z_str.trim().parse::<f32>())
            else {
                continue;
            };
            if let Some(slot) = pos.get_mut(p) {
                *slot = [x, y, map.height as f32 - z];
            }
        }
    }
    pos
}
