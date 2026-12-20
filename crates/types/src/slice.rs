//! Slice helpers that keep indexing out of the callers.

/// Adjacent pairs of a slice as fixed-size arrays, so callers can write `w[0]` and `w[1]`
/// without an indexing lint: constant indexes into an array are checked at compile time.
pub trait Pairs<T> {
    /// Same items as `windows(2)`, typed as `&[T; 2]`. Empty and one-item slices yield nothing.
    fn pairs<'a>(&'a self) -> impl Iterator<Item = &'a [T; 2]> + 'a
    where
        T: 'a;
}

impl<T> Pairs<T> for [T] {
    fn pairs<'a>(&'a self) -> impl Iterator<Item = &'a [T; 2]> + 'a
    where
        T: 'a,
    {
        self.windows(2).filter_map(|w| <&[T; 2]>::try_from(w).ok())
    }
}

/// Typed identifiers that address per-country, per-province, or per-state slices.
pub trait IdIndex: Copy {
    fn index(self) -> usize;
}

impl IdIndex for crate::CountryId {
    #[inline]
    fn index(self) -> usize {
        Self::index(self)
    }
}

impl IdIndex for crate::ProvinceId {
    #[inline]
    fn index(self) -> usize {
        Self::index(self)
    }
}

impl IdIndex for crate::StateId {
    #[inline]
    fn index(self) -> usize {
        Self::index(self)
    }
}

/// Typed slice indexing helpers that avoid raw `slice[idx]` indexing lints.
pub trait IdSlice<T> {
    fn id_get<I: IdIndex>(&self, id: I) -> Option<&T>;
    fn id_get_mut<I: IdIndex>(&mut self, id: I) -> Option<&mut T>;
    fn id_copy<I: IdIndex>(&self, id: I) -> Option<T>
    where
        T: Copy;
    fn id_or<I: IdIndex>(&self, id: I, default: T) -> T
    where
        T: Copy;
    fn id_or_default<I: IdIndex>(&self, id: I) -> T
    where
        T: Copy + Default;
    fn id_set<I: IdIndex>(&mut self, id: I, value: T) -> bool;
}

impl<T> IdSlice<T> for [T] {
    #[inline]
    fn id_get<I: IdIndex>(&self, id: I) -> Option<&T> {
        self.get(id.index())
    }

    #[inline]
    fn id_get_mut<I: IdIndex>(&mut self, id: I) -> Option<&mut T> {
        self.get_mut(id.index())
    }

    #[inline]
    fn id_copy<I: IdIndex>(&self, id: I) -> Option<T>
    where
        T: Copy,
    {
        self.get(id.index()).copied()
    }

    #[inline]
    fn id_or<I: IdIndex>(&self, id: I, default: T) -> T
    where
        T: Copy,
    {
        self.get(id.index()).copied().unwrap_or(default)
    }

    #[inline]
    fn id_or_default<I: IdIndex>(&self, id: I) -> T
    where
        T: Copy + Default,
    {
        self.get(id.index()).copied().unwrap_or_default()
    }

    #[inline]
    fn id_set<I: IdIndex>(&mut self, id: I, value: T) -> bool {
        if let Some(slot) = self.get_mut(id.index()) {
            *slot = value;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
#[path = "slice_unit_tests.rs"]
mod tests;
