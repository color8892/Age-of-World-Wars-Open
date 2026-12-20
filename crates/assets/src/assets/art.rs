//! Independent UI art resolver. Original mode is delegated to the existing Ui path.
//! See art/README.md for schema and integration contract.
pub use super::art_mode::ArtMode;
use super::gfx::SpriteKind;
use super::image::{self, Image};
use crate::pdx::{self, Block};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

const DEFAULT_SIZE: u32 = 64;
const MAX_SIDE: u32 = 4096;
const MAX_PIXELS: u64 = 16_777_216;
const MAX_LOGICAL_FRAME: u32 = 8192;
const MAX_RASTER_PIXELS: u32 = 1_048_576;
const CACHE_BUDGET: usize = 64 * 1024 * 1024;

/// Intent of a generated fallback; never changes successfully loaded source art.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlaceholderRole {
    #[default]
    Auto,
    Icon,
    Surface,
}
impl PlaceholderRole {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "icon" => Ok(Self::Icon),
            "surface" => Ok(Self::Surface),
            _ => Err(format!("unknown placeholder role {value}")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Metadata {
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub kind: SpriteKind,
}
impl Metadata {
    /// Integer pixel size for a divisible generated raster; use
    /// logical_frame_size for native metadata, which can be fractional.
    pub fn frame_size(&self) -> (u32, u32) {
        (self.width / self.frames, self.height)
    }
    pub fn logical_frame_size(&self) -> (f32, f32) {
        (self.width as f32 / self.frames as f32, self.height as f32)
    }
    fn valid(&self) -> bool {
        self.frames > 0
            && self.width >= self.frames
            && self.height > 0
            && self.frames <= MAX_SIDE
            && u64::from(self.width) <= u64::from(MAX_LOGICAL_FRAME) * u64::from(self.frames)
            && self.height <= MAX_LOGICAL_FRAME
    }
    /// Invalid border geometry is independent of whether native dimensions are known.
    pub fn border_exceeds(&self) -> bool {
        if self.frames == 0 || self.width == 0 || self.height == 0 {
            return false;
        }
        match self.kind {
            SpriteKind::Plain => false,
            SpriteKind::Cornered { border: (x, y), .. } => {
                u64::from(x) * 2 * u64::from(self.frames) > u64::from(self.width) || u64::from(y) * 2 > u64::from(self.height)
            }
        }
    }
}

/// Reject invalid rows rather than silently changing their dimensions.
pub fn parse_metadata(text: &str) -> Result<HashMap<String, Metadata>, String> {
    let mut lines = text.lines();
    let header = lines.next().unwrap_or("").trim_start_matches('\u{feff}').trim_end_matches('\r');
    if header != "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center" {
        return Err("invalid sprite metadata header".into());
    }
    let mut result = HashMap::new();
    for (n, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<_> = line.trim_end_matches('\r').split('\t').collect();
        let Ok([name, width_text, height_text, frames_text, kind_text, bx_text, by_text, tiled_text]) = <[&str; 8]>::try_from(fields)
        else {
            return Err(format!("metadata line {}: expected eight fields", n + 2));
        };
        if name.is_empty() {
            return Err(format!("metadata line {}: expected eight fields", n + 2));
        }
        let number = |text: &str| text.parse::<u32>().map_err(|_| format!("metadata line {}: invalid number", n + 2));
        let (width, height) = match (width_text.is_empty(), height_text.is_empty()) {
            (true, true) => (0, 0),
            (false, false) => {
                let w = number(width_text)?;
                let h = number(height_text)?;
                if w == 0 || h == 0 {
                    return Err(format!("metadata line {}: zero dimensions", n + 2));
                }
                (w, h)
            }
            _ => return Err(format!("metadata line {}: both dimensions must be present or empty", n + 2)),
        };
        let (frames, bx, by) = (number(frames_text)?, number(bx_text)?, number(by_text)?);
        let tiled = match tiled_text {
            "true" | "yes" | "1" => true,
            "false" | "no" | "0" => false,
            _ => return Err(format!("metadata line {}: invalid tiling", n + 2)),
        };
        let kind = match kind_text {
            "plain" => SpriteKind::Plain,
            "cornered" => SpriteKind::Cornered { border: (bx, by), tiled },
            _ => return Err(format!("metadata line {}: invalid kind", n + 2)),
        };
        let mut meta = Metadata { width, height, frames, kind };
        // Invalid geometry becomes an explicitly unknown row rather than making
        // the entire inventory unusable. It is surfaced by unknown_dimensions.
        if (width == 0 && (frames == 0 || frames > MAX_SIDE)) || (width != 0 && !meta.valid()) {
            meta.width = 0;
            meta.height = 0;
            meta.frames = frames.clamp(1, MAX_SIDE);
            if let SpriteKind::Cornered { border, .. } = &mut meta.kind {
                border.0 = border.0.min(DEFAULT_SIZE / 2);
                border.1 = border.1.min(DEFAULT_SIZE / 2);
            }
        }
        if result.insert(name.to_owned(), meta).is_some() {
            return Err(format!("metadata line {}: duplicate name", n + 2));
        }
    }
    Ok(result)
}

#[derive(Clone, Default)]
struct Icon {
    file: Option<String>,
    layers: Vec<String>,
    tint: [u8; 4],
    frames: u32,
}
#[derive(Clone, Default)]
struct Pack {
    roles: HashMap<String, PlaceholderRole>,
    icons: HashMap<String, Icon>,
    mappings: HashMap<String, (String, Option<String>)>,
    aliases: HashMap<String, String>,
    prefixes: Vec<(String, String)>,
    categories: Vec<(String, String)>,
    defaults: HashMap<String, String>,
    global: Option<String>,
}
fn required<'a>(b: &Block<'a>, key: &str) -> Result<&'a str, String> {
    b.get_str(key).ok_or_else(|| format!("missing {key}"))
}
fn tint(b: &Block<'_>) -> Result<[u8; 4], String> {
    let Some(v) = b.get("tint") else {
        return Ok([255; 4]);
    };
    let values: Vec<_> =
        v.as_block().ok_or("tint must be a block")?.values().map(|v| v.as_i64().and_then(|x| u8::try_from(x).ok())).collect();
    let &[Some(r), Some(g), Some(b), Some(a)] = values.as_slice() else {
        return Err("tint requires four bytes".into());
    };
    Ok([r, g, b, a])
}
impl Pack {
    fn parse(text: &str) -> Result<Self, String> {
        let (root, warnings) = pdx::parse(text);
        if !warnings.is_empty() {
            return Err(format!("pack syntax: {:?}", warnings));
        }
        let mut p = Self::default();
        for item in &root.items {
            let key = item.key.ok_or("pack entry requires a key")?;
            if key == "global" {
                if p.global.replace(item.value.as_str().ok_or("global requires ID")?.to_owned()).is_some() {
                    return Err("duplicate global".into());
                }
                continue;
            }
            let b = item.value.as_block().ok_or("pack entry requires block")?;
            match key {
                "icon" => {
                    let id = required(b, "id")?.to_owned();
                    let layers = match b.get("layers") {
                        Some(v) => v
                            .as_block()
                            .ok_or("layers must be a block")?
                            .values()
                            .map(|x| x.as_str().map(str::to_owned).ok_or("invalid layer"))
                            .collect::<Result<Vec<_>, _>>()?,
                        None => Vec::new(),
                    };
                    let frames = match b.get_i64("frames") {
                        Some(v) => u32::try_from(v).ok().filter(|x| *x > 0 && *x <= MAX_SIDE).ok_or("invalid icon frames")?,
                        None => 1,
                    };
                    let icon = Icon { file: b.get_str("file").map(str::to_owned), layers, tint: tint(b)?, frames };
                    if icon.file.is_none() && icon.layers.is_empty() {
                        return Err(format!("icon {id} has no source"));
                    }
                    if p.icons.insert(id.clone(), icon).is_some() {
                        return Err(format!("duplicate icon {id}"));
                    }
                }
                "placeholder_role" => {
                    let name = required(b, "name")?.to_owned();
                    let role = PlaceholderRole::parse(required(b, "role")?)?;
                    if p.roles.insert(name.clone(), role).is_some() {
                        return Err(format!("duplicate placeholder role {name}"));
                    }
                }
                "mapping" => {
                    let name = required(b, "name")?.to_owned();
                    let category = required(b, "category")?.to_owned();
                    if category.is_empty() {
                        return Err(format!("empty mapping category for {name}"));
                    }
                    let target = b.get_str("shared_target").map(str::to_owned);
                    if p.mappings.insert(name.clone(), (category, target)).is_some() {
                        return Err(format!("duplicate mapping {name}"));
                    }
                }
                "alias" => {
                    let from = required(b, "name")?.to_owned();
                    if p.aliases.insert(from.clone(), required(b, "icon")?.to_owned()).is_some() {
                        return Err(format!("duplicate alias {from}"));
                    }
                }
                "prefix" | "category" => {
                    let from = required(b, "prefix")?.to_owned();
                    if from.is_empty() {
                        return Err("empty prefix".into());
                    }
                    let to = required(b, if key == "prefix" { "icon" } else { "name" })?.to_owned();
                    let list = if key == "prefix" { &mut p.prefixes } else { &mut p.categories };
                    if list.iter().any(|(old, _)| old == &from) {
                        return Err(format!("duplicate {key} {from}"));
                    }
                    list.push((from, to));
                }
                "default" => {
                    let name = required(b, "category")?.to_owned();
                    if p.defaults.insert(name.clone(), required(b, "icon")?.to_owned()).is_some() {
                        return Err(format!("duplicate default {name}"));
                    }
                }
                _ => return Err(format!("unknown pack entry {key}")),
            }
        }
        p.prefixes.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        p.categories.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
        Ok(p)
    }
}

