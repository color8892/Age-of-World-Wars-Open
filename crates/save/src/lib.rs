//! Compact binary save codec. One `Bin` walks a value's fields in both
//! directions — writing them, or reading them back — so every field list is
//! written once and can never drift apart between saving and loading.
//!
//! This crate owns the byte format (header, numbers, strings, lists, serde
//! sections); `aoww-core` and the domain crates describe which fields a save holds.

mod serde_sections;

pub use aoww_types::cast;

/// File magic and payload version; loading rejects anything else.
pub const MAGIC: &[u8; 5] = b"AOWWS";
/// The one supported save format. Readers reject every other version; field
/// lists describe only this layout. Historical schema notes live in
/// docs/save-compatibility.md and do not imply migration support.
// v221 encodes plain field-list records through their serde derive.
// v222 adds each state's monthly population growth.
// v223 adds the start-level bonuses of generated army leaders.
// v224 adds the influence scripts gave to countries inside their factions.
// v225 adds the medals given to divisions.
// v226 adds the weekly bombing and convoy losses behind the war support modifiers.
// v227 adds the preferred tactic of each country.
// v228 adds railway guns: a seventeenth land equipment slot (stockpiles, kits) and the railway gun division kind.
// v230 gives targeted decision instances the daily lifecycle: three states (available, active,
// cooldown) and timers that count whole days.
// v231 persists ordered global script arrays.
// v232 puts a marker before each section of the file.
// v234 scales the aircraft attack, ground attack, bombing and naval strike stats (docs/air.md#air-attack-factor),
// so the stats frozen in saved aircraft designs differ from those of v233 saves.
pub const VERSION: u32 = 234;

/// Dimensions of the `Static` the save was built on. `Static` itself is
/// rebuilt from the game files, so loading verifies these match.
#[derive(Debug, Default, Clone, Copy)]
pub struct Header {
    pub provinces: u32,
    pub states: u32,
    pub countries: u32,
    pub techs: u32,
    pub events: u32,
}

/// Why a read or write of the binary save format failed. `Display` is the player-facing text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BinError {
    /// Shorter than the fixed header.
    TooSmall,
    /// The magic bytes are missing.
    NotASave,
    /// Written by another engine version; development builds never migrate old saves.
    VersionMismatch { found: u32, expected: u32 },
    /// The bytes end before a value does.
    Truncated,
    /// Bytes remain after the last section.
    TrailingBytes(usize),
    /// A string field is not UTF-8.
    InvalidUtf8,
    /// The bytes where the named section should start hold something else.
    SectionMismatch(&'static str),
    /// A list length differs from the one the current game data requires.
    CountMismatch,
    /// The header's map, country, tech or event counts differ from the installed game data.
    GameDataMismatch,
    /// Any other validation failure, described by its message.
    Invalid(String),
}

impl std::fmt::Display for BinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooSmall => f.write_str("存档太小，不是 aoww 存档"),
            Self::NotASave => f.write_str("不是 aoww 存档"),
            Self::VersionMismatch { found, expected } => {
                write!(f, "存檔版本 v{found} 與當前引擎 v{expected} 不同，開發期不讀取舊版存檔")
            }
            Self::Truncated => f.write_str("存档提前结束"),
            Self::TrailingBytes(n) => write!(f, "存檔結尾多出 {n} 位元組"),
            Self::InvalidUtf8 => f.write_str("存档字符串不是有效的 UTF-8"),
            Self::SectionMismatch(name) => write!(f, "存檔在段落 {name} 的開頭與目前格式不符"),
            Self::CountMismatch => f.write_str("存档的列表长度与当前游戏数据不符"),
            Self::GameDataMismatch => f.write_str("存档来自不同的游戏数据（地图、国家、科技或事件数量不同）"),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for BinError {}

impl From<BinError> for String {
    fn from(error: BinError) -> Self {
        error.to_string()
    }
}

pub struct Bin {
    buf: Vec<u8>,
    pos: usize,
    write: bool,
    /// First failure, if any; further operations become no-ops until the
    /// caller reads it back with `written` / `done`.
    err: Option<BinError>,
    /// Fingerprint writer: validation failures are ignored so every field is still written.
    lenient: bool,
    /// Exact inserted byte ranges for named-section layout proofs; absent in production.
    #[cfg(feature = "layout-proofs")]
    schema_extensions: Vec<(usize, usize, &'static str)>,
}

impl Bin {
    /// A writer that accumulates the file's bytes.
    pub fn writer() -> Bin {
        Bin {
            buf: Vec::with_capacity(1 << 22),
            pos: 0,
            write: true,
            err: None,
            lenient: false,
            #[cfg(feature = "layout-proofs")]
            schema_extensions: Vec::new(),
        }
    }

