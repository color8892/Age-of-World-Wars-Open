//! Air and sea zone province assignments with a lazily built reverse index.
use std::collections::BTreeMap;

/// Public name retained for existing callers with air assignments.
pub type AirZoneMapping = ZoneMapping;

/// Mutable province assignments with a derived, province-ordered reverse index.
/// Replacing the complete vector uses `Vec<u16>::into()`. Every mutable borrow
/// invalidates the index, including Vec methods and indexed assignments.
#[derive(Default)]
pub struct ZoneMapping {
    assignments: Vec<u16>,
    provinces: std::sync::OnceLock<BTreeMap<u16, Vec<usize>>>,
}

impl ZoneMapping {
    pub fn is_index_cached(&self) -> bool {
        self.provinces.get().is_some()
    }

    fn index(&self) -> &BTreeMap<u16, Vec<usize>> {
        self.provinces.get_or_init(|| {
            let mut index = BTreeMap::<u16, Vec<usize>>::new();
            for (p, &zone) in self.assignments.iter().enumerate() {
                index.entry(zone).or_default().push(p);
            }
            index
        })
    }

    /// Includes unassigned and synthetic zones. Consumers filter map kinds
    /// and validity according to their own rules, on the current static map.
    pub fn groups(&self) -> impl Iterator<Item = (u16, &[usize])> {
        self.index().iter().map(|(&zone, rows)| (zone, rows.as_slice()))
    }

    pub fn provinces(&self, zone: u16) -> &[usize] {
        self.index().get(&zone).map(Vec::as_slice).unwrap_or(&[])
    }
}

impl From<Vec<u16>> for ZoneMapping {
    fn from(assignments: Vec<u16>) -> Self {
        Self { assignments, provinces: std::sync::OnceLock::new() }
    }
}

impl Clone for ZoneMapping {
    fn clone(&self) -> Self {
        self.assignments.clone().into()
    }
}

impl std::fmt::Debug for ZoneMapping {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.assignments.fmt(f)
    }
}

impl PartialEq for ZoneMapping {
    fn eq(&self, other: &Self) -> bool {
        self.assignments == other.assignments
    }
}

impl Eq for ZoneMapping {}

impl PartialEq<Vec<u16>> for ZoneMapping {
    fn eq(&self, other: &Vec<u16>) -> bool {
        self.assignments == *other
    }
}

impl PartialEq<ZoneMapping> for Vec<u16> {
    fn eq(&self, other: &ZoneMapping) -> bool {
        *self == other.assignments
    }
}

impl std::ops::Deref for ZoneMapping {
    type Target = Vec<u16>;
    fn deref(&self) -> &Self::Target {
        &self.assignments
    }
}

impl std::ops::DerefMut for ZoneMapping {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.provinces.take();
        &mut self.assignments
    }
}

impl AsRef<[u16]> for ZoneMapping {
    fn as_ref(&self) -> &[u16] {
        &self.assignments
    }
}

impl AsRef<Vec<u16>> for ZoneMapping {
    fn as_ref(&self) -> &Vec<u16> {
        &self.assignments
    }
}

impl AsMut<[u16]> for ZoneMapping {
    fn as_mut(&mut self) -> &mut [u16] {
        std::ops::DerefMut::deref_mut(self)
    }
}

impl AsMut<Vec<u16>> for ZoneMapping {
    fn as_mut(&mut self) -> &mut Vec<u16> {
        std::ops::DerefMut::deref_mut(self)
    }
}

impl IntoIterator for ZoneMapping {
    type Item = u16;
    type IntoIter = std::vec::IntoIter<u16>;
    fn into_iter(self) -> Self::IntoIter {
        self.assignments.into_iter()
    }
}

impl<'a> IntoIterator for &'a ZoneMapping {
    type Item = &'a u16;
    type IntoIter = std::slice::Iter<'a, u16>;
    fn into_iter(self) -> Self::IntoIter {
        self.assignments.iter()
    }
}

impl<'a> IntoIterator for &'a mut ZoneMapping {
    type Item = &'a mut u16;
    type IntoIter = std::slice::IterMut<'a, u16>;
    fn into_iter(self) -> Self::IntoIter {
        std::ops::DerefMut::deref_mut(self).iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::ZoneMapping;
    #[test]
    fn sparse_groups_keep_province_order_and_invalidate_after_writes() {
        let mut zones = ZoneMapping::from(vec![u16::MAX, 4, 4, 65000, 4, u16::MAX]);
        assert_eq!(zones.groups().count(), 3);
        assert_eq!(zones.provinces(4), [1, 2, 4]);
        assert_eq!(zones.provinces(u16::MAX), [0, 5]);
        let saved = zones.clone();
        zones[1] = 65000;
        assert!(!zones.is_index_cached());
        assert_eq!(zones.provinces(65000), [1, 3]);
        assert_eq!(zones.provinces(4), [2, 4]);
        assert_eq!(saved.provinces(4), [1, 2, 4]);
        zones.clear();
        assert!(zones.provinces(4).is_empty());
    }
}
