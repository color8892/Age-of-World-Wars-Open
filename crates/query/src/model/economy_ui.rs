//! Production, logistics, research and organization panels.
use crate::view::{Snapshot, economy_ui::*};
use aoww_commands::{Command, EconomyCommand};
use aoww_logistics::equipment_types::EquipmentType;
use aoww_types::CountryId;
use aoww_world::{NONE, World, types::ProductionLine};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy)]
pub struct Rules {
    pub energy_policy: fn(&World, u16) -> Result<serde_json::Value, String>,
    pub host: &'static dyn aoww_sim_economy::EconomyHost,
    pub reason: fn(aoww_sim_economy::EconomyCommandError) -> String,
}

/// Eligible sellers in country-index order, with purchases and sea-route convoy cost.
pub fn trade_offers(snap: &Snapshot, player: u16, selected: usize) -> Vec<TradeOfferView> {
    let unit = snap.res_units.get(selected).copied().unwrap_or(0);
    let conv = snap.res_convoys.get(selected).copied().unwrap_or(0.0);
    let mut bought: HashMap<u16, i32> = HashMap::new();
    for &(seller, res, factories) in &snap.trades {
        if res as usize == selected {
            *bought.entry(seller).or_default() += factories * unit;
        }
    }
    (0..aoww_types::cast::to_u16(snap.trade_offers.len()))
        .filter_map(|c| {
            let offer = snap.trade_offers.get(c as usize).and_then(|row| row.get(selected)).copied()?;
            (c != player && offer >= unit).then(|| {
                let sea = snap.trade_sea.get(c as usize).copied().unwrap_or(false);
                TradeOfferView {
                    seller: c,
                    offer,
                    bought: bought.get(&c).copied().unwrap_or(0),
                    convoys: if sea { conv * unit as f32 } else { 0.0 },
                }
            })
        })
        .collect()
}

pub fn production_choices(rules: Rules, world: &World, owner: u16, category: ProductionCategory) -> Vec<Choice> {
    let mut result: Vec<_> = category
        .equipment()
        .iter()
        .copied()
        .filter(|k| {
            !k.is_missile()
                && (if k.requires_native_land_model() {
                    aoww_sim_economy::equipment_designs::native_land_production_plan(world, rules.host, aoww_types::CountryId(owner), *k)
                        .is_some()
                } else if k.stock_slot().is_some() || *k == EquipmentType::Train {
                    aoww_sim_economy::equipment_designs::selected_anonymous_production_model(
                        world,
                        rules.host,
                        aoww_types::CountryId(owner),
                        *k,
                    )
                    .is_ok()
                } else {
                    true
                })
        })
        .map(Choice::Default)
        .collect();
    if let Some(models) = world.equipment.equipment_designs.get(owner as usize) {
        result.extend(
            models
                .iter()
                .filter(|d| {
                    !d.retired
                        && d.kind
                            .or_else(|| world.st.equipment.kind_of(&d.plan.equipment))
                            .is_some_and(|k| ProductionCategory::for_equipment(k) == category)
                })
                .map(|d| Choice::Model(d.id)),
        );
    }
    result
}

