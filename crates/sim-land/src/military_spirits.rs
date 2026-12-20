//! Draft player military spirit selector. Explicit costs and strict conditions.

use crate::military_spirit_cost::military_spirit_cost_factor;
use crate::{CommandError, LandHost};
use aoww_types::CountryId;
use aoww_world::World;

pub const MILITARY_SPIRIT_SLOTS: [(&str, &str); 9] = [
    ("academy_spirit", "army"),
    ("army_spirit", "army"),
    ("division_command_spirit", "army"),
    ("naval_academy_spirit", "navy"),
    ("navy_spirit", "navy"),
    ("naval_command_spirit", "navy"),
    ("air_force_academy_spirit", "air"),
    ("air_force_spirit", "air"),
    ("air_force_command_spirit", "air"),
];

#[derive(Clone, Debug)]
pub struct MilitarySpiritOption {
    pub id: String,
    pub category: String,
    pub branch: String,
    pub held: bool,
    pub cost_hundredths: Option<i32>,
    pub reason: Option<String>,
}

pub fn spirit_price(base: i64, factor: f64) -> Result<i32, CommandError> {
    if base < 0 || !factor.is_finite() {
        return Err(CommandError::invalid("invalid military spirit price input"));
    }
    let multiplier = 1.0 + factor;
    let amount = (base as f64 * 100.0 * multiplier).round();
    if !amount.is_finite() || multiplier < 0.0 || amount < 0.0 || amount > f64::from(i32::MAX) {
        return Err(CommandError::invalid("military spirit price exceeds supported range"));
    }
    Ok(aoww_types::cast::f64_to_i32(amount))
}

pub fn military_spirit_check(w: &World, host: &dyn LandHost, owner: CountryId, id: &str) -> Result<i32, CommandError> {
    let c = owner.index();
    if w.alive.get(c) != Some(&true) {
        return Err(CommandError::forbidden("country is not alive"));
    }
    let idea = w.st.idea_data.ideas.get(id).ok_or(CommandError::invalid("unknown military spirit"))?;
    let (_, branch) = MILITARY_SPIRIT_SLOTS
        .iter()
        .find(|(slot, _)| *slot == idea.category)
        .ok_or(CommandError::invalid("idea is not in a military spirit slot"))?;
    let category =
        w.st.idea_data.categories.get(&idea.category).ok_or(CommandError::invalid("military spirit category metadata missing"))?;
    if category.ambiguous
        || category.slots.len() != 1
        || category.slots.first() != Some(&idea.category)
        || category.kind.as_deref()
            != Some(match *branch {
                "army" => "army_spirit",
                "navy" => "navy_spirit",
                _ => "air_spirit",
            })
    {
        return Err(CommandError::invalid("military spirit slot/type metadata unsupported"));
    }
    if idea.ledger.as_deref() != Some(*branch) {
        return Err(CommandError::invalid("military spirit branch ledger missing or unsupported"));
    }
    let owned = w.politics.ideas.get(c).ok_or(CommandError::invalid("country idea list unavailable"))?;
    if owned.iter().any(|x| x == id) {
        return Err(CommandError::conflict("military spirit already selected"));
    }
    if owned.iter().filter(|x| w.st.idea_data.ideas.get(x.as_str()).is_some_and(|d| d.category == idea.category)).count() > 1 {
        return Err(CommandError::forbidden("military spirit slot has multiple existing ideas"));
    }
    if idea.spirit_condition_invalid {
        return Err(CommandError::invalid("military spirit condition metadata malformed or duplicated"));
    }
    for (name, condition) in [("visible", &idea.visible), ("allowed", &idea.allowed), ("available", &idea.available)] {
        if let Some(script) = condition {
            match host.trigger(w, script, owner) {
                Some(true) => {}
                Some(false) => return Err(CommandError::forbidden(format!("military spirit {name} condition is false"))),
                None => return Err(CommandError::invalid(format!("military spirit {name} condition is unsupported"))),
            }
        }
    }
    let base = match &idea.cost_source {
        Some(raw) => raw.parse::<i64>().map_err(|_| CommandError::invalid("military spirit idea cost is not an integer"))?,
        None => category.cost.ok_or(CommandError::invalid("military spirit category cost missing"))?,
    };
    let key = match *branch {
        "army" => "army_spirit_category_type_cost_factor",
        "navy" => "navy_spirit_category_type_cost_factor",
        _ => "air_spirit_category_type_cost_factor",
    };
    let factor = military_spirit_cost_factor(w, host, owner, key).map_err(CommandError::invalid)?;
    let xp = match *branch {
        "army" => w.experience.army_experience.get(c),
        "navy" => w.experience.navy_experience.get(c),
        _ => w.air.experience.get(c),
    };
    let price = spirit_price(base, factor)?;
    if xp.copied().ok_or(CommandError::invalid("military spirit experience unavailable"))? < price {
        return Err(CommandError::insufficient(format!(
            "insufficient {branch} experience: need {:.2}, available {:.2}",
            price as f64 / 100.0,
            xp.copied().unwrap_or(0) as f64 / 100.0
        )));
    }
    Ok(price)
}

pub fn military_spirit_options(w: &World, host: &dyn LandHost, owner: CountryId) -> Vec<MilitarySpiritOption> {
    let mut rows = Vec::new();
    for (category, branch) in MILITARY_SPIRIT_SLOTS {
        let mut ideas: Vec<_> = w.st.idea_data.ideas.iter().filter(|(_, d)| d.category == category).collect();
        ideas.sort_by(|(a, x), (b, y)| x.order.cmp(&y.order).then_with(|| a.cmp(b)));
        for (id, idea) in ideas {
            let held = w.politics.ideas.get(owner.index()).is_some_and(|v| v.contains(id));
            if !held && idea.visible.as_ref().is_some_and(|script| host.trigger(w, script, owner) == Some(false)) {
                continue;
            }
            let checked = military_spirit_check(w, host, owner, id);
            rows.push(MilitarySpiritOption {
                id: id.clone(),
                category: category.into(),
                branch: branch.into(),
                held,
                cost_hundredths: checked.as_ref().ok().copied(),
                reason: checked.err().map(|error| error.to_string()),
            });
        }
    }
    rows
}

pub fn set_military_spirit(w: &mut World, host: &dyn LandHost, owner: CountryId, id: &str) -> Result<(), CommandError> {
    let price = military_spirit_check(w, host, owner, id)?;
    let c = owner.index();
    let category = w.st.idea_data.ideas.get(id).ok_or_else(|| CommandError::invalid("unknown military spirit"))?.category.clone();
    let Some(branch) = MILITARY_SPIRIT_SLOTS.iter().find(|(s, _)| *s == category).map(|(_, branch)| *branch) else {
        return Err(CommandError::invalid("invalid military spirit category"));
    };
    let replaced: Vec<_> = w
        .politics
        .ideas
        .get(c)
        .ok_or_else(|| CommandError::invalid("country idea list unavailable"))?
        .iter()
        .filter(|v| w.st.idea_data.ideas.get(v.as_str()).is_some_and(|d| d.category == category))
        .cloned()
        .collect();
    match branch {
        "army" => w.experience.spend_army_experience(c, price),
        "navy" => w.experience.spend_navy_experience(c, price),
        _ => w.air.spend_air_experience(c, price),
    }
    for old in replaced {
        host.revoke_idea(w, owner, &old);
    }
    host.grant_idea(w, owner, id);
    Ok(())
}