    /// A small current-format writer for checksum folds, never a save writer.
    pub fn checksum_writer() -> Bin {
        Bin {
            buf: Vec::new(),
            pos: 0,
            write: true,
            err: None,
            lenient: false,
            #[cfg(feature = "layout-proofs")]
            schema_extensions: Vec::new(),
        }
    }

    /// A writer for state fingerprints: it writes every field even when the world
    /// would fail save validation, and so never fails.
    pub fn digest_writer() -> Bin {
        Bin { lenient: true, ..Bin::writer() }
    }

    /// A reader over the file's bytes.
    pub fn reader(buf: Vec<u8>) -> Bin {
        Bin {
            buf,
            pos: 0,
            write: false,
            err: None,
            lenient: false,
            #[cfg(feature = "layout-proofs")]
            schema_extensions: Vec::new(),
        }
    }

    #[cfg(feature = "layout-proofs")]
    pub fn schema_position(&self) -> usize {
        self.buf.len()
    }

    #[cfg(feature = "layout-proofs")]
    pub fn record_schema_extension(&mut self, start: usize, name: &'static str) {
        if self.write && !self.is_err() && start < self.buf.len() {
            self.schema_extensions.push((start, self.buf.len(), name));
        }
    }

    /// Whether this bin writes (else it reads).
    pub fn writing(&self) -> bool {
        self.write
    }

    pub fn is_err(&self) -> bool {
        self.err.is_some()
    }

    /// Records the first failure; later ones are dropped.
    pub fn fail(&mut self, msg: &str) {
        self.fail_with(BinError::Invalid(msg.to_owned()));
    }

    /// Records the first failure with its category; later ones are dropped.
    pub fn fail_with(&mut self, error: BinError) {
        if self.err.is_none() && !self.lenient {
            self.err = Some(error);
        }
    }

    /// The writer's bytes, or the first failure.
    pub fn written(self) -> Result<Vec<u8>, BinError> {
        match self.err {
            Some(e) => Err(e),
            None => Ok(self.buf),
        }
    }

    /// Whether the whole file was consumed without error.
    pub fn done(self) -> Result<(), BinError> {
        match self.err {
            Some(e) => Err(e),
            None if self.pos == self.buf.len() => Ok(()),
            None => Err(BinError::TrailingBytes(self.buf.len() - self.pos)),
        }
    }

    /// The file header: magic, version, and the `Static` dimensions.
    pub fn header(&mut self, h: &mut Header) {
        if self.write {
            self.buf.extend_from_slice(MAGIC);
            self.buf.extend_from_slice(&VERSION.to_le_bytes());
            self.buf.extend_from_slice(&h.provinces.to_le_bytes());
            self.buf.extend_from_slice(&h.states.to_le_bytes());
            self.buf.extend_from_slice(&h.countries.to_le_bytes());
            self.buf.extend_from_slice(&h.techs.to_le_bytes());
            self.buf.extend_from_slice(&h.events.to_le_bytes());
            return;
        }
        let Some(head) = self.buf.get(..5 + 6 * 4) else {
            self.fail_with(BinError::TooSmall);
            return;
        };
        if head.get(..5) != Some(MAGIC) {
            self.fail_with(BinError::NotASave);
            return;
        }
        let num =
            |range: std::ops::Range<usize>| head.get(range).and_then(|src| <[u8; 4]>::try_from(src).ok()).map_or(0, u32::from_le_bytes);
        let version = num(5..9);
        // Development policy: only the current format is read. Older engine
        // saves are refused, never migrated (docs/save-compatibility.md).
        if version != VERSION {
            self.fail_with(BinError::VersionMismatch { found: version, expected: VERSION });
            return;
        }
        h.provinces = num(9..13);
        h.states = num(13..17);
        h.countries = num(17..21);
        h.techs = num(21..25);
        h.events = num(25..29);
        self.pos = 29;
    }

    /// Marks the start of a named section of a save file. A reader that is out of step
    /// stops here and names the section instead of reading on into unrelated bytes.
    /// State fingerprints carry no markers, so adding or moving one changes no checksum.
    pub fn section(&mut self, name: &'static str) {
        if self.lenient || self.err.is_some() {
            return;
        }
        // FNV-1a of the name.
        let tag = name.bytes().fold(0x811C_9DC5_u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193));
        let mut found = tag;
        self.prim(&mut found);
        if !self.write && self.err.is_none() && found != tag {
            self.fail_with(BinError::SectionMismatch(name));
        }
    }

