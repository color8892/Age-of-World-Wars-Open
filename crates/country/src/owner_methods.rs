//! Edits that other domains' rules make to politics state, kept on [`PoliticsState`] itself.
//!
//! World split plan, step 6 (strategic weapons): a nuclear strike cuts the victim's war support
//! before it lands. The economy's MIO rules start, change and cancel research and spend a research
//! bonus on [`ResearchState`]. Like the methods in `aoww_world::owner_methods`, these write at once and
//! in the caller's order, exactly as the code they replaced, so results do not change.
use crate::politics::PoliticsState;
use crate::research::ResearchState;

impl PoliticsState {
    /// Take `cost` political power from country `c`; the caller has checked it can pay. A missing country
    /// is ignored.
    pub fn spend_political_power(&mut self, c: usize, cost: i32) {
        if let Some(pp) = self.political_power.get_mut(c) {
            *pp -= cost;
        }
    }

    /// Take `loss` war support from country `c`, not below zero, and return how much went; a missing
    /// country loses nothing.
    pub fn cut_war_support(&mut self, c: usize, loss: i32) -> i32 {
        let Some(slot) = self.war_support.get_mut(c) else {
            return 0;
        };
        let before = *slot;
        *slot = before.saturating_sub(loss).max(0);
        before - *slot
    }
}

impl ResearchState {
    /// Mark that the player picks research for country `c`; false, changing nothing, when the country
    /// is missing.
    pub fn set_tech_manual(&mut self, c: usize) -> bool {
        let Some(manual) = self.tech_manual.get_mut(c) else {
            return false;
        };
        *manual = true;
        true
    }

    /// Put `project` (technology, days of progress, total days) into research slot `slot` of country
    /// `c`; a slot the country does not have changes nothing.
    pub fn set_research_slot(&mut self, c: usize, slot: usize, project: (u16, u32, u32)) {
        if let Some(cell) = self.current_research.get_mut(c).and_then(|r| r.get_mut(slot)) {
            *cell = Some(project);
        }
    }

    /// Empty research slot `slot` of country `c` and return what was researched there.
    pub fn take_research_slot(&mut self, c: usize, slot: usize) -> Option<(u16, u32, u32)> {
        self.current_research.get_mut(c).and_then(|r| r.get_mut(slot)).and_then(Option::take)
    }

    /// Grow country `c`'s research slots with empty ones until slot `slot` exists.
    pub fn ensure_research_slot(&mut self, c: usize, slot: usize) {
        if let Some(row) = self.current_research.get_mut(c)
            && row.len() <= slot
        {
            row.resize(slot + 1, None);
        }
    }

    /// Use bonus `i` of country `c` once, removing it when it has no uses left.
    pub fn spend_research_bonus(&mut self, c: usize, i: usize) {
        if let Some(bonuses) = self.research_bonuses.get_mut(c)
            && let Some(bonus) = bonuses.get_mut(i)
        {
            bonus.uses -= 1;
            if bonus.uses == 0 {
                bonuses.remove(i);
            }
        }
    }
}
