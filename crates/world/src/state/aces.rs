use aoww_save::{Bin, Saveable};

/// An ace (v132): its names, its kind in `common/aces` and the wing it flies with (0: none).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Ace {
    pub id: u32,
    pub owner: u16,
    pub name: String,
    pub surname: String,
    pub callsign: String,
    pub kind: String,
    pub wing: u32,
}

crate::serde_saveable!(Ace);