    fn prim<T: Prim>(&mut self, x: &mut T) {
        if self.err.is_some() {
            return;
        }
        if self.write {
            T::put(*x, &mut self.buf);
        } else if let Some(src) = self.buf.get(self.pos..).filter(|src| src.len() >= T::SIZE) {
            *x = T::take(src);
            self.pos += T::SIZE;
        } else {
            self.fail_with(BinError::Truncated);
        }
    }

    /// One number in little-endian byte order.
    pub fn num<T: Prim>(&mut self, x: &mut T) {
        self.prim(x)
    }

    /// A `usize`, stored as `u64`.
    pub fn usize(&mut self, x: &mut usize) {
        let mut v = *x as u64;
        self.prim(&mut v);
        *x = aoww_types::cast::to_usize(v);
    }

    pub fn boolean(&mut self, x: &mut bool) {
        let mut b = *x as u8;
        self.prim(&mut b);
        *x = b != 0;
    }

    /// A string: byte length, then UTF-8 bytes.
    pub fn string(&mut self, s: &mut String) {
        let mut len = if self.write { aoww_types::cast::to_u32(s.len()) } else { 0 };
        self.num(&mut len);
        if self.err.is_some() {
            return;
        }
        if self.write {
            self.buf.extend_from_slice(s.as_bytes());
        } else {
            let end = self.pos + len as usize;
            match self.buf.get(self.pos..end).map(std::str::from_utf8) {
                Some(Ok(value)) => {
                    *s = value.to_owned();
                    self.pos = end;
                }
                Some(Err(_)) => self.fail_with(BinError::InvalidUtf8),
                None => self.fail_with(BinError::Truncated),
            }
        }
    }

    /// A list: element count, then the elements.
    pub fn vec<T: Saveable + Default>(&mut self, v: &mut Vec<T>) {
        self.vec_counted(v, None);
    }

    /// `vec` for a list whose length the game data fixes (one per country, province or
    /// state): a file with another count fails here and leaves `v` as it was, before any
    /// dependent validation can index the list.
    pub fn vec_len<T: Saveable + Default>(&mut self, v: &mut Vec<T>, len: usize) {
        self.vec_counted(v, Some(len));
    }

    /// Reads or writes a list's element count; on reading, a count other than `expect` fails.
    fn list_count(&mut self, len: usize, expect: Option<usize>) -> u32 {
        let mut n = if self.write { aoww_types::cast::to_u32(len) } else { 0 };
        self.num(&mut n);
        if !self.write && self.err.is_none() && expect.is_some_and(|want| n as usize != want) {
            self.fail_with(BinError::CountMismatch);
        }
        n
    }

    /// These collection encodings already require at least one payload byte
    /// per element. Reject an impossible count; never silently shorten it.
    /// Compare without narrowing the remaining byte count to u32 (>4 GiB).
    pub fn checked_collection_count(&mut self, count: u32) -> Option<usize> {
        if self.err.is_some() {
            return None;
        }
        let remaining = self.buf.len().saturating_sub(self.pos);
        if u64::from(count) > remaining as u64 {
            self.fail("invalid collection element count: exceeds remaining save bytes");
            return None;
        }
        Some(count as usize)
    }

    fn vec_counted<T: Saveable + Default>(&mut self, v: &mut Vec<T>, expect: Option<usize>) {
        let n = self.list_count(v.len(), expect);
        if self.err.is_some() {
            return;
        }
        if self.write {
            for x in v.iter_mut() {
                x.state(self);
            }
        } else {
            let Some(n) = self.checked_collection_count(n) else {
                return;
            };
            v.clear();
            if v.try_reserve(n).is_err() {
                self.fail("cannot allocate save collection");
                return;
            }
            for _ in 0..n {
                let mut x = T::default();
                x.state(self);
                v.push(x);
                if self.err.is_some() {
                    break;
                }
            }
        }
    }

    /// A list of `T` (count, then each element) for types without a `Default`: `make` gives a
    /// blank element to read into, `each` reads or writes one.
    pub fn list<T>(&mut self, v: &mut Vec<T>, make: impl Fn() -> T, each: impl FnMut(&mut Bin, &mut T)) {
        self.list_counted(v, None, make, each);
    }

