use crate::state::army_abilities::ArmyAbilityScope;
use aoww_save::{Bin, Saveable};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArmyHqDeployment {
    pub owner: u16,
    pub commander: u32,
    pub scope: ArmyAbilityScope,
    pub division: u32,
    pub started_hour: u64,
    pub ready_hour: u64,
    pub withdraw_hour: Option<u64>,
    pub proximity: u8,
    pub root_order: u32,
}

impl Saveable for ArmyHqDeployment {
    fn state(&mut self, b: &mut Bin) {
        b.num(&mut self.owner);
        b.num(&mut self.commander);
        self.scope.state(b);
        b.num(&mut self.division);
        b.num(&mut self.started_hour);
        b.num(&mut self.ready_hour);
        let mut withdrawal = self.withdraw_hour.unwrap_or(u64::MAX);
        b.num(&mut withdrawal);
        if !b.writing() {
            self.withdraw_hour = (withdrawal != u64::MAX).then_some(withdrawal);
        }
        b.num(&mut self.proximity);
        b.num(&mut self.root_order);
    }
}
