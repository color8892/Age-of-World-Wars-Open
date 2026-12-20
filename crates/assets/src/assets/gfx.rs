//! Sprite and font definitions from `interface/*.gfx`.

#[cfg(feature = "gui")]
use crate::pdx;
use crate::pdx::{Block, Value};
#[cfg(feature = "gui")]
use rayon::prelude::*;
use std::collections::HashMap;
#[cfg(feature = "gui")]
use std::path::Path;

#[derive(Clone, Debug)]
pub enum SpriteKind {
    Plain,
    /// Nine-slice sprite stretched to a target size, keeping `border` pixels at the edges.
    /// With `tiled`, the centre repeats instead of stretching (`tilingCenter = yes`).
    Cornered {
        border: (u32, u32),
        tiled: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Sprite {
    pub texture: String,
    pub frames: u32,
    pub kind: SpriteKind,
}

#[derive(Clone, Debug, Default)]
pub struct FontDef {
    pub files: Vec<String>,
    pub color: [u8; 4],
    /// Colour codes usable in text as `§X ... §!`.
    pub text_colors: HashMap<char, [u8; 3]>,
    /// Language key (e.g. `l_simp_chinese`) -> replacement font files.
    pub overrides: HashMap<String, Vec<String>>,
}

impl FontDef {
    pub fn files_for(&self, language: &str) -> &[String] {
        self.overrides.get(language).map(|v| v.as_slice()).unwrap_or(&self.files)
    }
}

#[derive(Default)]
pub struct GfxDb {
    pub sprites: HashMap<String, Sprite>,
    pub fonts: HashMap<String, FontDef>,
}

/// Case-insensitive key lookup; script keys vary in capitalisation.
pub fn get<'b, 'a>(b: &'b Block<'a>, key: &str) -> Option<&'b Value<'a>> {
    b.items.iter().find(|i| i.key.is_some_and(|k| k.eq_ignore_ascii_case(key))).map(|i| &i.value)
}

pub fn get_str<'a>(b: &Block<'a>, key: &str) -> Option<&'a str> {
    get(b, key)?.as_str()
}

#[cfg(feature = "gui")]
pub fn get_xy(b: &Block, key: &str) -> Option<(i64, i64)> {
    let blk = get(b, key)?.as_block()?;
    Some((get(blk, "x")?.as_i64()?, get(blk, "y")?.as_i64()?))
}

#[cfg(feature = "gui")]
fn str_list(v: &Value) -> Vec<String> {
    v.as_block().map(|b| b.values().filter_map(|v| v.as_str()).map(str::to_owned).collect()).unwrap_or_default()
}

#[cfg(feature = "gui")]
fn parse_color_hex(s: &str) -> [u8; 4] {
    let v = u32::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).unwrap_or(0xffffffff);
    // Stored as 0xAABBGGRR in the game files.
    v.to_le_bytes()
}

#[cfg(feature = "gui")]
enum GfxEntry {
    Sprite(String, Sprite),
    Font { name: String, files: Vec<String>, color: [u8; 4], text_colors: HashMap<char, [u8; 3]> },
    FontOverride { name: String, langs: Vec<String>, files: Vec<String> },
}

