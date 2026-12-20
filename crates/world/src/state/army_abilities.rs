use aoww_save::{Bin, Saveable};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum ArmyAbilityScope {
    Army(u32),
    Group(u32),
}

impl Default for ArmyAbilityScope {
    fn default() -> Self {
        Self::Army(0)
    }
}

impl Saveable for ArmyAbilityScope {
    fn state(&mut self, b: &mut Bin) {
        let mut kind = if matches!(self, Self::Group(_)) { 1u8 } else { 0 };
        let mut id = self.id();
        b.num(&mut kind);
        b.num(&mut id);
        if kind > 1 {
            b.fail("invalid army ability scope");
        }
        if !b.writing() {
            *self = if kind == 1 { Self::Group(id) } else { Self::Army(id) };
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActiveArmyAbility {
    pub owner: u16,
    pub commander: u32,
    pub scope: ArmyAbilityScope,
    pub ability: String,
    pub started_hour: u64,
    pub expires_hour: u64,
    pub cooldown_until_hour: u64,
    /// Paid battalions cap live scope strength after later additions.
    pub paid_battalions: u32,
    /// An open toggle's next daily charge (v215); 0 for timed or closed abilities.
    pub next_charge_hour: u64,
}

impl Saveable for ActiveArmyAbility {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.num(&mut self.commander);
        self.scope.state(b);
        b.string(&mut self.ability);
        b.num(&mut self.started_hour);
        b.num(&mut self.expires_hour);
        b.num(&mut self.cooldown_until_hour);
        b.num(&mut self.paid_battalions);
        b.num(&mut self.next_charge_hour);
    }
}

impl ArmyAbilityScope {
    pub fn kind(self) -> &'static str {
        match self {
            Self::Army(_) => "army",
            Self::Group(_) => "group",
        }
    }
    pub fn id(self) -> u32 {
        match self {
            Self::Army(id) | Self::Group(id) => id,
        }
    }
    pub fn from_player(kind: &str, id: u32) -> Result<Self, String> {
        match kind {
            "army" => Ok(Self::Army(id)),
            "group" | "army_group" => Ok(Self::Group(id)),
            _ => Err(format!("unknown army ability scope `{kind}`")),
        }
    }
}