    /// `list` with a fixed length (see `vec_len`).
    pub fn list_len<T>(&mut self, v: &mut Vec<T>, len: usize, make: impl Fn() -> T, each: impl FnMut(&mut Bin, &mut T)) {
        self.list_counted(v, Some(len), make, each);
    }

    fn list_counted<T>(&mut self, v: &mut Vec<T>, expect: Option<usize>, make: impl Fn() -> T, mut each: impl FnMut(&mut Bin, &mut T)) {
        let n = self.list_count(v.len(), expect);
        if self.write {
            for x in v.iter_mut() {
                each(self, x);
            }
            return;
        }
        if self.err.is_some() {
            return;
        }
        v.clear();
        // Every element takes at least one byte, so a corrupt count stops at the end of the file.
        for _ in 0..n {
            if self.err.is_some() {
                break;
            }
            let mut x = make();
            each(self, &mut x);
            v.push(x);
        }
    }

    /// One value whose type decides the encoding.
    pub fn item<T: Saveable>(&mut self, x: &mut T) {
        x.state(self)
    }

    /// A per-resource array.
    pub fn res<T: Saveable + Default, const N: usize>(&mut self, a: &mut [T; N]) {
        self.item(a);
    }

    /// A list of per-resource arrays (see `res`).
    pub fn res_vec<T: Saveable + Default + Copy, const N: usize>(&mut self, v: &mut Vec<[T; N]>) {
        self.res_vec_counted(v, None);
    }

    /// `res_vec` with a fixed length (see `vec_len`).
    pub fn res_vec_len<T: Saveable + Default + Copy, const N: usize>(&mut self, v: &mut Vec<[T; N]>, len: usize) {
        self.res_vec_counted(v, Some(len));
    }

    fn res_vec_counted<T: Saveable + Default + Copy, const N: usize>(&mut self, v: &mut Vec<[T; N]>, expect: Option<usize>) {
        let count = self.list_count(v.len(), expect);
        if self.err.is_some() {
            return;
        }
        if self.writing() {
            for a in v.iter_mut() {
                self.res(a);
            }
        } else {
            let Some(n) = self.checked_collection_count(count) else {
                return;
            };
            v.clear();
            for _ in 0..n {
                let mut a = [T::default(); N];
                self.res(&mut a);
                v.push(a);
                if self.err.is_some() {
                    break;
                }
            }
        }
    }

    /// A land-kit array.
    pub fn kit<const N: usize>(&mut self, kit: &mut [i64; N]) {
        self.item(kit);
    }
    pub fn kits<const N: usize>(&mut self, kits: &mut Vec<[i64; N]>) {
        self.kits_counted(kits, None);
    }

    /// `kits` with a fixed length (see `vec_len`).
    pub fn kits_len<const N: usize>(&mut self, kits: &mut Vec<[i64; N]>, len: usize) {
        self.kits_counted(kits, Some(len));
    }

    fn kits_counted<const N: usize>(&mut self, kits: &mut Vec<[i64; N]>, expect: Option<usize>) {
        let count = self.list_count(kits.len(), expect);
        if self.err.is_some() {
            return;
        }
        if self.writing() {
            for kit in kits {
                self.kit(kit);
            }
        } else {
            let width = N;
            if count as usize > (self.buf.len() - self.pos) / (width * 8) {
                self.fail("invalid equipment array count");
                return;
            }
            kits.clear();
            for _ in 0..count {
                let mut kit = [0; N];
                self.kit(&mut kit);
                kits.push(kit);
                if self.err.is_some() {
                    break;
                }
            }
        }
    }
}

pub trait Prim: Copy {
    const SIZE: usize;
    fn put(self, out: &mut Vec<u8>);
    fn take(src: &[u8]) -> Self;
}