/// Preserve validation order and command order for adding or retooling a line.
pub fn production_selection_commands(
    rules: Rules,
    world: &World,
    owner: u16,
    category: Option<ProductionCategory>,
    target_line: Option<u32>,
    choice: Choice,
) -> Result<Vec<Command>, String> {
    if world.production.production_lines.get(owner as usize).is_none() {
        return Err("ENGINE_PROD_LINE_GONE".into());
    }
    let category = category.ok_or("ENGINE_PROD_PICKER_CLOSED")?;
    if !production_choices(rules, world, owner, category).contains(&choice) {
        return Err("ENGINE_PROD_MODEL_UNAVAILABLE".into());
    }
    let target = target_line
        .map(|id| {
            world
                .production
                .production_lines
                .get(owner as usize)
                .and_then(|ls| ls.iter().find(|l| l.id == id))
                .ok_or("ENGINE_PROD_LINE_GONE")
        })
        .transpose()?;
    Ok(match choice {
        Choice::Model(design_id) => {
            aoww_sim_economy::equipment_designs::design_production_kind(world, rules.host, aoww_types::CountryId(owner), design_id)
                .map_err(rules.reason)?;
            match target {
                Some(l) => {
                    vec![Command::Economy(EconomyCommand::SetProductionDesign { owner: CountryId(owner), line_id: l.id, design_id })]
                }
                None => vec![Command::Economy(EconomyCommand::AddDesignProduction { owner: CountryId(owner), design_id, factories: 1 })],
            }
        }
        Choice::Default(equipment_type) => match target {
            Some(l) if l.equipment_type != equipment_type => {
                vec![Command::Economy(EconomyCommand::SetProductionLine {
                    owner: CountryId(owner),
                    line_id: l.id,
                    equipment_type,
                    factories: l.factories,
                })]
            }
            Some(l) if equipment_type.requires_native_land_model() => {
                vec![Command::Economy(EconomyCommand::SetProductionDesign { owner: CountryId(owner), line_id: l.id, design_id: 0 })]
            }
            Some(l) => vec![
                Command::Economy(EconomyCommand::SetProductionDesign { owner: CountryId(owner), line_id: l.id, design_id: 0 }),
                Command::Economy(EconomyCommand::SetProductionLine {
                    owner: CountryId(owner),
                    line_id: l.id,
                    equipment_type,
                    factories: l.factories,
                }),
            ],
            None => vec![Command::Economy(EconomyCommand::AddProductionLine { owner: CountryId(owner), equipment_type, factories: 1 })],
        },
    })
}

pub fn daily_output(line: &ProductionLine, mult: f32) -> f32 {
    // A snapshot-only caller has no model cost; it must not invent output for
    // native kinds that require a concrete bound design.
    if line.equipment_type.requires_native_land_model() {
        return 0.0;
    }
    daily_output_with_cost(line, mult, line.equipment_type.ic_cost())
}

pub fn daily_output_with_cost(line: &ProductionLine, mult: f32, ic_cost: i64) -> f32 {
    if ic_cost == i64::MAX {
        return 0.0;
    }
    line.factories as f32 * aoww_sim_economy::factory_capacity::EQUIPMENT_PER_FACTORY_DAY as f32 * mult * line.efficiency as f32
        / 1000.0
        / ic_cost.max(1) as f32
}

pub fn production_summary(snap: &Snapshot, player: u16) -> ProductionSummary {
    let p = player as usize;
    let lines = snap.production_lines.get(p).map_or(&[][..], |l| &l[..]);
    let mult = snap.output_mult.get(p).copied().unwrap_or(1.0);
    ProductionSummary {
        military: snap.factories.get(p).map_or(0, |f| f.1).max(0),
        used: lines.iter().map(|l| l.factories).sum(),
        category_factories: [ProductionCategory::Infantry, ProductionCategory::Armor, ProductionCategory::Air]
            .map(|c| lines.iter().filter(|l| c.equipment().contains(&l.equipment_type)).map(|l| l.factories).sum()),
        output_ic: lines
            .iter()
            .map(|l| {
                l.factories as f32 * aoww_sim_economy::factory_capacity::EQUIPMENT_PER_FACTORY_DAY as f32 * mult * l.efficiency as f32
                    / 1000.0
                    / 100.0
            })
            .sum(),
        efficiency_cap: lines.iter().map(|l| l.efficiency).max().unwrap_or(0),
    }
}