#[derive(Default, Debug)]
pub struct ArtStats {
    pub requests: u64,
    pub cache_hits: u64,
    pub invalid_borders: HashSet<String>,
    pub unknown_dimensions: HashSet<String>,
    pub placeholders: HashSet<String>,
    pub failed_sources: HashSet<String>,
}
#[derive(Clone)]
pub struct ResolvedSprite {
    pub image: Rc<Image>,
    pub metadata: Metadata,
    pub unknown_dimensions: bool,
    pub generated: bool,
}
#[derive(Hash, PartialEq, Eq)]
enum RasterKey {
    Source(String, u32, u32, u32),
    Placeholder(String, String, PlaceholderRole, u32, u32, u32, u32),
}
type FlagKey = (String, Vec<String>, [u8; 3], u32, u32);

/// Resolver is immutable in configuration: construct a new instance for mode/pack changes.
pub struct ArtResolver {
    mode: ArtMode,
    root: PathBuf,
    pack: Pack,
    metadata: HashMap<String, Metadata>,
    cache: HashMap<(String, String, PlaceholderRole, u32), ResolvedSprite>,
    sources: HashMap<String, Result<(Rc<Image>, u32), String>>,
    rasters: HashMap<RasterKey, Rc<Image>>,
    flags: HashMap<FlagKey, Rc<Image>>,
    pub stats: ArtStats,
}
impl ArtResolver {
    pub fn new(mode: ArtMode, root: &Path, pack_text: &str, metadata_text: &str) -> Result<Self, String> {
        Ok(Self {
            mode,
            root: root.to_owned(),
            pack: Pack::parse(pack_text)?,
            metadata: parse_metadata(metadata_text)?,
            cache: HashMap::new(),
            sources: HashMap::new(),
            rasters: HashMap::new(),
            flags: HashMap::new(),
            stats: ArtStats::default(),
        })
    }
    #[cfg(feature = "gui")]
    pub fn mode(&self) -> ArtMode {
        self.mode
    }
    /// None means the caller must use the unchanged original sprite path.
    /// Explicit category overrides prefix classification; use an empty string for automatic.
    pub fn resolve(&mut self, name: &str, category: &str) -> Option<ResolvedSprite> {
        self.resolve_with_role(name, category, PlaceholderRole::Auto)
    }
    /// Caller intent overrides owned mapping; nine-slice is always a surface.
    /// Both result and raster caches separate resolved roles, even for one name.
    pub fn resolve_with_role(&mut self, name: &str, category: &str, requested: PlaceholderRole) -> Option<ResolvedSprite> {
        self.resolve_for_height(name, category, requested, None)
    }
    /// Destination height is in logical UI coordinates, before Viewport scaling.
    /// None means natural metadata size. Only generated fallbacks use this budget.
    pub fn resolve_for_height(
        &mut self,
        name: &str,
        category: &str,
        requested: PlaceholderRole,
        logical_height: Option<f32>,
    ) -> Option<ResolvedSprite> {
        if self.mode == ArtMode::Original {
            return None;
        }
        self.stats.requests += 1;
        let role = if self.metadata.get(name).is_some_and(|m| matches!(m.kind, SpriteKind::Cornered { .. })) {
            PlaceholderRole::Surface
        } else if requested != PlaceholderRole::Auto {
            requested
        } else {
            self.pack.roles.get(name).copied().unwrap_or(PlaceholderRole::Icon)
        };
        let (metadata, unknown) = match self.metadata.get(name) {
            Some(m) if m.width != 0 => (m.clone(), false),
            Some(m) => {
                self.stats.unknown_dimensions.insert(name.to_owned());
                (Metadata { width: DEFAULT_SIZE * m.frames, height: DEFAULT_SIZE, frames: m.frames, kind: m.kind.clone() }, true)
            }
            None => {
                self.stats.unknown_dimensions.insert(name.to_owned());
                (Metadata { width: DEFAULT_SIZE, height: DEFAULT_SIZE, frames: 1, kind: SpriteKind::Plain }, true)
            }
        };
        let raster = raster_metadata(&metadata);
        let height = logical_height.unwrap_or(metadata.height as f32);
        // ceil(5*scale*destination/raster) <= 15: leave at most 15 logical
        // rows after nearest-sampled UI blit. If no full glyph pixel fits,
        // omit the mnemonic. Scale is also bounded by the frame fit below.
        let label_scale = if role == PlaceholderRole::Surface || !height.is_finite() || height <= 0.0 {
            0
        } else {
            aoww_types::cast::f64_to_u32((3.0 * raster.height as f64 / height as f64).floor().clamp(0.0, raster.height as f64))
        };
        let key = (name.to_owned(), category.to_owned(), role, label_scale);
        if let Some(v) = self.cache.get(&key) {
            self.stats.cache_hits += 1;
            return Some(v.clone());
        }
        if !unknown && metadata.border_exceeds() {
            self.stats.invalid_borders.insert(name.to_owned());
        }
        let inferred = self
            .pack
            .mappings
            .get(name)
            .map(|(category, _)| category.as_str())
            .or_else(|| self.pack.categories.iter().find(|(prefix, _)| name.starts_with(prefix)).map(|(_, c)| c.as_str()))
            .unwrap_or("global");
        // Own this value because rendering mutably accesses the resolver.
        let cat = if category.is_empty() { inferred } else { category }.to_owned();
        let mut candidates = Vec::new();
        if self.mode == ArtMode::Pack {
            if self.pack.icons.contains_key(name) {
                candidates.push(name.to_owned());
            }
            if let Some(id) = self.pack.aliases.get(name) {
                candidates.push(id.clone());
            }
            if let Some((_, Some(id))) = self.pack.mappings.get(name)
                && self.pack.icons.contains_key(id)
            {
                candidates.push(id.clone());
            }
            if let Some((_, id)) = self.pack.prefixes.iter().find(|(prefix, _)| name.starts_with(prefix)) {
                candidates.push(id.clone());
            }
            if let Some(id) = self.pack.defaults.get(&cat) {
                candidates.push(id.clone());
            }
            if let Some(id) = &self.pack.global {
                candidates.push(id.clone());
            }
        }
        let mut output = None;
        for id in candidates {
            match self.adapted_source(&id, &raster) {
                Ok(img) => {
                    output = Some(img);
                    break;
                }
                Err(e) => {
                    self.stats.failed_sources.insert(format!("{id}: {e}"));
                }
            }
        }
        let generated = output.is_none();
        let image = match output {
            Some(image) => image,
            None => {
                self.stats.placeholders.insert(name.to_owned());
                let is_frame = role == PlaceholderRole::Surface;
                let label: String = if is_frame { String::new() } else { placeholder_label(name).into_iter().collect() };
                let key = RasterKey::Placeholder(cat.clone(), label, role, raster.width, raster.height, raster.frames, label_scale);
                if let Some(img) = self.rasters.get(&key) {
                    self.stats.cache_hits += 1;
                    img.clone()
                } else {
                    let img = Rc::new(placeholder_with_scale(name, &cat, &raster, is_frame, label_scale));
                    self.enforce_cache_budget(img.rgba.len());
                    self.rasters.insert(key, img.clone());
                    img
                }
            }
        };
        let resolved = ResolvedSprite { image, metadata, unknown_dimensions: unknown, generated };
        self.cache.insert(key, resolved.clone());
        Some(resolved)
    }
    fn adapted_source(&mut self, id: &str, raster: &Metadata) -> Result<Rc<Image>, String> {
        let key = RasterKey::Source(id.to_owned(), raster.width, raster.height, raster.frames);
        if let Some(img) = self.rasters.get(&key) {
            self.stats.cache_hits += 1;
            return Ok(img.clone());
        }
        let (source, frames) = self.cached_source(id)?;
        let img = Rc::new(adapt_strip(&source, frames, raster));
        self.enforce_cache_budget(img.rgba.len());
        self.rasters.insert(key, img.clone());
        Ok(img)
    }
    fn cached_source(&mut self, id: &str) -> Result<(Rc<Image>, u32), String> {
        if let Some(cached) = self.sources.get(id) {
            self.stats.cache_hits += 1;
            return cached.clone();
        }
        let source = self.render_icon(id, &mut HashSet::new()).map(|(img, frames)| (Rc::new(img), frames));
        self.enforce_cache_budget(source.as_ref().map_or(0, |(image, _)| image.rgba.len()));
        self.sources.insert(id.to_owned(), source.clone());
        source
    }
    /// Drop pixels only; configuration, dimensions, and accumulated stats remain.
    pub fn clear_pixel_cache(&mut self) {
        self.cache.clear();
        self.sources.clear();
        self.rasters.clear();
        self.flags.clear();
    }
    fn enforce_cache_budget(&mut self, incoming: usize) {
        // The same Rc can be referenced by many names; count its pixels once.
        let mut seen = HashSet::new();
        let mut used = 0usize;
        let mut account = |image: &Rc<Image>| {
            if seen.insert(Rc::as_ptr(image)) {
                used = used.saturating_add(image.rgba.len());
            }
        };
        #[expect(clippy::iter_over_hash_type, reason = "sums distinct image sizes; order does not change the total")]
        for value in self.cache.values() {
            account(&value.image);
        }
        for (image, _) in self.sources.values().filter_map(|value| value.as_ref().ok()) {
            account(image);
        }
        #[expect(clippy::iter_over_hash_type, reason = "sums distinct image sizes; order does not change the total")]
        for image in self.rasters.values() {
            account(image);
        }
        #[expect(clippy::iter_over_hash_type, reason = "sums distinct image sizes; order does not change the total")]
        for image in self.flags.values() {
            account(image);
        }
        if used.saturating_add(incoming) > CACHE_BUDGET {
            self.clear_pixel_cache();
        }
    }
    fn render_icon(&self, id: &str, stack: &mut HashSet<String>) -> Result<(Image, u32), String> {
        if !stack.insert(id.to_owned()) {
            return Err(format!("cyclic layer {id}"));
        }
        let result = (|| {
            let def = self.pack.icons.get(id).ok_or_else(|| format!("unknown icon {id}"))?;
            let mut base = if let Some(file) = &def.file { Some(self.load_file(file)?) } else { None };
            for layer in &def.layers {
                let (img, frames) = self.render_icon(layer, stack)?;
                let Some(dst) = base.as_mut() else {
                    let width = (img.width / frames).checked_mul(def.frames).ok_or("layer size overflow")?;
                    let meta = Metadata { width, height: img.height, frames: def.frames, kind: SpriteKind::Plain };
                    if !meta.valid() {
                        return Err("invalid layer dimensions".into());
                    }
                    base = Some(adapt_strip(&img, frames, &meta));
                    continue;
                };
                if dst.width % def.frames != 0 || img.width % frames != 0 {
                    return Err("invalid layer strip".into());
                }
                for f in 0..def.frames {
                    let s = map_frame(f, def.frames, frames);
                    composite_frame(dst, f, def.frames, &img, s, frames);
                }
            }
            let mut image = base.ok_or("empty icon")?;
            if image.width % def.frames != 0
                || image.width == 0
                || image.height == 0
                || image.width > MAX_SIDE
                || image.height > MAX_SIDE
                || u64::from(image.width) * u64::from(image.height) > MAX_PIXELS
            {
                return Err("invalid source size or frames".into());
            }
            for p in image.rgba.as_chunks_mut::<4>().0 {
                for (value, &tint) in p.iter_mut().zip(&def.tint) {
                    *value = aoww_types::cast::to_u8(u16::from(*value) * u16::from(tint) / 255);
                }
            }
            Ok((image, def.frames))
        })();
        stack.remove(id);
        result
    }
    fn load_file(&self, file: &str) -> Result<Image, String> {
        let path = Path::new(file);
        if path.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err("unsafe path".into());
        }
        let root = self.root.canonicalize().map_err(|e| e.to_string())?;
        let full = root.join(path).canonicalize().map_err(|e| e.to_string())?;
        if !full.starts_with(&root) {
            return Err("path escapes art root".into());
        }
        let bytes = std::fs::read(&full).map_err(|e| e.to_string())?;
        match full.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
            "dds" => image::decode_dds(&bytes),
            "tga" => image::decode_tga(&bytes),
            "png" => image::decode_png(&bytes),
            _ => Err("pack images must be DDS, TGA or PNG".into()),
        }
    }
    /// Resolve a flag through exact identity and ordered appearance paths, with
    /// a generated band-and-emblem fallback independent of the general global icon.
    pub fn flag(&mut self, identity: &str, paths: &[String], colour: [u8; 3], width: u32, height: u32) -> Option<Rc<Image>> {
        if self.mode == ArtMode::Original {
            return None;
        }
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS {
            return None;
        }
        let paths: Vec<String> = paths.iter().map(|path| path.replace('\\', "/")).collect();
        let key = (identity.to_owned(), paths.clone(), colour, width, height);
        if let Some(img) = self.flags.get(&key) {
            self.stats.cache_hits += 1;
            return Some(img.clone());
        }
        self.stats.requests += 1;
        if self.mode == ArtMode::Pack {
            let mut names = vec![format!("flag:{identity}")];
            names.extend(paths.iter().map(|path| format!("image:{path}")));
            let mut ids = Vec::new();
            for name in names {
                if self.pack.icons.contains_key(&name) {
                    ids.push(name.clone());
                }
                if let Some(id) = self.pack.aliases.get(&name) {
                    ids.push(id.clone());
                }
                if let Some((_, Some(id))) = self.pack.mappings.get(&name)
                    && self.pack.icons.contains_key(id)
                {
                    ids.push(id.clone());
                }
                if let Some((_, id)) = self.pack.prefixes.iter().find(|(prefix, _)| name.starts_with(prefix)) {
                    ids.push(id.clone());
                }
            }
            if let Some(id) = self.pack.defaults.get("flag") {
                ids.push(id.clone());
            }
            let meta = Metadata { width, height, frames: 1, kind: SpriteKind::Plain };
            for id in ids {
                match self.adapted_source(&id, &meta) {
                    Ok(img) => {
                        self.flags.insert(key, img.clone());
                        return Some(img);
                    }
                    Err(e) => {
                        self.stats.failed_sources.insert(format!("{id}: {e}"));
                    }
                }
            }
        }
        self.stats.placeholders.insert(format!("flag:{identity}"));
        let img = Rc::new(generated_flag(identity, colour, width, height));
        self.enforce_cache_budget(img.rgba.len());
        self.flags.insert(key, img.clone());
        Some(img)
    }
}

