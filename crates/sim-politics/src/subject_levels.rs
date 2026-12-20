//! What an autonomy level (`common/autonomous_states`) does to a subject: its rules, and the
//! trade terms with its overlord. See docs/scripting.md#script-autonomy-levels.
use super::{PoliticsHost, World, subject_tier};
use crate::targeted_economy::targeted_economy_pairs;

/// The subjects whose level hands part of their factories to their overlord, as (subject,
/// overlord, civilian share, military share). Both must exist.
pub fn factory_handovers(w: &World, host: &dyn PoliticsHost) -> Vec<(u16, u16, f64, f64)> {
    let mut out = subject_factory_handovers(w);
    for r in targeted_economy_pairs(w, host) {
        // A war between the two suspends the arrangement: no factories work for an enemy.
        if (r.cic > 0.0 || r.mic > 0.0) && !w.wars.at_war(r.source, r.target) {
            out.push((r.source, r.target, r.cic.max(0.0), r.mic.max(0.0)));
        }
    }
    // A source never hands over more than all of its civilian or military factories.
    let mut total = vec![(0.0f64, 0.0f64); w.st.n_countries];
    for &(s, _, civ, mil) in &out {
        if let Some(slot) = total.get_mut(s as usize) {
            slot.0 += civ;
            slot.1 += mil;
        }
    }
    for row in &mut out {
        if let Some(&(civ, mil)) = total.get(row.0 as usize) {
            if civ > 1.0 {
                row.2 /= civ;
            }
            if mil > 1.0 {
                row.3 /= mil;
            }
        }
    }
    out
}

fn subject_factory_handovers(w: &World) -> Vec<(u16, u16, f64, f64)> {
    (0..aoww_types::cast::to_u16(w.st.n_countries))
        .filter_map(|s| {
            let m = w.diplomacy.subjects.overlord.get(s as usize).copied().flatten()?;
            if !w.alive.get(s as usize).copied().unwrap_or(false) || !w.alive.get(m as usize).copied().unwrap_or(false) {
                return None;
            }
            let tier = subject_tier(w, s)?;
            (tier.civ_to_overlord > 0.0 || tier.mil_to_overlord > 0.0).then_some((s, m, tier.civ_to_overlord, tier.mil_to_overlord))
        })
        .collect()
}
