//! Settle actual hourly land combat provenance into deterministic war contribution.
use crate::exile::{exile_host, exile_war_score_legitimacy};
use crate::peace::{self, record_war_contribution};
use aoww_world::{FULL, World, template_of};

pub fn settle_peace_combat_credit(w: &mut World, mut credits: Vec<peace::PeaceCombatCredit>, losses: &[i32]) {
    credits.sort_by(|a, b| {
        (a.victim, a.attacker, a.defender)
            .cmp(&(b.victim, b.attacker, b.defender))
            .then_with(|| a.hp.total_cmp(&b.hp))
            .then_with(|| a.strength_fraction.total_cmp(&b.strength_fraction))
    });
    let mut fractions = vec![0.0f64; w.divisions.len()];
    for credit in &credits {
        if let Some(total) = fractions.get_mut(credit.victim as usize) {
            *total += credit.strength_fraction;
        }
    }
    // War score a government in exile earns today, turned into legitimacy once at the end.
    let mut exile_score = std::collections::BTreeMap::<u16, f64>::new();
    // A division's full manpower, worked out once per victim: recording contribution changes
    // neither templates nor divisions, and a victim usually has many credits.
    let mut manpower_of = vec![None::<i64>; w.divisions.len()];
    for credit in credits {
        let i = credit.victim as usize;
        let Some(division) = w.divisions.get(i) else {
            continue;
        };
        let total = fractions.get(i).copied().unwrap_or(0.0);
        let actual = losses.get(i).copied().unwrap_or(0).max(0) as f64 / FULL as f64;
        if total <= 0.0 || actual <= 0.0 {
            continue;
        }
        // Whole strength losses cap overkill and share casualties among actual opponents.
        let scale = (actual / total).min(1.0);
        let full_manpower = || template_of(&w.training_state.templates, division).map_or(10_000, |t| t.manpower_cost_from(&w.st.unit_data));
        let manpower = match manpower_of.get_mut(i) {
            Some(slot) => *slot.get_or_insert_with(full_manpower),
            None => full_manpower(),
        };
        let damage =
            record_war_contribution(w, credit.attacker, credit.defender, peace::WarContributionKind::LandDamage, credit.hp * scale);
        let casualties = record_war_contribution(
            w,
            credit.defender,
            credit.attacker,
            peace::WarContributionKind::Casualties,
            manpower as f64 * credit.strength_fraction * scale,
        );
        for (actor, score) in [(credit.attacker, damage), (credit.defender, casualties)] {
            if score > 0. && exile_host(w, actor).is_some() {
                *exile_score.entry(actor).or_default() += score;
            }
        }
    }
    for (exile, score) in exile_score {
        exile_war_score_legitimacy(w, exile, score);
    }
}
