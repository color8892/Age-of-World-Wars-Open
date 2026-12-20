//! `Saveable` through serde derives; the codec itself lives in `aoww-save`.

/// `Saveable` through the type's serde derive: the derive is the field list.
macro_rules! serde_saveable {
    ($($t:ty),+ $(,)?) => {
        $(impl $crate::save::Saveable for $t {
            fn state(&mut self, b: &mut $crate::save::Bin) { b.serde_inline(self) }
        })+
    };
}
pub(crate) use serde_saveable;