#[cfg(feature = "gui")]
fn collect_entries(root: &Block, out: &mut Vec<GfxEntry>) {
    for item in &root.items {
        let (Some(key), Some(block)) = (item.key, item.value.as_block()) else { continue };
        match key.to_ascii_lowercase().as_str() {
            "spritetypes" | "bitmapfonts" | "objecttypes" => collect_entries(block, out),
            kind @ ("spritetype" | "frameanimatedspritetype" | "corneredtilespritetype" | "textspritetype") => {
                let (Some(name), Some(tex)) = (get_str(block, "name"), get_str(block, "texturefile")) else { continue };
                let sprite = Sprite {
                    texture: tex.replace("//", "/"),
                    frames: aoww_types::cast::to_u32(get(block, "noOfFrames").and_then(|v| v.as_i64()).unwrap_or(1).max(1)),
                    kind: if kind == "corneredtilespritetype" {
                        let (x, y) = get_xy(block, "borderSize").unwrap_or((0, 0));
                        let tiled = get_str(block, "tilingCenter").is_some_and(|v| v.eq_ignore_ascii_case("yes"));
                        SpriteKind::Cornered { border: (aoww_types::cast::to_u32(x.max(0)), aoww_types::cast::to_u32(y.max(0))), tiled }
                    } else {
                        SpriteKind::Plain
                    },
                };
                out.push(GfxEntry::Sprite(name.to_owned(), sprite));
            }
            // A progress bar: its fill texture, drawn as wide as the progress.
            "progressbartype" => {
                let (Some(name), Some(tex)) = (get_str(block, "name"), get_str(block, "texturefile1")) else { continue };
                let sprite = Sprite { texture: tex.replace('\\', "/").replace("//", "/"), frames: 1, kind: SpriteKind::Plain };
                out.push(GfxEntry::Sprite(name.to_owned(), sprite));
            }
            "bitmapfont" => {
                let Some(name) = get_str(block, "name") else { continue };
                let mut files = get(block, "fontfiles").map(str_list).unwrap_or_default();
                if files.is_empty()
                    && let Some(p) = get_str(block, "path")
                {
                    files.push(p.to_owned());
                }
                let text_colors = get(block, "textcolors")
                    .and_then(|v| v.as_block())
                    .map(|tc| {
                        tc.items
                            .iter()
                            .filter_map(|i| {
                                let c = crate::game_data::parse_color(&i.value)?;
                                Some((i.key?.chars().next()?, c))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                out.push(GfxEntry::Font {
                    name: name.to_owned(),
                    files,
                    color: get_str(block, "color").map(parse_color_hex).unwrap_or([255; 4]),
                    text_colors,
                });
            }
            "bitmapfont_override" => {
                let Some(name) = get_str(block, "name") else { continue };
                let files = get(block, "fontfiles").map(str_list).unwrap_or_default();
                let langs = get(block, "languages").map(str_list).unwrap_or_default();
                out.push(GfxEntry::FontOverride { name: name.to_owned(), langs, files });
            }
            _ => {}
        }
    }
}

/// Every file with the extension (lower case compare) under `dir`, recursing
/// into subdirectories: window sets like `doctrines/` and `factions/` live in
/// interface subfolders.
#[cfg(feature = "gui")]
pub fn collect_files(dir: &Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_files(&p, ext, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            out.push(p);
        }
    }
}

/// Use the selected layout's sprites and fonts. The content pack may fill
/// missing sprite names, but cannot replace a definition from our interface.
#[cfg(feature = "gui")]
pub fn load_for_ui(game_dir: &Path) -> GfxDb {
    let (root, own) = super::ui_source::active_root(game_dir);
    let mut gfx = load(&root);
    if own && root != game_dir {
        #[expect(clippy::iter_over_hash_type, reason = "inserts by name; existing names win whatever the order")]
        for (name, sprite) in load(game_dir).sprites {
            gfx.sprites.entry(name).or_insert(sprite);
        }
    }
    gfx
}

#[cfg(feature = "gui")]
pub fn load(game_dir: &Path) -> GfxDb {
    let mut files = Vec::new();
    collect_files(&game_dir.join("interface"), "gfx", &mut files);
    files.sort();
    let per_file: Vec<Vec<GfxEntry>> = files
        .par_iter()
        .map(|f| {
            let Ok(text) = pdx::read_text(f) else { return Vec::new() };
            let (root, _) = pdx::parse(&text);
            let mut entries = Vec::new();
            collect_entries(&root, &mut entries);
            entries
        })
        .collect();
    let mut db = GfxDb::default();
    // Sequential merge in file order so later definitions override earlier ones deterministically.
    for entries in per_file {
        for entry in entries {
            match entry {
                GfxEntry::Sprite(name, sprite) => {
                    db.sprites.insert(name, sprite);
                }
                GfxEntry::Font { name, files, color, text_colors } => {
                    let font = db.fonts.entry(name).or_default();
                    font.files = files;
                    font.color = color;
                    font.text_colors = text_colors;
                }
                GfxEntry::FontOverride { name, langs, files } => {
                    let font = db.fonts.entry(name).or_default();
                    for l in langs {
                        font.overrides.insert(l, files.clone());
                    }
                }
            }
        }
    }
    db
}
