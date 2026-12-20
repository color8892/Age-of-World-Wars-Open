//! Typed identifiers. Each wraps the raw index the simulation stores in its
//! arrays, so a country cannot be passed where a province or state is expected.

use std::fmt;

/// A country slot: the index into every per-country array of the world.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, serde::Serialize, serde::Deserialize)]
#[repr(transparent)]
#[serde(transparent)]
pub struct CountryId(pub u16);

impl CountryId {
    /// The missing-country sentinel, equal to [`crate::NONE`].
    pub const NONE: CountryId = CountryId(crate::NONE);

    /// The raw slot number as stored in save files and per-country arrays.
    #[inline]
    pub const fn raw(self) -> u16 {
        self.0
    }

    /// The slot as an array index.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    #[inline]
    pub const fn is_none(self) -> bool {
        self.0 == crate::NONE
    }
}

impl From<CountryId> for u16 {
    #[inline]
    fn from(id: CountryId) -> u16 {
        id.0
    }
}

impl From<CountryId> for usize {
    #[inline]
    fn from(id: CountryId) -> usize {
        id.index()
    }
}

impl PartialEq<u16> for CountryId {
    #[inline]
    fn eq(&self, other: &u16) -> bool {
        self.0 == *other
    }
}

impl PartialEq<CountryId> for u16 {
    #[inline]
    fn eq(&self, other: &CountryId) -> bool {
        *self == other.0
    }
}

impl fmt::Debug for CountryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for CountryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// A province: the index into every per-province array of the world.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct ProvinceId(pub u32);

impl ProvinceId {
    /// The raw number as stored in save files and per-province arrays.
    #[inline]
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// The province as an array index.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

impl From<ProvinceId> for u32 {
    #[inline]
    fn from(id: ProvinceId) -> u32 {
        id.0
    }
}

impl PartialEq<u32> for ProvinceId {
    #[inline]
    fn eq(&self, other: &u32) -> bool {
        self.0 == *other
    }
}

impl PartialEq<ProvinceId> for u32 {
    #[inline]
    fn eq(&self, other: &ProvinceId) -> bool {
        *self == other.0
    }
}

impl fmt::Debug for ProvinceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for ProvinceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

/// A state: the index into every per-state array of the world.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct StateId(pub u32);

impl StateId {
    /// Sentinel for a province not belonging to any state.
    pub const NONE: StateId = StateId(u32::MAX);

    /// The raw number as stored in save files and per-state arrays.
    #[inline]
    pub const fn raw(self) -> u32 {
        self.0
    }

    /// The state as an array index.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    #[inline]
    pub const fn is_none(self) -> bool {
        self.0 == u32::MAX
    }
}

impl From<StateId> for u32 {
    #[inline]
    fn from(id: StateId) -> u32 {
        id.0
    }
}

impl From<StateId> for usize {
    #[inline]
    fn from(id: StateId) -> usize {
        id.index()
    }
}

impl PartialEq<u32> for StateId {
    #[inline]
    fn eq(&self, other: &u32) -> bool {
        self.0 == *other
    }
}

impl PartialEq<StateId> for u32 {
    #[inline]
    fn eq(&self, other: &StateId) -> bool {
        *self == other.0
    }
}

impl fmt::Debug for StateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for StateId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

#[cfg(test)]
#[path = "ids_unit_tests.rs"]
mod tests;
