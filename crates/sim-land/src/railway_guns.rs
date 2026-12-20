//! Railway guns (engine rule, docs/land.md#railway-guns): a railway gun division is a template of
//! `railway_gun` / `super_heavy_railway_gun` sub-units. It fights like any division through the
//! ordinary land battle model, with the numbers below, and moves only along railways.
use crate::LandHost;
use aoww_data::units_data::UnitData;
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::division_template::DivisionTemplate;
use aoww_world::types::DivisionKind;

/// Hours a railway gun needs after each move before it can fire.
pub const RAILWAY_GUN_SETUP_HOURS: u32 = 24;
/// The AI's railway guns: it wants one per `RAILWAY_GUN_AI_DIVISIONS_PER_GUN` divisions once it has
/// `RAILWAY_GUN_AI_MIN_DIVISIONS`, at most `RAILWAY_GUN_AI_MAX`, and only while at war.
pub const RAILWAY_GUN_AI_MIN_DIVISIONS: usize = 20;
pub const RAILWAY_GUN_AI_DIVISIONS_PER_GUN: usize = 50;
pub const RAILWAY_GUN_AI_MAX: usize = 5;
/// Days between the AI's railway gun reviews.
pub const RAILWAY_GUN_AI_DAYS: u32 = 7;

/// What being shelled does to the defence of every division on the shelled side: its defence drops by
/// this share, and its dug-in bonus counts for only `1 - RAILWAY_GUN_SHELL_ENTRENCH` of itself.
pub const RAILWAY_GUN_SHELL_DEFENSE: f32 = 0.10;
pub const RAILWAY_GUN_SHELL_ENTRENCH: f32 = 0.5;

fn ai_gun_draft(units: &UnitData) -> Option<DivisionTemplate> {
    let mut draft = DivisionTemplate { name: "AI Railway Gun".into(), ..Default::default() };
    draft.set_layout_cells(&[(0, 0, "railway_gun")], units).ok()?;
    Some(draft)
}

/// Engine rule: an AI country at war with enough divisions keeps one production line of railway guns
/// (once its research unlocks a model; the normal command picks it) and recruits a gun through the
/// normal template and recruitment commands whenever a finished gun is in stock. A player's country
/// is left alone.
pub fn ai_railway_guns(w: &mut World, host: &dyn LandHost) {
    if !w.day.is_multiple_of(RAILWAY_GUN_AI_DAYS) {
        return;
    }
    let Some(slot) = EquipmentType::RailwayGun.kit_slot() else { return };
    for owner in 0..aoww_types::cast::to_u16(w.st.n_countries) {
        let c = owner as usize;
        if host.player_managed(w, CountryId(owner)) || !w.alive.get(c).copied().unwrap_or(false) || !w.wars.any(owner) {
            continue;
        }
        let divisions = w.divisions.iter().filter(|d| d.owner == owner && d.kind != DivisionKind::RailwayGun).count();
        if divisions < RAILWAY_GUN_AI_MIN_DIVISIONS {
            continue;
        }
        let want = (divisions / RAILWAY_GUN_AI_DIVISIONS_PER_GUN).clamp(1, RAILWAY_GUN_AI_MAX);
        let fielded = w.divisions.iter().filter(|d| d.owner == owner && d.kind == DivisionKind::RailwayGun).count();
        let training = w.training_state.training.get(c).map_or(0, |q| {
            q.iter()
                .filter(|t| {
                    w.training_state.templates.get(c).and_then(|ts| ts.get(t.template_id as usize)).is_some_and(|t| t.railway_guns() > 0)
                })
                .count()
        });
        if fielded + training >= want {
            continue;
        }
        if !w.production.production_lines.get(c).is_some_and(|lines| lines.iter().any(|l| l.equipment_type == EquipmentType::RailwayGun)) {
            // Fails quietly while no model is unlocked or no factory is free.
            host.add_railway_gun_production_line(w, CountryId(owner));
        }
        let existing = w.training_state.templates.get(c).and_then(|ts| ts.iter().position(|t| t.railway_guns() > 0));
        let in_stock = match existing {
            Some(index) => host.template_equipment_available(w, c, aoww_types::cast::to_u8(index), slot, false) >= 1,
            None => {
                let Some(draft) = ai_gun_draft(&w.st.unit_data) else { continue };
                host.railway_gun_draft_available(w, c, &draft, slot)
            }
        };
        if !in_stock {
            continue;
        }
        let index = match existing {
            Some(index) => index,
            None => {
                let Some(draft) = ai_gun_draft(&w.st.unit_data) else { continue };
                let previous = w.training_state.templates.get(c).map_or(0, Vec::len);
                if host.create_division_template(w, CountryId(owner), draft).is_err()
                    || w.training_state.templates.get(c).map_or(0, Vec::len) != previous + 1
                {
                    continue;
                }
                previous
            }
        };
        let manual = w.training_state.recruit_manual.get(c).copied().unwrap_or(false);
        host.recruit_division(w, CountryId(owner), aoww_types::cast::to_u8(index), 1);
        w.training_state.set_recruit_manual(c, manual);
    }
}

pub fn apply_bombardment(bt: &crate::combat::BattleView, att: &mut crate::combat::side::Side, def: &mut crate::combat::side::Side) {
    let is_gun = |i: usize| bt.divisions.get(i).is_some_and(|d| d.kind == DivisionKind::RailwayGun);
    let (att_guns, def_guns) = (att.front.iter().any(|f| is_gun(f.0)), def.front.iter().any(|f| is_gun(f.0)));
    if !att_guns && !def_guns {
        return;
    }
    for side in [&mut *att, &mut *def] {
        for f in side.front.iter_mut().filter(|f| is_gun(f.0)) {
            let factor = bt
                .divisions
                .get(f.0)
                .and_then(|d| bt.extras.country_mods.get(d.owner.index()))
                .map_or(0.0, |m| m.railway_gun_bombardment_factor);
            let k = (1.0 + factor).max(0.0);
            f.1.soft_attack *= k;
            f.1.hard_attack *= k;
        }
    }
    for (side, shelled) in [(att, def_guns), (def, att_guns)] {
        if !shelled {
            continue;
        }
        for f in side.front.iter_mut() {
            let Some(d) = bt.divisions.get(f.0) else {
                continue;
            };
            let reach = (1.0 + bt.extras.ability(d).entrenchment).max(0.0);
            let dug = |share: f32| 1.0 + d.entrenchment as f32 * share * reach / 100.0;
            f.3 *= (1.0 - RAILWAY_GUN_SHELL_DEFENSE) * dug(1.0 - RAILWAY_GUN_SHELL_ENTRENCH) / dug(1.0);
        }
    }
}