/// Snapshot lines and totals intentionally retain the existing daily snapshot timing;
/// model availability, costs and named inventory are read from the live world.
pub fn production_panel(
    rules: Rules,
    world: &World,
    snap: &Snapshot,
    owner: u16,
    category: Option<ProductionCategory>,
    target_line: Option<u32>,
) -> ProductionPanel {
    let p = owner as usize;
    let mult = snap.output_mult.get(p).copied().unwrap_or(1.0);
    let lines = snap
        .production_lines
        .get(p)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let model = aoww_sim_economy::equipment_designs::equipment_design(world, aoww_types::CountryId(owner), line.design_id);
            let (cost, _) = aoww_sim_economy::equipment_designs::line_profile(world, rules.host, p, line);
            let ready = aoww_sim_economy::equipment_designs::production_line_technology_ready(
                world,
                rules.host,
                aoww_types::CountryId(owner),
                line,
            );
            let stock = match line.equipment_type.stock_slot() {
                Some(slot) => snap.stockpiles.get(p).and_then(|s| s.get(slot)).copied().unwrap_or(0),
                None if line.equipment_type == EquipmentType::Train => snap.train_stockpiles.get(p).copied().unwrap_or(0),
                None if line.equipment_type == EquipmentType::Fighter => snap.fighters.get(p).copied().unwrap_or(0) as i64,
                None if line.equipment_type == EquipmentType::Bomber => world.pools.bombers.get(p).copied().unwrap_or(0) as i64,
                None if line.equipment_type == EquipmentType::Scout => world.pools.scouts.get(p).copied().unwrap_or(0) as i64,
                None if line.equipment_type == EquipmentType::Transport => world.pools.transports.get(p).copied().unwrap_or(0) as i64,
                None => snap.cas.get(p).copied().unwrap_or(0) as i64,
            };
            let named = line.design_id != 0 && line.equipment_type.stock_slot().is_some();
            ProductionRow {
                id: line.id,
                priority: i + 1,
                equipment_type: line.equipment_type,
                factories: line.factories,
                efficiency: line.efficiency,
                model_name: model.map(|d| d.name.clone()),
                daily_output: if ready { daily_output_with_cost(line, mult, cost) } else { 0.0 },
                stock: if named {
                    world.equipment.named_inventory.stock.get(p).and_then(|s| s.0.get(&line.design_id)).copied().unwrap_or(0)
                } else {
                    stock
                },
                train_need: (!named && line.equipment_type == EquipmentType::Train).then(|| snap.train_need.get(p).copied().unwrap_or(0.0)),
                convertible: model.is_some_and(|d| d.kind == Some(EquipmentType::Tanks)),
                conversion_source: world
                    .equipment
                    .equipment_conversions
                    .iter()
                    .find(|x| x.owner == owner && x.line == line.id)
                    .and_then(|x| aoww_sim_economy::equipment_inventory::equipment_design_any(world, x.source))
                    .map(|d| d.name.clone()),
            }
        })
        .collect();
    let target = target_line.and_then(|id| world.production.production_lines.get(p)?.iter().find(|l| l.id == id));
    let picker = category
        .map(|c| {
            production_choices(rules, world, owner, c)
                .into_iter()
                .filter_map(|choice| match choice {
                    Choice::Default(kind) => Some(ProductionOption {
                        choice,
                        model: None,
                        error: None,
                        cost: aoww_sim_economy::equipment_designs::native_land_production_cost(
                            world,
                            rules.host,
                            aoww_types::CountryId(owner),
                            kind,
                        )
                        .unwrap_or_else(|| kind.ic_cost()),
                        selected: target.is_some_and(|l| l.design_id == 0 && l.equipment_type == kind),
                    }),
                    Choice::Model(id) => {
                        let d = aoww_sim_economy::equipment_designs::equipment_design(world, aoww_types::CountryId(owner), id)?;
                        Some(ProductionOption {
                            choice,
                            model: Some(ProductionModel {
                                id: d.id,
                                name: d.name.clone(),
                                version: d.version,
                                equipment: d.plan.equipment.clone(),
                            }),
                            error: (aoww_sim_economy::equipment_designs::design_production_kind(
                                world,
                                rules.host,
                                aoww_types::CountryId(owner),
                                id,
                            )
                            .err())
                            .map(rules.reason),
                            cost: d.effective_ic_cost(),
                            selected: target.is_some_and(|l| l.design_id == id),
                        })
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let conversion_options = target.map(|line| production_conversion_options(rules, world, owner, line.id)).unwrap_or_default();
    ProductionPanel {
        air_designer_available: aoww_sim_naval_air::aircraft_designs::aircraft_catalog(world).is_some(),
        energy_policy: (rules.energy_policy)(world, owner),
        lines,
        picker,
        conversion_options,
        conversion_line: target.map(|l| l.id),
        revision: world.session.player_command_journal.revision,
    }
}

pub fn production_conversion_options(rules: Rules, world: &World, owner: u16, line: u32) -> Vec<ConversionOption> {
    let p = owner as usize;
    if world.production.production_lines.get(p).is_none_or(|lines| !lines.iter().any(|l| l.id == line)) {
        return Vec::new();
    }
    world
        .equipment
        .equipment_designs
        .iter()
        .flatten()
        .filter_map(|d| {
            d.kind?;
            let (stock, captured) =
                aoww_sim_economy::equipment_conversion::conversion_source_pools(world, aoww_types::CountryId(owner), d.id);
            let selected = world.equipment.equipment_conversions.iter().any(|x| x.owner == owner && x.line == line && x.source == d.id);
            if aoww_sim_economy::equipment_designs::equipment_design(world, aoww_types::CountryId(owner), d.id).is_none()
                && stock == 0
                && captured == 0
                && !selected
            {
                return None;
            }
            let (ic_cost, resources) =
                aoww_sim_economy::equipment_conversion::equipment_conversion_preview(world, rules.host, CountryId(owner), line, Some(d.id))
                    .ok()??;
            Some(ConversionOption { source: d.id, name: d.name.clone(), stock, captured, ic_cost, resources, selected })
        })
        .collect()
}

/// Count unmet player demand and locate the lowest coverage, then largest deficit.
pub fn supply_shortage(snap: &Snapshot, player: u16) -> (usize, Option<u32>) {
    let mut count = 0;
    let mut worst: Option<(u16, i32, u32)> = None;
    for (p, (&owner, &demand)) in snap.controller.iter().zip(&snap.supply_demand).enumerate() {
        if owner != player || demand <= 0 {
            continue;
        }
        let supply = snap.supply.get(p).copied().unwrap_or(0);
        let ratio = snap.supply_ratio.get(p).copied().unwrap_or(1000).min(1000);
        let deficit = (demand - supply).max(0);
        if deficit == 0 && ratio >= 1000 {
            continue;
        }
        count += 1;
        let candidate = (ratio, deficit, aoww_types::cast::to_u32(p));
        if worst.is_none_or(|current| {
            (candidate.0, std::cmp::Reverse(candidate.1), candidate.2) < (current.0, std::cmp::Reverse(current.1), current.2)
        }) {
            worst = Some(candidate);
        }
    }
    (count, worst.map(|(_, _, province)| province))
}

pub fn logistics_equipment(snap: &Snapshot, player: u16, slot: usize, kind: EquipmentType) -> LogisticsEquipment {
    let p = player as usize;
    let mult = snap.output_mult.get(p).copied().unwrap_or(1.0);
    let lines = snap.production_lines.get(p).map(Vec::as_slice).unwrap_or(&[]);
    let stock = snap.stockpiles.get(p).and_then(|s| s.get(slot)).copied().unwrap_or(0);
    let need = snap.equipment_need.get(slot).copied().unwrap_or(0);
    LogisticsEquipment {
        produced_weekly: snap
            .land_production_weekly
            .get(p)
            .and_then(|row| row.get(slot))
            .copied()
            .unwrap_or_else(|| lines.iter().filter(|l| l.equipment_type == kind).map(|l| daily_output(l, mult) as f64).sum::<f64>() * 7.0),
        need,
        stock,
        field: snap.equipment_need_field.get(slot).copied().unwrap_or(0),
        training: snap.equipment_need_training.get(slot).copied().unwrap_or(0),
        deficit: (aoww_types::cast::f64_to_i64(need as f64) - aoww_types::cast::f64_to_i64(stock as f64)).max(0),
    }
}

/// Read-only snapshot projection. A known native line uses its frozen actual cost;
/// a category-only native line remains unknown and contributes no guessed output.
pub fn land_production_weekly(rules: Rules, world: &World) -> Vec<[f64; aoww_world::KINDS]> {
    world
        .production
        .production_lines
        .iter()
        .enumerate()
        .map(|(owner, lines)| {
            let mut quantities = [0.0; aoww_world::KINDS];
            let mods = world.countries.country_mods.get(owner);
            let mult = 1.0
                + world.research.tech_factory_output.get(owner).copied().unwrap_or(0.0)
                + mods.map_or(0.0, |m| m.factory_output + m.factory_powered_output);
            for line in lines {
                let Some(slot) = line.equipment_type.stock_slot() else {
                    continue;
                };
                if !aoww_sim_economy::equipment_designs::production_line_technology_ready(
                    world,
                    rules.host,
                    aoww_types::CountryId(aoww_types::cast::to_u16(owner)),
                    line,
                ) {
                    continue;
                }
                let cost = aoww_sim_economy::equipment_designs::line_profile(world, rules.host, owner, line).0;
                if let Some(q) = quantities.get_mut(slot) {
                    *q += daily_output_with_cost(line, mult, cost) as f64 * 7.0;
                }
            }
            quantities
        })
        .collect()
}

pub fn template_training_requirements(
    t: &aoww_world::state::division_template::DivisionTemplate,
    units: &aoww_data::units_data::UnitData,
) -> (i64, u16) {
    (t.manpower_cost_from(units), t.training_days(units))
}

pub fn research_eligibility(snap: &Snapshot, player: u16, t: u16) -> aoww_sim_politics::research_eligibility::ResearchEligibility {
    if snap.research_player == Some(player) {
        snap.research_eligibility
            .get(t as usize)
            .copied()
            .unwrap_or(aoww_sim_politics::research_eligibility::ResearchEligibility::AllowUnknown)
    } else {
        aoww_sim_politics::research_eligibility::ResearchEligibility::AllowUnknown
    }
}

/// The snapshot's researched/in-progress state takes precedence over eligibility.
pub fn research_state(snap: &Snapshot, player: u16, t: u16) -> ResearchState {
    let p = player as usize;
    let researched = snap.researched.get(p).map_or(&[][..], |r| &r[..]);
    if researched.get(t as usize).copied().unwrap_or(false) {
        ResearchState::Researched
    } else if snap.current_research.get(p).is_some_and(|c| c.iter().flatten().any(|&(x, _, _)| x == t)) {
        ResearchState::Researching
    } else if research_eligibility(snap, player, t) == aoww_sim_politics::research_eligibility::ResearchEligibility::Allowed {
        ResearchState::Available
    } else {
        ResearchState::Unavailable
    }
}

pub fn research_status(snap: &Snapshot, player: u16, t: u16) -> ResearchStatus {
    let eligibility = research_eligibility(snap, player, t);
    let allowed = eligibility == aoww_sim_politics::research_eligibility::ResearchEligibility::Allowed;
    ResearchStatus {
        state: research_state(snap, player, t),
        eligibility,
        preview_days: if allowed { snap.research_preview_days.get(t as usize).copied().flatten() } else { None },
        bonus_hint: if allowed { snap.research_bonus_desc.get(t as usize).cloned().flatten() } else { None },
    }
}

pub fn production_line_equipment(snap: &Snapshot, owner: u16, id: u32) -> Option<EquipmentType> {
    snap.production_lines.get(owner as usize)?.iter().find(|l| l.id == id).map(|l| l.equipment_type)
}

/// The requested adjustment uses the displayed snapshot line; the live factory pool bounds it.
pub fn production_factory_adjustment(
    rules: Rules,
    w: &World,
    snap: &Snapshot,
    owner: u16,
    id: u32,
    delta: i32,
) -> Option<ProductionFactoryAdjustment> {
    let line = snap.production_lines.get(owner as usize)?.iter().find(|l| l.id == id)?;
    let requested = line.factories.saturating_add_signed(delta);
    Some(ProductionFactoryAdjustment {
        equipment_type: line.equipment_type,
        factories: aoww_sim_economy::factory_capacity::bounded_production_factories(w, rules.host, CountryId(owner), Some(id), requested),
        requested,
        previous: line.factories,
    })
}

/// The country's military industrial organizations: the enabled ones and those with progress.
pub fn mio_rows(rules: Rules, w: &World, country: u16) -> Vec<MioRowView> {
    w.production
        .mio
        .mios
        .iter()
        .enumerate()
        .filter(|(_, i)| i.country == country)
        .filter_map(|(m, i)| {
            let m = aoww_types::cast::to_u32(m);
            let d = aoww_sim_economy::mio::mio_def(w, m)?;
            let enabled = aoww_sim_economy::mio::mio_enabled(w, rules.host, m);
            (enabled || i.size > 0 || !i.lines.is_empty()).then(|| MioRowView {
                token: d.token.clone(),
                size: i.size,
                funds: i.funds as f64 / 100.0,
                size_up_cost: aoww_sim_economy::mio::mio_size_up_cost(w, m) as f64 / 100.0,
                points: i.points,
                traits: i.traits.iter().filter_map(|&t| d.traits.get(t as usize).map(|t| t.token.clone())).collect(),
                lines: i.lines.clone(),
                enabled,
            })
        })
        .collect()
}

/// Only the player's owned, visible/progressed organizations; stable tokens identify actions.
pub fn mio_organizations(rules: Rules, w: &World, owner: u16) -> Vec<MioOrganizationView> {
    mio_rows(rules, w, owner)
        .into_iter()
        .filter_map(|summary| {
            let m = aoww_sim_economy::mio::mio_of(w, aoww_types::CountryId(owner), &summary.token)?;
            let i = w.production.mio.mios.get(m as usize)?;
            Some(MioOrganizationView {
                name: aoww_sim_economy::mio::mio_def(w, m)?.name.clone().unwrap_or_else(|| summary.token.clone()),
                policy: i.policy.and_then(|p| w.st.mio.policies.get(p as usize).map(|p| p.token.clone())),
                tasks: aoww_sim_economy::mio::mio_tasks(w, m),
                task_capacity: aoww_sim_economy::mio::mio_task_capacity(w, m),
                task_capacity_enabled: w.st.defines.mio_enable_task_capacity,
                summary,
            })
        })
        .collect()
}

fn managed_mio(rules: Rules, w: &World, owner: u16, token: &str) -> Result<u32, String> {
    mio_rows(rules, w, owner).iter().find(|r| r.token == token).ok_or("ENGINE_MIO_UNAVAILABLE")?;
    aoww_sim_economy::mio::mio_of(w, aoww_types::CountryId(owner), token).ok_or_else(|| "ENGINE_MIO_UNAVAILABLE".into())
}

fn trait_blocker(rules: Rules, w: &World, owner: u16, m: u32, t: usize) -> Option<String> {
    let i = w.production.mio.mios.get(m as usize)?;
    let d = aoww_sim_economy::mio::mio_def(w, m)?;
    let tr = d.traits.get(t)?;
    let unlocked = |token: &String| d.trait_index(token).is_some_and(|k| i.traits.contains(&aoww_types::cast::to_u16(k)));
    let key = if w.alive.get(owner as usize) != Some(&true) || !aoww_sim_economy::mio::mio_enabled(w, rules.host, m) {
        "ENGINE_MIO_UNAVAILABLE"
    } else if i.traits.contains(&aoww_types::cast::to_u16(t)) {
        "ENGINE_MIO_UNLOCKED"
    } else if i.points == 0 {
        "ENGINE_MIO_POINTS"
    } else if tr.parents.iter().filter(|p| unlocked(p)).count() < tr.parents_needed as usize {
        "ENGINE_MIO_PARENTS"
    } else if tr.mutually_exclusive.iter().any(unlocked) {
        "ENGINE_MIO_EXCLUSIVE"
    } else if !aoww_sim_economy::mio::mio_trait_open(w, rules.host, m, t, false) {
        "ENGINE_MIO_REQUIREMENTS"
    } else {
        return None;
    };
    Some(key.into())
}

pub fn mio_traits(rules: Rules, w: &World, owner: u16, token: &str) -> Result<Vec<MioTraitView>, String> {
    let m = managed_mio(rules, w, owner, token)?;
    let i = w.production.mio.mios.get(m as usize).ok_or_else(|| "missing MIO instance".to_owned())?;
    let def = aoww_sim_economy::mio::mio_def(w, m).ok_or_else(|| "missing MIO definition".to_owned())?;
    Ok(def
        .traits
        .iter()
        .enumerate()
        .filter(|(t, tr)| {
            i.traits.contains(&aoww_types::cast::to_u16(*t))
                || tr.visible.as_ref().is_none_or(|s| rules.host.mio_trigger(w, s, m) == Some(true))
        })
        .map(|(t, tr)| {
            let blocked = trait_blocker(rules, w, owner, m, t);
            MioTraitView {
                token: tr.token.clone(),
                name: tr.name.clone().unwrap_or_else(|| tr.token.clone()),
                parents: tr.parents.clone(),
                parents_needed: tr.parents_needed,
                mutually_exclusive: tr.mutually_exclusive.clone(),
                unlocked: i.traits.contains(&aoww_types::cast::to_u16(t)),
                available: blocked.is_none(),
                blocked,
                equipment_bonus: tr.equipment_bonus.clone(),
                production_bonus: tr.production_bonus.clone(),
                organization_modifier: tr.organization_modifier.clone(),
            }
        })
        .collect())
}

pub fn mio_policies(rules: Rules, w: &World, owner: u16, token: &str) -> Result<Vec<MioPolicyView>, String> {
    let m = managed_mio(rules, w, owner, token)?;
    let i = w.production.mio.mios.get(m as usize).ok_or_else(|| "missing MIO instance".to_owned())?;
    let choices = std::iter::once(None).chain(
        w.st.mio
            .policies
            .iter()
            .enumerate()
            .filter(|(p, d)| {
                i.policy == Some(aoww_types::cast::to_u16(*p))
                    || (i.policy_allowed.contains(&aoww_types::cast::to_u16(*p))
                        && d.visible.as_ref().is_none_or(|s| rules.host.mio_trigger(w, s, m) == Some(true)))
            })
            .map(|(p, _)| Some(aoww_types::cast::to_u16(p))),
    );
    Ok(choices
        .map(|p| {
            let selected = i.policy == p;
            let terms = aoww_sim_economy::mio::mio_policy_terms(w, m, p);
            let blocked = if selected {
                Some("ENGINE_MIO_CURRENT".into())
            } else {
                aoww_sim_economy::mio::preview_mio_policy(w, rules.host, aoww_types::CountryId(owner), m, p).err().map(str::to_owned)
            };
            let def = p.and_then(|p| w.st.mio.policies.get(p as usize));
            MioPolicyView {
                token: def.map(|d| d.token.clone()),
                name: def.map(|d| d.name.clone().unwrap_or_else(|| d.token.clone())).unwrap_or_else(|| "ENGINE_MIO_REMOVE".into()),
                selected,
                cost_hundredths: terms.map(|v| v.0),
                cooldown_remaining_days: terms.map(|v| v.1),
                available: blocked.is_none(),
                blocked,
                equipment_bonus: def.map(|d| d.equipment_bonus.clone()).unwrap_or_default(),
                production_bonus: def.map(|d| d.production_bonus.clone()).unwrap_or_default(),
                organization_modifier: def.map(|d| d.organization_modifier.clone()).unwrap_or_default(),
            }
        })
        .collect())
}

pub fn mio_trait_command(rules: Rules, w: &World, owner: u16, organization: &str, trait_token: &str) -> Result<Command, String> {
    let m = managed_mio(rules, w, owner, organization)?;
    let t = aoww_sim_economy::mio::mio_def(w, m).and_then(|d| d.trait_index(trait_token)).ok_or("ENGINE_MIO_UNAVAILABLE")?;
    if let Some(reason) = trait_blocker(rules, w, owner, m, t) {
        return Err(reason);
    }
    Ok(Command::Economy(EconomyCommand::UnlockMioTrait {
        owner: CountryId(owner),
        organization: organization.into(),
        trait_token: trait_token.into(),
    }))
}

pub fn mio_policy_command(rules: Rules, w: &World, owner: u16, organization: &str, policy: Option<&str>) -> Result<Command, String> {
    let m = managed_mio(rules, w, owner, organization)?;
    let policy = policy.map(|p| w.st.mio.policy_by_token.get(p).copied().ok_or("ENGINE_MIO_UNAVAILABLE")).transpose()?;
    aoww_sim_economy::mio::preview_mio_policy(w, rules.host, aoww_types::CountryId(owner), m, policy).map_err(str::to_owned)?;
    if w.production.mio.mios.get(m as usize).is_some_and(|mio| mio.policy == policy) {
        return Err("ENGINE_MIO_CURRENT".into());
    }
    Ok(Command::Economy(EconomyCommand::AttachMioPolicy { owner: CountryId(owner), mio: m, policy }))
}

pub fn mio_panel(rules: Rules, w: &World, owner: u16, requested: Option<&str>) -> MioManagementPanel {
    let organizations = mio_organizations(rules, w, owner);
    let selected = requested
        .filter(|t| organizations.iter().any(|r| r.summary.token == *t))
        .map(str::to_owned)
        .or_else(|| organizations.first().map(|r| r.summary.token.clone()));
    let traits = selected.as_deref().and_then(|t| mio_traits(rules, w, owner, t).ok()).unwrap_or_default();
    let policies = selected.as_deref().and_then(|t| mio_policies(rules, w, owner, t).ok()).unwrap_or_default();
    MioManagementPanel {
        country: owner,
        revision: w.session.player_command_journal.revision,
        organizations,
        selected,
        traits,
        policies,
        assignment_line: None,
        assignments: Vec::new(),
    }
}

pub fn mio_line_panel(rules: Rules, w: &World, owner: u16, requested: Option<&str>, line: Option<u32>) -> MioManagementPanel {
    let mut p = mio_panel(rules, w, owner, requested);
    if let Some(line) = line {
        p.assignment_line = Some(line);
        let assigned = w
            .production
            .mio
            .mios
            .iter()
            .find(|i| i.country == owner && i.lines.contains(&line))
            .and_then(|i| w.st.mio.organizations.get(i.org as usize))
            .map(|d| d.token.clone());
        p.assignments.push(MioAssignmentView {
            organization: None,
            name: "ENGINE_MIO_NONE".into(),
            selected: assigned.is_none(),
            blocked: aoww_sim_economy::mio::can_assign_mio(w, rules.host, aoww_types::CountryId(owner), line, None).err(),
        });
        for row in &p.organizations {
            let token = &row.summary.token;
            let blocked = aoww_sim_economy::mio::mio_of(w, aoww_types::CountryId(owner), token)
                .ok_or_else(|| "Organization unavailable".to_string())
                .and_then(|m| aoww_sim_economy::mio::can_assign_mio(w, rules.host, aoww_types::CountryId(owner), line, Some(m)))
                .err();
            p.assignments.push(MioAssignmentView {
                organization: Some(token.clone()),
                name: row.name.clone(),
                selected: assigned.as_ref() == Some(token),
                blocked,
            });
        }
    }
    p
}

pub fn state_details(
    rules: Rules,
    intel: &dyn aoww_sim_intel::IntelHost,
    vp: fn(&World, usize) -> i32,
    world: &World,
    snap: &Snapshot,
    player: u16,
    p: u32,
) -> Option<StateDetails> {
    let province = world.st.map.defs.get(p as usize)?;
    if !world.st.is_land(p as usize) {
        return None;
    }
    let state = world.st.states.iter().position(|s| s.provinces.contains(&p))?;
    let st = world.st.states.get(state)?;
    let mut held = BTreeMap::<u16, usize>::new();
    for &q in &st.provinces {
        if world.st.is_land(q as usize) {
            *held.entry(snap.controller.get(q as usize).copied().unwrap_or(NONE)).or_default() += 1;
        }
    }
    let mut controllers: Vec<_> = held.into_iter().collect();
    controllers.sort_by_key(|&(c, count)| (std::cmp::Reverse(count), c));
    let owner = world.state_owner.get(state).copied().unwrap_or(aoww_types::CountryId(NONE));
    let capital_controller = snap.controller.get(st.capital as usize).copied().unwrap_or(NONE);
    let held = world.alive.get(player as usize) == Some(&true) && capital_controller == player;
    Some(StateDetails {
        state,
        id: st.id,
        province: p,
        province_count: controllers.iter().map(|&(_, n)| n).sum(),
        owner: owner.raw(),
        capital_controller,
        province_controller: snap.controller.get(p as usize).copied().unwrap_or(NONE),
        controllers,
        cores: world.state_grid.state_cores.get(state).cloned().unwrap_or_default(),
        claims: world.state_grid.state_claims.get(state).cloned().unwrap_or_default(),
        terrain: province.terrain.clone(),
        province_vp: vp(world, p as usize),
        manpower: held.then_some(st.manpower),
        victory_points: st.provinces.iter().map(|&q| vp(world, q as usize)).max().unwrap_or(0),
        compliance: if held && capital_controller != owner { snap.state_compliance.get(state).copied().map(|c| c / 100) } else { None },
        factories: [
            world.buildings.state_civ.get(state).copied().unwrap_or(0),
            world.buildings.state_mil.get(state).copied().unwrap_or(0),
            world.buildings.state_dock.get(state).copied().unwrap_or(0),
        ]
        .map(|n| {
            aoww_sim_intel::intel_visibility::state_intel_count(
                intel,
                world,
                player,
                capital_controller,
                state,
                aoww_intel::visibility_rules::IntelCountKind::Production,
                aoww_types::cast::to_u64(n.max(0)),
            )
        }),
        // No source-backed threshold for foreign state deposits/population was
        // found; retain None instead of treating an empty list as known absence.
        deposits: held.then(|| {
            aoww_sim_economy::resource_effects::state_resource_deposits(world, rules.host, state)
                .iter()
                .enumerate()
                .filter(|&(_, &amount)| amount > 0)
                .map(|(i, &amount)| (i, amount))
                .collect()
        }),
    })
}

#[cfg(test)]
#[path = "economy_ui_tests.rs"]
mod tests;
