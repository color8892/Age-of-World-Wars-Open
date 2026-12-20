//! Country custom variables retain native raw provenance separately from the
//! existing float view. Mutable access invalidates provenance, even for an
//! overwrite with the same float bits. There is intentionally no DerefMut.
use aoww_save::{Bin, Saveable};
use std::collections::{BTreeMap, btree_map};
use std::ops::Deref;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawVariable {
    pub legacy_key: String,
    pub value: i64,
    pub present: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct VariableStore {
    legacy: BTreeMap<String, f64>,
    pub raw: BTreeMap<String, RawVariable>,
}

fn canonical(name: &str) -> Option<String> {
    (name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && name.bytes().next().is_some_and(|b| !b.is_ascii_digit()))
        .then(|| name.to_ascii_lowercase())
}

impl Deref for VariableStore {
    type Target = BTreeMap<String, f64>;
    fn deref(&self) -> &Self::Target {
        &self.legacy
    }
}
impl FromIterator<(String, f64)> for VariableStore {
    fn from_iter<T: IntoIterator<Item = (String, f64)>>(iter: T) -> Self {
        Self { legacy: iter.into_iter().collect(), raw: BTreeMap::new() }
    }
}
impl<'a> IntoIterator for &'a VariableStore {
    type Item = (&'a String, &'a f64);
    type IntoIter = btree_map::Iter<'a, String, f64>;
    fn into_iter(self) -> Self::IntoIter {
        self.legacy.iter()
    }
}

impl VariableStore {
    pub fn is_custom_name(name: &str) -> bool {
        canonical(name).is_some()
    }
    fn invalidate(&mut self, name: &str) {
        if let Some(key) = canonical(name) {
            self.raw.remove(&key);
        }
    }
    pub fn insert(&mut self, key: String, value: f64) -> Option<f64> {
        self.invalidate(&key);
        self.legacy.insert(key, value)
    }
    pub fn remove(&mut self, key: &str) -> Option<f64> {
        self.invalidate(key);
        self.legacy.remove(key)
    }
    pub fn entry(&mut self, key: String) -> btree_map::Entry<'_, String, f64> {
        self.invalidate(&key);
        self.legacy.entry(key)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut f64> {
        self.invalidate(key);
        self.legacy.get_mut(key)
    }
    pub fn iter_mut(&mut self) -> btree_map::IterMut<'_, String, f64> {
        self.raw.clear();
        self.legacy.iter_mut()
    }
    pub fn clear(&mut self) {
        self.raw.clear();
        self.legacy.clear();
    }
    /// Caller has decoded an actual native scoped operand, not a float view.
    pub fn set_proven(&mut self, key: String, value: i64) {
        if let Some(name) = canonical(&key) {
            self.legacy.retain(|old, _| old.to_ascii_lowercase() != name);
        }
        self.legacy.insert(key.clone(), value as f64 / 100_000.0);
        if let Some(canonical) = canonical(&key) {
            self.raw.insert(canonical, RawVariable { legacy_key: key, value, present: true });
        }
    }
    pub fn clear_proven(&mut self, key: &str) {
        if let Some(name) = canonical(key) {
            self.legacy.retain(|old, _| old.to_ascii_lowercase() != name);
        } else {
            self.legacy.remove(key);
        }
        if let Some(canonical) = canonical(key) {
            // This records proved custom identity and native missing value0.
            self.raw.insert(canonical, RawVariable { legacy_key: key.into(), value: 0, present: false });
        }
    }
    /// Missing/legacy inputs are Unknown. A proved clear has an explicit zero
    /// record; this avoids treating an unclassified builtin as a custom name.
    pub fn known_raw(&self, name: &str) -> Option<i64> {
        self.raw.get(&canonical(name)?).map(|row| row.value)
    }
    pub fn destination_raw(&self, name: &str) -> Option<i64> {
        if let Some(raw) = self.known_raw(name) {
            return Some(raw);
        }
        let canonical = canonical(name)?;
        (!self.legacy.keys().any(|key| key.to_ascii_lowercase() == canonical)).then_some(0)
    }
    pub fn state_raw(&mut self, b: &mut Bin) {
        let mut count = if b.writing() { aoww_types::cast::to_u32(self.raw.len()) } else { 0 };
        b.num(&mut count);
        if b.writing() {
            for (key, row) in &self.raw {
                let mut key = key.clone();
                let mut source = row.legacy_key.clone();
                let mut value = row.value;
                let mut tag = row.present as u8;
                b.string(&mut key);
                b.string(&mut source);
                b.num(&mut value);
                b.num(&mut tag);
            }
        } else {
            self.raw.clear();
            let Some(count) = b.checked_collection_count(count) else {
                return;
            };
            let mut previous = None;
            for _ in 0..count {
                let mut key = String::new();
                let mut source = String::new();
                let mut value = 0i64;
                let mut tag = 0u8;
                b.string(&mut key);
                b.string(&mut source);
                b.num(&mut value);
                b.num(&mut tag);
                if tag > 1 {
                    b.fail("invalid raw country variable tag");
                    return;
                }
                let present = tag == 1;
                let aliases = self.legacy.keys().filter(|name| name.eq_ignore_ascii_case(&key)).collect::<Vec<_>>();
                if canonical(&source).as_ref() != Some(&key)
                    || previous.as_ref().is_some_and(|old| old >= &key)
                    || if present { aliases.len() != 1 || aliases.first().copied() != Some(&source) } else { !aliases.is_empty() }
                    || if present {
                        self.legacy.get(&source).is_none_or(|v| v.to_bits() != (value as f64 / 100_000.0).to_bits())
                    } else {
                        value != 0 || self.legacy.contains_key(&source)
                    }
                {
                    b.fail("invalid raw country variable");
                    return;
                }
                previous = Some(key.clone());
                self.raw.insert(key, RawVariable { legacy_key: source, value, present });
            }
        }
    }
}
impl Saveable for VariableStore {
    fn state(&mut self, b: &mut Bin) {
        if !b.writing() {
            self.raw.clear();
        }
        if b.writing() && self.legacy.iter().any(|(key, value)| key.is_empty() || !value.is_finite()) {
            b.fail("invalid country variable map");
            return;
        }
        if b.writing() {
            b.item(&mut self.legacy);
            return;
        }
        let mut count = 0u32;
        b.num(&mut count);
        let Some(count) = b.checked_collection_count(count) else {
            return;
        };
        self.legacy.clear();
        let mut previous = None;
        for _ in 0..count {
            let mut key = String::new();
            let mut value = 0.0f64;
            b.string(&mut key);
            b.num(&mut value);
            if key.is_empty() || !value.is_finite() || previous.as_ref().is_some_and(|old| old >= &key) {
                b.fail("invalid country variable map");
                return;
            }
            previous = Some(key.clone());
            self.legacy.insert(key, value);
        }
    }
}
