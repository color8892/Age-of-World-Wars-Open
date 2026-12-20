//! A day's unpersisted material ledger. Both import priorities and optional
//! reports use the same full-rate calculations as the actual settlement.
use aoww_economy::market::BlockedBy;
use aoww_types::{cast, res};

#[derive(Debug, Default, Clone)]
pub struct LineDemand {
    pub id: u32,
    pub design: u32,
    pub kind: u8,
    pub factories: u32,
    pub working_milli: u64,
    pub efficiency: u16,
    pub units: [i32; res::N],
    pub uses: [bool; res::N],
}

/// One entry per retained contract, in the same order as the settled trade book.
#[derive(Debug, Default, Clone, Copy)]
pub struct DealReceipt {
    pub awarded: i32,
    pub received: i32,
}

#[derive(Debug, Default, Clone)]
pub struct MarketAccount {
    pub receipts: Vec<DealReceipt>,
    pub naval: [i32; res::N],
    pub energy_coal: i32,
    /// Oil asked for to refill the fuel store.
    pub fuel_oil: i32,
    pub powered_factories: i32,
    pub lines: Vec<LineDemand>,
    /// Includes state adjustments and special projects.
    pub required: [i32; res::N],
    pub stopped: [Option<BlockedBy>; res::N],
    /// Unshipped units on an awarded deal, separate from unfilled orders.
    pub undelivered: [i32; res::N],
}

fn permille(missing: i32, required: i32) -> u64 {
    if required <= 0 {
        return 0;
    }
    cast::to_u64((i64::from(missing.clamp(0, required)) * 1000 + i64::from(required) / 2) / i64::from(required))
}

impl MarketAccount {
    /// Recover the most productive factory time with one civilian factory.
    /// Use the same worst-input cap as production. Uncapped improvement
    /// breaks ties when several inputs bind or the loss is still over 50%.
    pub(super) fn priority(&self, left: &[i32; res::N], resource: usize, delivered: i32) -> (u64, u64) {
        let Some(&required) = self.required.get(resource) else { return (0, 0) };
        let Some(&missing) = left.get(resource) else { return (0, 0) };
        let before = permille(missing, required);
        let after = permille(missing.saturating_sub(delivered.max(0)), required);
        let relief = before.saturating_sub(after);
        let mut recovered = 0u64;
        let mut partial = 0u64;
        for line in self.lines.iter().filter(|line| line.uses.get(resource) == Some(&true)) {
            let others = line
                .uses
                .iter()
                .zip(left)
                .zip(&self.required)
                .enumerate()
                .filter(|(r, ((used, _), _))| *r != resource && **used)
                .map(|(_, ((_, &gap), &need))| permille(gap, need))
                .max()
                .unwrap_or(0);
            let old = before.max(others).min(500);
            let new = after.max(others).min(500);
            recovered = recovered.saturating_add(line.working_milli.saturating_mul(old - new));
            partial = partial.saturating_add(line.working_milli.saturating_mul(relief));
        }
        if resource == res::COAL && self.energy_coal > 0 {
            // The energy share is common to all powered plants. Avoid
            // charging a recipe's own coal as energy demand twice.
            let weight = cast::to_u64(self.powered_factories.max(0))
                .saturating_mul(1000)
                .saturating_mul(cast::to_u64(self.energy_coal.min(required).max(0)))
                / cast::to_u64(required.max(1));
            recovered = recovered.saturating_add(weight.saturating_mul(relief));
        }
        // Remaining demand (dockyards, projects and local consumption)
        // competes on useful units. Never reward overbuying a whole lot.
        (recovered, partial.saturating_add(cast::to_u64(delivered.max(0))))
    }
}

#[cfg(test)]
mod tests {
    use super::{LineDemand, MarketAccount, res};
    #[test]
    fn only_the_worst_input_releases_work_and_a_tied_shortage_can_progress() {
        let mut account = MarketAccount { required: [10; res::N], ..Default::default() };
        let mut line = LineDemand { working_milli: 3000, ..Default::default() };
        line.uses[res::RUBBER] = true;
        line.uses[res::STEEL] = true;
        account.lines.push(line);
        let mut left = [0; res::N];
        left[res::STEEL] = 4;
        left[res::RUBBER] = 7;
        assert_eq!(account.priority(&left, res::STEEL, 4).0, 0);
        assert_eq!(account.priority(&left, res::RUBBER, 3).0, 300_000);
        left[res::RUBBER] = 4;
        assert_eq!(account.priority(&left, res::RUBBER, 4).0, 0);
        assert!(account.priority(&left, res::RUBBER, 4) > account.priority(&left, res::CHROMIUM, 4));
        left[res::STEEL] = 0;
        assert_eq!(account.priority(&left, res::RUBBER, i32::MIN), account.priority(&left, res::RUBBER, 0));
        assert_eq!(account.priority(&left, res::RUBBER, 4).0, 1_200_000);
    }
    #[test]
    fn coal_values_only_the_power_demand_share() {
        let mut account = MarketAccount { required: [10; res::N], powered_factories: 6, energy_coal: 5, ..Default::default() };
        assert_eq!(account.priority(&[10; res::N], res::COAL, 5).0, 1_500_000);
        account.energy_coal = 0;
        assert_eq!(account.priority(&[10; res::N], res::COAL, 5), (0, 5));
    }
}
