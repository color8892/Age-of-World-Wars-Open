//! Pure lend-lease error and survivor batch apportionment rules, independent of `World`.

use std::collections::BTreeMap;

/// Why a lend-lease cannot be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LendLeaseError {
    /// Not two different living countries.
    Invalid,
    /// The receiver is at war with the sender.
    Enemy,
    /// The rules require the receiver to be at war, and it is not.
    NotAtWar,
    /// World tension is below the sender's `lend_lease_tension`.
    Tension,
    /// No line, an unknown kind, or a zero amount.
    NoEquipment,
    /// The `allow_lend_lease` game rule: BLOCKED, SAME_IDEOLOGY or SAME_FACTION.
    Blocked,
    Ideology,
    Faction,
}

impl LendLeaseError {
    pub fn message(self) -> &'static str {
        match self {
            Self::Invalid => "not a valid lend-lease partner",
            Self::Enemy => "cannot lend-lease to an enemy",
            Self::NotAtWar => "the receiver must be at war",
            Self::Tension => "world tension is below our lend-lease limit",
            Self::NoEquipment => "no equipment selected",
            Self::Blocked => "game rule: lend-lease is blocked",
            Self::Ideology => "game rule: only to countries of our ruling ideology",
            Self::Faction => "game rule: only to countries in our faction",
        }
    }
}

/// Apportion aggregate survivors over actual named and anonymous batches by largest remainder;
/// ties use stable model order. Returns only the surviving named model counts.
pub fn surviving_named_lots(
    before: &[i64],
    after: &[i64],
    lots: &BTreeMap<u32, i64>,
    kinds: &BTreeMap<u32, usize>,
    convoys: u32,
    sailed: u32,
) -> BTreeMap<u32, i64> {
    let mut survivors = BTreeMap::new();
    for (slot, (&held, &left)) in before.iter().zip(after).enumerate() {
        let mut batches: Vec<_> =
            lots.iter().filter_map(|(&id, &count)| (count > 0 && kinds.get(&id) == Some(&slot)).then_some((Some(id), count))).collect();
        let named: i64 = batches.iter().map(|(_, n)| *n).sum();
        let anonymous = held - named;
        if anonymous > 0 {
            batches.push((None, anonymous));
        }
        let mut allocated: Vec<_> = batches
            .into_iter()
            .map(|(id, n)| {
                let product = u128::from(n.unsigned_abs()) * u128::from(convoys);
                (id, aoww_types::cast::to_i64(product / u128::from(sailed)), product % u128::from(sailed))
            })
            .collect();
        let rounding = left - allocated.iter().map(|(_, n, _)| *n).sum::<i64>();
        allocated.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        for (_, n, _) in allocated.iter_mut().take(aoww_types::cast::to_usize(rounding.max(0))) {
            *n += 1;
        }
        for (id, n, _) in allocated {
            if let Some(id) = id
                && n > 0
            {
                survivors.insert(id, n);
            }
        }
    }
    survivors
}

#[cfg(test)]
#[path = "lend_lease_unit_tests.rs"]
mod tests;

impl From<LendLeaseError> for aoww_types::command_error::CommandError {
    fn from(error: LendLeaseError) -> Self {
        use LendLeaseError as E;
        let reason = error.message();
        match error {
            E::Invalid | E::NoEquipment => Self::Invalid(reason),
            E::Enemy | E::NotAtWar | E::Tension | E::Blocked | E::Ideology | E::Faction => Self::Forbidden(reason),
        }
    }
}
