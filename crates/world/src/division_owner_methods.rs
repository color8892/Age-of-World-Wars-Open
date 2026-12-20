//! Edits that other domains' rules make to the divisions (`World::divisions`, land's own).
//!
//! World split plan, the division slice. The divisions are a plain `Vec<Division>`, so they have no
//! type of their own to hold owner methods; [`DivisionOwnerMethods`] is that type's method set, kept
//! by land. Raids take a division out of the list and put it back, and restore its orders; the economy
//! retools divisions to a new template, sets the strength and experience a refit leaves them with and
//! deploys new recruits; the AI leases divisions to its airborne and naval operations and gives them
//! back, wipes out a capitulated country's divisions and hands out tactical directives. Each method is
//! the loop it replaced, writing at once and in the list's order, so results do not change.
use crate::types::{Division, DivisionKind, NO_HOP, NO_SLOT, TacticalDirective};
use aoww_types::CountryId;

/// The ways other domains change the divisions. Implemented for `Vec<Division>`, the type of
/// `World::divisions`; bring it into scope to call `w.divisions.method(..)`.
pub trait DivisionOwnerMethods {
    /// Take division `id` out of the list, keeping the others in order.
    fn take_division(&mut self, id: u32) -> Option<Division>;
    /// Put a division at the end of the list.
    fn add_division(&mut self, division: Division);
    /// Put back `owner`'s division `id` under the orders it had before a raid: `manual`, `order` and
    /// `front`, with no hop, march progress or order field. False when there is no such division.
    fn restore_orders_of(&mut self, id: u32, owner: CountryId, manual: bool, order: u32, front: CountryId) -> bool;
    /// Give every division that `pick` chooses the template `template` (an index into the owner's
    /// templates) and its kind.
    fn retemplate_where(&mut self, pick: impl FnMut(&Division) -> bool, template: u8, kind: DivisionKind);
    /// Set division `id`'s strength and experience; false when there is no such division.
    fn set_strength_and_exp_of(&mut self, id: u32, strength: i32, exp: u16) -> bool;
    /// Set `manual` and `order` on every division that `pick` chooses, off any front and with no order
    /// field; their ids, in the list's order.
    fn set_manual_order_where(&mut self, pick: impl FnMut(&Division) -> bool, manual: bool, order: u32) -> Vec<u32>;
    /// As [`Self::set_manual_order_where`], for the first division that `pick` chooses only.
    fn set_manual_order_of_first(&mut self, pick: impl FnMut(&Division) -> bool, manual: bool, order: u32) -> Option<u32>;
    /// As [`Self::set_manual_order_where`], for the division at index `i` of the list.
    fn set_manual_order_at(&mut self, i: usize, manual: bool, order: u32) -> bool;
    /// Bring every division of `owner` to zero strength.
    fn wipe_out_divisions_of(&mut self, owner: u16);
    /// Give each division the directive that `choose` picks for it, until day `until`.
    fn set_directives_where(&mut self, choose: impl FnMut(&Division) -> Option<TacticalDirective>, until: u32);
}

/// The order fields a manual order sets, in the order the replaced loops wrote them.
fn manual_order(d: &mut Division, manual: bool, order: u32) {
    d.manual = manual;
    d.order = order;
    d.order_slot = NO_SLOT;
    d.front = CountryId::NONE;
}

impl DivisionOwnerMethods for Vec<Division> {
    fn take_division(&mut self, id: u32) -> Option<Division> {
        let i = self.iter().position(|d| d.id == id)?;
        Some(self.remove(i))
    }

    fn add_division(&mut self, division: Division) {
        self.push(division);
    }

    fn restore_orders_of(&mut self, id: u32, owner: CountryId, manual: bool, order: u32, front: CountryId) -> bool {
        let Some(d) = self.iter_mut().find(|d| d.id == id && d.owner == owner) else {
            return false;
        };
        d.manual = manual;
        d.order = order;
        d.front = front;
        d.next = NO_HOP;
        d.progress_m = 0;
        d.order_slot = NO_SLOT;
        true
    }

    fn retemplate_where(&mut self, mut pick: impl FnMut(&Division) -> bool, template: u8, kind: DivisionKind) {
        for d in self.iter_mut().filter(|d| pick(d)) {
            d.template_id = template;
            d.kind = kind;
        }
    }

    fn set_strength_and_exp_of(&mut self, id: u32, strength: i32, exp: u16) -> bool {
        let Some(d) = self.iter_mut().find(|d| d.id == id) else {
            return false;
        };
        d.strength = strength;
        d.exp = exp;
        true
    }

    fn set_manual_order_where(&mut self, mut pick: impl FnMut(&Division) -> bool, manual: bool, order: u32) -> Vec<u32> {
        let mut ids = Vec::new();
        for d in self.iter_mut().filter(|d| pick(d)) {
            manual_order(d, manual, order);
            ids.push(d.id);
        }
        ids
    }

    fn set_manual_order_of_first(&mut self, mut pick: impl FnMut(&Division) -> bool, manual: bool, order: u32) -> Option<u32> {
        let d = self.iter_mut().find(|d| pick(d))?;
        manual_order(d, manual, order);
        Some(d.id)
    }

    fn set_manual_order_at(&mut self, i: usize, manual: bool, order: u32) -> bool {
        let Some(d) = self.get_mut(i) else {
            return false;
        };
        manual_order(d, manual, order);
        true
    }

    fn wipe_out_divisions_of(&mut self, owner: u16) {
        for d in self.iter_mut().filter(|d| d.owner == owner) {
            d.strength = 0;
        }
    }

    fn set_directives_where(&mut self, mut choose: impl FnMut(&Division) -> Option<TacticalDirective>, until: u32) {
        for d in self.iter_mut() {
            if let Some(directive) = choose(d) {
                d.directive = directive;
                d.directive_until_day = until;
            }
        }
    }
}

#[cfg(test)]
#[path = "division_owner_methods_tests.rs"]
mod tests;