macro_rules! prim {
    ($($t:ty),*) => {$(
        impl Prim for $t {
            const SIZE: usize = std::mem::size_of::<$t>();
            fn put(self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn take(src: &[u8]) -> Self {
                let mut b = [0u8; std::mem::size_of::<$t>()];
                for (dst, byte) in b.iter_mut().zip(src) {
                    *dst = *byte;
                }
                <$t>::from_le_bytes(b)
            }
        }
    )*};
}

prim!(u8, u16, u32, u64, i8, i16, i32, i64, f32, f64);

/// A province id is stored exactly as its `u32`, so the file layout is unchanged.
impl Prim for aoww_types::ProvinceId {
    const SIZE: usize = std::mem::size_of::<u32>();
    fn put(self, out: &mut Vec<u8>) {
        self.0.put(out);
    }
    fn take(src: &[u8]) -> Self {
        Self(u32::take(src))
    }
}

/// A state id is stored exactly as its `u32`, so the file layout is unchanged.
impl Prim for aoww_types::StateId {
    const SIZE: usize = std::mem::size_of::<u32>();
    fn put(self, out: &mut Vec<u8>) {
        self.0.put(out);
    }
    fn take(src: &[u8]) -> Self {
        Self(u32::take(src))
    }
}

/// A country id is stored exactly as its `u16`, so the file layout is unchanged.
impl Prim for aoww_types::CountryId {
    const SIZE: usize = std::mem::size_of::<u16>();
    fn put(self, out: &mut Vec<u8>) {
        self.0.put(out);
    }
    fn take(src: &[u8]) -> Self {
        Self(u16::take(src))
    }
}

/// One value's encoding. Implementations run unchanged in both directions,
/// which is what keeps the file layout from drifting.
pub trait Saveable {
    fn state(&mut self, b: &mut Bin);
}

impl<T: Prim> Saveable for T {
    fn state(&mut self, b: &mut Bin) {
        b.prim(self)
    }
}

impl Saveable for bool {
    fn state(&mut self, b: &mut Bin) {
        b.boolean(self)
    }
}

impl Saveable for String {
    fn state(&mut self, b: &mut Bin) {
        b.string(self)
    }
}

impl<T: Saveable + Default> Saveable for Vec<T> {
    fn state(&mut self, b: &mut Bin) {
        b.vec(self)
    }
}

impl<T: Saveable + Default> Saveable for Option<T> {
    fn state(&mut self, b: &mut Bin) {
        let mut some = if b.write { self.is_some() } else { false };
        b.boolean(&mut some);
        if b.err.is_some() {
            return;
        }
        if b.write {
            if let Some(x) = self {
                x.state(b);
            }
        } else if some {
            let mut x = T::default();
            x.state(b);
            *self = Some(x);
        } else {
            *self = None;
        }
    }
}

/// Tuples save their fields in order.
macro_rules! tuple_saveable {
    ($($t:ident $i:tt),+) => {
        impl<$($t: Saveable),+> Saveable for ($($t,)+) {
            fn state(&mut self, b: &mut Bin) { $(self.$i.state(b);)+ }
        }
    };
}
tuple_saveable!(A 0, B 1);
tuple_saveable!(A 0, B 1, C 2);
tuple_saveable!(A 0, B 1, C 2, D 3);

impl<T: Saveable, const N: usize> Saveable for [T; N] {
    fn state(&mut self, b: &mut Bin) {
        for x in self.iter_mut() {
            x.state(b);
        }
    }
}

impl<T: Saveable + Default> Saveable for std::collections::VecDeque<T> {
    fn state(&mut self, b: &mut Bin) {
        let mut n = if b.write { aoww_types::cast::to_u32(self.len()) } else { 0 };
        b.num(&mut n);
        if b.err.is_some() {
            return;
        }
        if b.write {
            for x in self.iter_mut() {
                x.state(b);
            }
        } else {
            let Some(n) = b.checked_collection_count(n) else {
                return;
            };
            self.clear();
            if self.try_reserve(n).is_err() {
                b.fail("cannot allocate save collection");
                return;
            }
            for _ in 0..n {
                let mut x = T::default();
                x.state(b);
                self.push_back(x);
                if b.err.is_some() {
                    break;
                }
            }
        }
    }
}

impl Saveable for std::collections::BTreeSet<String> {
    fn state(&mut self, b: &mut Bin) {
        let mut n = if b.write { aoww_types::cast::to_u32(self.len()) } else { 0 };
        b.num(&mut n);
        if b.err.is_some() {
            return;
        }
        if b.write {
            for x in self.iter().cloned().collect::<Vec<_>>() {
                let bytes = x.as_bytes();
                let len = aoww_types::cast::to_u32(bytes.len());
                b.buf.extend_from_slice(&len.to_le_bytes());
                b.buf.extend_from_slice(bytes);
            }
        } else {
            let Some(n) = b.checked_collection_count(n) else {
                return;
            };
            self.clear();
            for _ in 0..n {
                let mut s = String::new();
                s.state(b);
                if !self.insert(s) {
                    b.fail("duplicate set entry");
                }
                if b.err.is_some() {
                    break;
                }
            }
        }
    }
}

impl Saveable for aoww_types::WeatherCondition {
    fn state(&mut self, b: &mut Bin) {
        let mut tag = if b.writing() { *self as u8 } else { 0 };
        b.num(&mut tag);
        *self = match tag {
            0 => aoww_types::WeatherCondition::Clear,
            1 => aoww_types::WeatherCondition::Mud,
            2 => aoww_types::WeatherCondition::DeepSnow,
            3 => aoww_types::WeatherCondition::DesertHeat,
            4 => aoww_types::WeatherCondition::MonsoonRain,
            _ => {
                b.fail("存档损坏：未知天气");
                return;
            }
        };
    }
}

/// A value stored in a name-keyed map: the map writes its count, then each
/// name followed by the value's own encoding.
pub trait MapValue: Default {
    fn entry(&mut self, b: &mut Bin);
}

impl MapValue for f64 {
    fn entry(&mut self, b: &mut Bin) {
        b.prim(self);
    }
}

impl MapValue for bool {
    /// Stored as one byte; anything but 0 or 1 is corrupt.
    fn entry(&mut self, b: &mut Bin) {
        let mut v = *self as u8;
        b.prim(&mut v);
        if !b.write {
            if v > 1 {
                b.fail("invalid boolean");
            }
            *self = v == 1;
        }
    }
}

impl MapValue for Vec<String> {
    fn entry(&mut self, b: &mut Bin) {
        b.vec(self);
    }
}

impl<V: MapValue> Saveable for std::collections::BTreeMap<String, V> {
    fn state(&mut self, b: &mut Bin) {
        let mut n = if b.write { aoww_types::cast::to_u32(self.len()) } else { 0 };
        b.num(&mut n);
        if b.err.is_some() {
            return;
        }
        if b.write {
            for (k, v) in self.iter_mut() {
                let mut k = k.clone();
                b.string(&mut k);
                v.entry(b);
            }
        } else {
            let Some(n) = b.checked_collection_count(n) else {
                return;
            };
            self.clear();
            for _ in 0..n {
                let mut k = String::new();
                let mut v = V::default();
                b.string(&mut k);
                v.entry(b);
                if self.insert(k, v).is_some() {
                    b.fail("duplicate map key");
                }
                if b.err.is_some() {
                    break;
                }
            }
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LeaderInfoSerde {
    character: String,
    name: String,
    id: i64,
    traits: Vec<String>,
}

impl Saveable for aoww_types::LeaderInfo {
    fn state(&mut self, b: &mut Bin) {
        if b.writing() {
            let mut staged =
                LeaderInfoSerde { character: self.character.clone(), name: self.name.clone(), id: self.id, traits: self.traits.clone() };
            b.serde_inline(&mut staged);
        } else {
            let mut staged = LeaderInfoSerde { character: String::new(), name: String::new(), id: 0, traits: Vec::new() };
            b.serde_inline(&mut staged);
            *self = Self { character: staged.character, name: staged.name, id: staged.id, traits: staged.traits };
        }
    }
}

impl Saveable for aoww_types::RosterLeader {
    fn state(&mut self, b: &mut Bin) {
        b.string(&mut self.group);
        self.leader.state(b);
        b.string(&mut self.ideology);
    }
}

#[cfg(test)]
#[path = "lib_unit_tests.rs"]
mod tests;

#[test]
fn a_section_marker_stops_an_out_of_step_reader_and_stays_out_of_fingerprints() {
    let mut out = Bin::writer();
    out.section("map");
    let bytes = out.written().unwrap();

    let mut matching = Bin::reader(bytes.clone());
    matching.section("map");
    assert_eq!(matching.done(), Ok(()));

    let mut shifted = Bin::reader(bytes);
    shifted.section("forces");
    assert_eq!(shifted.done(), Err(BinError::SectionMismatch("forces")));

    let mut fingerprint = Bin::digest_writer();
    fingerprint.section("map");
    assert_eq!(fingerprint.written(), Ok(Vec::new()));
}

#[test]
fn repeated_collection_keys_are_rejected() {
    for map in [true, false] {
        let mut out = Bin::writer();
        out.num(&mut 2u32);
        for _ in 0..2 {
            out.string(&mut String::from("repeat"));
            if map {
                out.boolean(&mut true);
            }
        }
        let mut input = Bin::reader(out.written().unwrap());
        if map {
            input.item(&mut std::collections::BTreeMap::<String, bool>::new());
        } else {
            input.item(&mut std::collections::BTreeSet::<String>::new());
        }
        assert!(input.is_err());
    }
}
