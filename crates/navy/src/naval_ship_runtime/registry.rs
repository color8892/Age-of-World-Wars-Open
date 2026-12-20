//! Runtime IDs start at zero and are normally issued in order. Keep that
//! prefix directly addressable, including any holes left by retired countries.
//! Save files may contain gaps or rows in another order. Store the remaining
//! IDs in a sorted tail so memory use never depends on the largest saved ID.

use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub(super) struct Registry<T> {
    rows: Vec<Option<T>>,
    tail: BTreeMap<u64, T>,
}

impl<T> Default for Registry<T> {
    fn default() -> Self {
        Self { rows: Vec::new(), tail: BTreeMap::new() }
    }
}

impl<T> Registry<T> {
    #[inline]
    pub(super) fn get(&self, id: &u64) -> Option<&T> {
        if let Ok(i) = usize::try_from(*id)
            && let Some(slot) = self.rows.get(i)
        {
            return slot.as_ref();
        }
        self.tail.get(id)
    }

    #[inline]
    pub(super) fn get_mut(&mut self, id: &u64) -> Option<&mut T> {
        if let Ok(i) = usize::try_from(*id)
            && let Some(slot) = self.rows.get_mut(i)
        {
            return slot.as_mut();
        }
        self.tail.get_mut(id)
    }

    pub(super) fn insert(&mut self, id: u64, value: T) -> Option<T> {
        if let Ok(i) = usize::try_from(id)
            && let Some(slot) = self.rows.get_mut(i)
        {
            return slot.replace(value);
        }
        if id != self.rows.len() as u64 {
            return self.tail.insert(id, value);
        }
        self.rows.push(Some(value));
        // Filling a gap can complete a run of out-of-order snapshot rows.
        while let Some(next) = self.tail.remove(&(self.rows.len() as u64)) {
            self.rows.push(Some(next));
        }
        None
    }

    pub(super) fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        for slot in &mut self.rows {
            if slot.as_ref().is_some_and(|row| !keep(row)) {
                *slot = None;
            }
        }
        self.tail.retain(|_, row| keep(row));
    }

    pub(super) fn values(&self) -> impl DoubleEndedIterator<Item = &T> {
        self.rows.iter().flatten().chain(self.tail.values())
    }

    pub(super) fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.rows.iter_mut().flatten().chain(self.tail.values_mut())
    }

    pub(super) fn len(&self) -> usize {
        self.rows.iter().flatten().count() + self.tail.len()
    }
}

#[cfg(test)]
#[path = "registry_unit_tests.rs"]
mod tests;