/// Keep layout metadata separate from bounded raster storage. A narrow but
/// very long strip is legal; each frame keeps at least one raster pixel.
fn raster_metadata(meta: &Metadata) -> Metadata {
    let logical_width = f64::from(meta.width) / f64::from(meta.frames);
    let logical_height = f64::from(meta.height);
    let scale = (512.0 / logical_width)
        .min(512.0 / logical_height)
        .min(MAX_SIDE as f64 / meta.width as f64)
        .min((MAX_RASTER_PIXELS as f64 / (meta.width as f64 * logical_height)).sqrt())
        .min(1.0);
    let fw = aoww_types::cast::f64_to_u32((logical_width * scale).floor()).max(1).min(MAX_SIDE / meta.frames);
    let width = fw * meta.frames;
    let height = aoww_types::cast::f64_to_u32((logical_height * scale).floor()).max(1).min(MAX_RASTER_PIXELS / width);
    Metadata { width, height, frames: meta.frames, kind: SpriteKind::Plain }
}

fn composite_frame(dst: &mut Image, df: u32, dn: u32, src: &Image, sf: u32, sn: u32) {
    let (dw, sw) = (dst.width / dn, src.width / sn);
    for y in 0..dst.height {
        for x in 0..dw {
            let p = src.pixel(sf * sw + x * sw / dw, y * src.height / dst.height);
            let i = ((y * dst.width + df * dw + x) * 4) as usize;
            let below = dst.at(i);
            let sa = u32::from(p[3]);
            let da = u32::from(below[3]);
            let oa = sa * 255 + da * (255 - sa);
            let mut out = below;
            for ((value, &over), &under) in out.iter_mut().zip(&p).zip(&below).take(3) {
                let numerator = u32::from(over) * sa * 255 + u32::from(under) * da * (255 - sa);
                if let Some(blended) = numerator.checked_div(oa) {
                    *value = aoww_types::cast::to_u8(blended);
                }
            }
            out[3] = aoww_types::cast::to_u8(oa / 255);
            dst.set_at(i, out);
        }
    }
}
fn map_frame(frame: u32, _target_frames: u32, source_frames: u32) -> u32 {
    // Frame positions are semantic IDs (hover, disabled, map mode, etc.).
    // Preserve the index and repeat the last available source frame on overflow.
    frame.min(source_frames.saturating_sub(1))
}
fn adapt_strip(src: &Image, frames: u32, meta: &Metadata) -> Image {
    let mut dst = Image::new(meta.width, meta.height);
    for f in 0..meta.frames {
        composite_frame(&mut dst, f, meta.frames, src, map_frame(f, meta.frames, frames), frames);
    }
    if frames == 1 {
        shade_control_frames(&mut dst, meta);
    }
    dst
}
/// One drawn control serves every state: strips of up to four frames are
/// normal, hover, pressed and disabled. Longer strips are not control states.
fn shade_control_frames(img: &mut Image, meta: &Metadata) {
    if !(2..=4).contains(&meta.frames) {
        return;
    }
    let (fw, h) = meta.frame_size();
    for f in 1..meta.frames {
        for y in 0..h {
            for x in 0..fw {
                let i = ((y * meta.width + f * fw + x) * 4) as usize;
                let pixel = img.at(i);
                let [r, g, b] = [pixel[0], pixel[1], pixel[2]].map(u16::from);
                let grey = (r + g + b) / 3;
                let mut out = pixel;
                for (slot, value) in out.iter_mut().zip([r, g, b]) {
                    *slot = match f {
                        1 => aoww_types::cast::to_u8(value + (255 - value) / 4),
                        2 => aoww_types::cast::to_u8(value * 3 / 4),
                        _ => aoww_types::cast::to_u8((value + grey * 3) / 8),
                    };
                }
                img.set_at(i, out);
            }
        }
    }
}
/// A stable national-flag stand-in: the country colour drives the palette and
/// the identity picks one of a few plain layouts and emblems.
fn generated_flag(identity: &str, colour: [u8; 3], width: u32, height: u32) -> Image {
    let hash = identity.bytes().fold(2166136261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16777619));
    let light = colour.map(|c| aoww_types::cast::to_u8((u16::from(c) + 255) / 2));
    let dark = colour.map(|c| c / 2);
    let palette = [colour, light, dark];
    let emblem = if hash & 1 == 0 { light } else { [245, 240, 225] };
    let mut img = Image::new(width, height);
    let (cx, cy, radius) = (i64::from(width) / 2, i64::from(height) / 2, i64::from(height) / 4);
    for y in 0..height {
        for x in 0..width {
            let band = match (hash >> 1) % 5 {
                0 => y * 3 / height,
                1 => x * 3 / width,
                2 => u32::from(y * 2 >= height) * 2,
                3 => u32::from(x * 3 >= width) * 2,
                _ => u32::from(u64::from(x) * u64::from(height) >= u64::from(y) * u64::from(width)) * 2,
            };
            let (dx, dy) = ((i64::from(x) - cx).abs(), (i64::from(y) - cy).abs());
            let inside = match (hash >> 8) % 4 {
                0 => dx * dx + dy * dy <= radius * radius,
                1 => dx + dy <= radius,
                2 => dx <= radius && dy <= radius,
                _ => false,
            };
            let [r, g, b] = if inside { emblem } else { palette.get(band as usize).copied().unwrap_or(colour) };
            let i = ((y * width + x) * 4) as usize;
            img.set_at(i, [r, g, b, 255]);
        }
    }
    img
}
fn placeholder_label(name: &str) -> Vec<char> {
    name.trim_start_matches("GFX_").chars().filter(|c| c.is_ascii_alphanumeric()).take(3).map(|c| c.to_ascii_uppercase()).collect()
}
#[cfg(test)]
fn placeholder(name: &str, category: &str, meta: &Metadata, is_frame: bool) -> Image {
    placeholder_with_scale(name, category, meta, is_frame, 3)
}
fn placeholder_with_scale(name: &str, category: &str, meta: &Metadata, is_frame: bool, max_scale: u32) -> Image {
    let mut img = Image::new(meta.width, meta.height);
    let hash = category.bytes().fold(2166136261u32, |h, b| (h ^ u32::from(b)).wrapping_mul(16777619));
    let colour = [70 + (hash & 63) as u8, 70 + ((hash >> 6) & 63) as u8, 70 + ((hash >> 12) & 63) as u8];
    let (fw, h) = meta.frame_size();
    // Keep genuine icon mnemonics small. Tiny rasters omit an unreadable label;
    // surfaces preserve the identical fill/border/alpha shape without glyphs.
    let label = if is_frame || max_scale == 0 || fw < 13 || h < 7 { Vec::new() } else { placeholder_label(name) };
    for f in 0..meta.frames {
        for y in 0..h {
            for x in 0..fw {
                let edge = x == 0 || y == 0 || x + 1 == fw || y + 1 == h;
                let rounded = fw > 5 && h > 5 && ((x == 0 || x + 1 == fw) && (y == 0 || y + 1 == h));
                let i = ((y * meta.width + f * fw + x) * 4) as usize;
                let pixel = if rounded {
                    [0, 0, 0, 0]
                } else if edge {
                    [220, 220, 220, 255]
                } else {
                    [colour[0], colour[1], colour[2], 255]
                };
                img.set_at(i, pixel);
            }
        }
        let scale = (fw / (aoww_types::cast::to_u32(label.len()) * 4 + 1).max(1)).min(h / 7).min(max_scale).max(1);
        let ox = fw.saturating_sub(aoww_types::cast::to_u32(label.len()) * 4 * scale) / 2;
        let oy = h.saturating_sub(5 * scale) / 2;
        for (j, ch) in label.iter().enumerate() {
            let bits = glyph(*ch);
            for (row, &row_bits) in bits.iter().enumerate() {
                for col in 0..3 {
                    if row_bits & (1 << (2 - col)) == 0 {
                        continue;
                    }
                    for yy in 0..scale {
                        for xx in 0..scale {
                            let x = ox + (aoww_types::cast::to_u32(j) * 4 + aoww_types::cast::to_u32(col)) * scale + xx;
                            let y = oy + aoww_types::cast::to_u32(row) * scale + yy;
                            if x < fw && y < h {
                                let i = ((y * meta.width + f * fw + x) * 4) as usize;
                                img.set_at(i, [255, 255, 255, 255]);
                            }
                        }
                    }
                }
            }
        }
    }
    shade_control_frames(&mut img, meta);
    img
}
/// Shared original bitmap glyphs for generated art and the asset-free loader.
pub fn glyph(c: char) -> [u8; 5] {
    match c {
        ' ' => [0, 0, 0, 0, 0],
        ':' => [0, 2, 0, 2, 0],
        '.' => [0, 0, 0, 0, 2],
        ',' => [0, 0, 0, 2, 4],
        '-' => [0, 0, 7, 0, 0],
        '_' => [0, 0, 0, 0, 7],
        '/' => [1, 1, 2, 4, 4],
        '\\' => [4, 4, 2, 1, 1],
        '(' => [1, 2, 2, 2, 1],
        ')' => [4, 2, 2, 2, 4],
        '%' => [5, 1, 2, 4, 5],
        '=' => [0, 7, 0, 7, 0],
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [3, 4, 4, 4, 3],
        'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [3, 4, 5, 5, 3],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'J' => [1, 1, 1, 5, 2],
        'K' => [5, 5, 6, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [5, 7, 7, 7, 5],
        'O' => [2, 5, 5, 5, 2],
        'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 3, 1],
        'R' => [6, 5, 6, 5, 5],
        'S' => [3, 4, 2, 1, 6],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'V' => [5, 5, 5, 5, 2],
        'W' => [5, 5, 7, 7, 5],
        'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2],
        'Z' => [7, 1, 2, 4, 7],
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [6, 1, 2, 4, 7],
        '3' => [6, 1, 2, 1, 6],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 6, 1, 6],
        '6' => [3, 4, 6, 5, 2],
        '7' => [7, 1, 2, 2, 2],
        '8' => [2, 5, 2, 5, 2],
        '9' => [2, 5, 3, 1, 6],
        _ => [7, 1, 2, 0, 2],
    }
}

#[cfg(test)]
#[path = "art_unit_tests.rs"]
mod tests;
