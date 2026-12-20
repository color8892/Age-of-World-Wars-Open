//! Raid eligibility and player projections shared by graphical and JSON clients.
use crate::view::raids::*;
use aoww_commands::Command;
use aoww_sim_intel::raids::RaidContext;
use aoww_types::CountryId;
use aoww_world::World;
use aoww_world::state::raids::RaidUnit;

fn travel(t: aoww_world::state::raids::RaidTravel) -> RaidTravelView {
    RaidTravelView { distance_km: t.distance_km, range_km: t.range_km, speed_kmh: t.speed_kmh, hours: t.hours }
}
fn route(bindings: &crate::Bindings, w: &World, r: &aoww_world::state::raids::RaidRoute, actor: u16, victim: u16) -> RaidRouteView {
    RaidRouteView {
        mode: if r.mode == aoww_world::state::raids::RaidRoute::BALLISTIC {
            "ballistic"
        } else if r.mode == aoww_world::state::raids::RaidRoute::AIR {
            "air"
        } else if r.mode == aoww_world::state::raids::RaidRoute::SEA {
            "sea"
        } else {
            "land"
        }
        .into(),
        provinces: r.provinces.clone(),
        current_province: r.province(),
        leg: r.leg,
        remaining_km: aoww_sim_intel::raid_routes::raid_route_remaining_km(w, r).unwrap_or(r.distance_m as f64 / 1000.0),
        blocked: aoww_sim_intel::raid_routes::raid_route_blocked(w, bindings.intel, r, actor, victim),
    }
}

fn unit(kind: &str, id: u32) -> Result<RaidUnit, String> {
    Ok(RaidUnit {
        kind: match kind {
            "division" => RaidUnit::DIVISION,
            "wing" => RaidUnit::WING,
            "missile_launcher" => RaidUnit::MISSILE_LAUNCHER,
            _ => return Err("unit kind must be division, wing or missile_launcher".into()),
        },
        id,
    })
}
pub fn missile_create_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    state: Option<u32>,
    ship: Option<u64>,
    slot: u32,
) -> Result<Command, String> {
    let state = state
        .map(|id| w.st.states.iter().position(|s| s.id == id).map(|i| aoww_types::cast::to_u32(i)).ok_or("unknown missile base state"))
        .transpose()?;
    aoww_sim_naval_air::missiles::create_missile_launcher(&mut w.clone(), bindings.naval_air, CountryId(owner), state, ship, slot)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::CreateMissileLauncher { owner: CountryId(owner), state, ship, slot }))
}
pub fn missile_load_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    launcher: u32,
    design: u32,
    amount: u32,
) -> Result<Command, String> {
    aoww_sim_naval_air::missiles::load_missile_launcher(&mut w.clone(), bindings.naval_air, CountryId(owner), launcher, design, amount)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::LoadMissileLauncher { owner: CountryId(owner), launcher, design, amount }))
}
pub fn missile_unload_command(bindings: &crate::Bindings, w: &World, owner: u16, launcher: u32, amount: u32) -> Result<Command, String> {
    aoww_sim_naval_air::missiles::unload_missile_launcher(&mut w.clone(), bindings.naval_air, CountryId(owner), launcher, amount)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::UnloadMissileLauncher { owner: CountryId(owner), launcher, amount }))
}
pub fn missile_launch_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    launcher: u32,
    target: u32,
    amount: u32,
) -> Result<Command, String> {
    aoww_sim_naval_air::missiles_strikes::launch_missiles(&mut w.clone(), bindings.naval_air, CountryId(owner), launcher, target, amount)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::LaunchMissiles { owner: CountryId(owner), launcher, target, amount }))
}
pub fn missile_production_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    equipment: &str,
    factories: u32,
) -> Result<Command, String> {
    aoww_sim_naval_air::missiles_strikes::start_missile_production(
        &mut w.clone(),
        bindings.naval_air,
        CountryId(owner),
        equipment,
        factories,
    )
    .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::StartMissileProduction {
        owner: CountryId(owner),
        equipment: equipment.into(),
        factories,
    }))
}
pub fn sam_policy_command(w: &World, owner: u16, mapping: u8, targets: &[u8]) -> Result<Command, String> {
    let mut targets = targets.to_vec();
    targets.sort_unstable();
    targets.dedup();
    aoww_sim_naval_air::sam_defence::set_sam_defence_policy(&mut w.clone(), CountryId(owner), mapping, &targets)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::SetSamDefencePolicy { owner: CountryId(owner), mapping, targets }))
}
pub fn sam_launcher_command(bindings: &crate::Bindings, w: &World, owner: u16, launcher: u32, enabled: bool) -> Result<Command, String> {
    aoww_sim_naval_air::sam_defence::set_sam_defence_launcher(&mut w.clone(), bindings.naval_air, CountryId(owner), launcher, enabled)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::SetSamDefenceLauncher { owner: CountryId(owner), launcher, enabled }))
}
pub fn sam_policy(w: &World, owner: u16) -> (u8, Vec<u8>) {
    w.strategic.sam_defence_policies.iter().find(|p| p.owner == owner).map_or((0, Vec::new()), |p| (p.mapping, p.target_types.clone()))
}
fn missile_projection(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
) -> (Vec<MissileModelView>, Vec<MissileLauncherView>, Vec<MissileOrderView>) {
    let mut ids: std::collections::BTreeSet<u32> =
        w.strategic.missile_stock.get(owner as usize).map(|s| s.keys().copied().collect()).unwrap_or_default();
    if let Some(designs) = w.equipment.equipment_designs.get(owner as usize) {
        ids.extend(designs.iter().filter(|d| aoww_sim_naval_air::missiles::missile_model_valid(w, bindings.naval_air, d.id)).map(|d| d.id));
    }
    ids.extend(w.strategic.missile_launchers.iter().filter(|l| l.owner == owner && l.count > 0).map(|l| l.model));
    let models: Vec<_> = ids
        .into_iter()
        .filter_map(|id| {
            let d = aoww_sim_economy::equipment_inventory::equipment_design_any(w, id)?;
            Some(MissileModelView {
                design: id,
                name: d.name.clone(),
                equipment: d.plan.equipment.clone(),
                available: aoww_sim_naval_air::missiles::missile_stock_count(w, CountryId(owner), id),
                range_km: aoww_sim_economy::equipment_bonuses::equipment_model_stat(w, bindings.economy, CountryId(owner), d, "air_range")?,
                speed_kmh: aoww_sim_economy::equipment_bonuses::equipment_model_stat(
                    w,
                    bindings.economy,
                    CountryId(owner),
                    d,
                    "maximum_speed",
                )?,
                production_ready: aoww_sim_naval_air::missiles::missile_production_ready(w, bindings.naval_air, CountryId(owner), id),
            })
        })
        .collect();
    let launchers: Vec<_> = w
        .strategic
        .missile_launchers
        .iter()
        .filter(|l| l.owner == owner)
        .map(|l| MissileLauncherView {
            id: l.id,
            state: l.state.and_then(|s| w.st.states.get(s as usize)).map(|s| s.id),
            ship: l.ship,
            slot: l.slot,
            province: aoww_sim_naval_air::missiles::missile_launcher_location(w, bindings.naval_air, l.id).map(|p| p.province),
            name: l.ship.and_then(|id| w.naval.runtime.ship(aoww_navy::naval_ship_runtime::ShipId(id))).map_or_else(
                || format!("rocket site {}", l.state.and_then(|s| w.st.states.get(s as usize)).map_or(0, |s| s.id)),
                |s| s.name.clone(),
            ),
            design: (l.count > 0).then_some(l.model),
            equipment: aoww_sim_economy::equipment_inventory::equipment_design_any(w, l.model).map(|d| d.plan.equipment.clone()),
            count: l.count,
            capacity: w.st.defines.missile_launcher_capacity,
            available: aoww_sim_naval_air::missiles::missile_launcher_location(w, bindings.naval_air, l.id).is_some(),
            busy: aoww_sim_intel::raids::setup::raid_unit_busy(w, RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: l.id }),
            conventional: aoww_sim_naval_air::missiles_strikes::missile_conventional_mission(w, bindings.naval_air, l.model).is_some(),
            sam_enabled: w.strategic.sam_defence_launchers.contains(&l.id),
        })
        .collect();
    let mut orders = Vec::new();
    orders.push(MissileOrderView {
        name: "SAM: native mapping unresolved / disable project interception".into(),
        blocked: None,
        order: MissileOrderKind::SamPolicy { mapping: 0, targets: Vec::new() },
    });
    for kind in [
        aoww_logistics::equipment_types::EquipmentType::GuidedMissile,
        aoww_logistics::equipment_types::EquipmentType::BallisticMissile,
        aoww_logistics::equipment_types::EquipmentType::NuclearMissile,
    ] {
        orders.push(MissileOrderView {
            name: format!("SAM project assumption: AA factor probability, {} targets only", kind.id()),
            blocked: None,
            order: MissileOrderKind::SamPolicy { mapping: 1, targets: vec![kind as u8] },
        });
    }
    for equipment in w.st.equipment.missile_models() {
        orders.push(MissileOrderView {
            name: format!("produce {equipment} · 1 MIL"),
            blocked: aoww_sim_naval_air::missiles_strikes::missile_production_start_error(
                w,
                bindings.naval_air,
                CountryId(owner),
                &equipment,
                1,
            )
            .map(aoww_commands::CommandError::from)
            .map(|error| error.to_string()),
            order: MissileOrderKind::Production { equipment, factories: 1 },
        });
    }
    let mut platforms: Vec<_> =
        w.st.states
            .iter()
            .enumerate()
            .filter(|(s, _)| aoww_sim_naval_air::missiles::missile_site_level(w, *s) > 0 && aoww_world::state_holder(w, *s) == owner)
            .map(|(s, _)| (Some(aoww_types::cast::to_u32(s)), None))
            .collect();
    platforms.extend(w.naval.runtime.active_ships().filter(|s| s.owner == owner).map(|s| (None, Some(s.id.0))));
    for (state, ship) in platforms {
        for slot in 0..aoww_sim_naval_air::missiles::missile_platform_slots(w, bindings.naval_air, CountryId(owner), state, ship) {
            if w.strategic.missile_launchers.iter().any(|l| l.state == state && l.ship == ship && l.slot == slot) {
                continue;
            }
            let native = state.and_then(|s| w.st.states.get(s as usize)).map(|s| s.id);
            let name = ship
                .and_then(|id| w.naval.runtime.ship(aoww_navy::naval_ship_runtime::ShipId(id)))
                .map_or_else(|| format!("rocket site {}", native.unwrap_or(0)), |s| s.name.clone());
            orders.push(MissileOrderView {
                name: format!("+ {name} / launcher slot {slot}"),
                blocked: None,
                order: MissileOrderKind::Create { state: native, ship, slot },
            });
        }
    }
    for l in w.strategic.missile_launchers.iter().filter(|l| l.owner == owner) {
        let enabled = w.strategic.sam_defence_launchers.contains(&l.id);
        if enabled
            || aoww_sim_economy::equipment_inventory::equipment_design_any(w, l.model)
                .is_some_and(|d| d.kind == Some(aoww_logistics::equipment_types::EquipmentType::SamMissile))
        {
            orders.push(MissileOrderView {
                name: format!(
                    "SAM launcher #{}: {}",
                    l.id,
                    if enabled { "disable defence" } else { "enable defence (selected project policy)" }
                ),
                blocked: (!enabled)
                    .then(|| {
                        aoww_sim_naval_air::sam_defence::sam_defence_launcher_check(w, bindings.naval_air, CountryId(owner), l.id)
                            .map_err(aoww_commands::CommandError::from)
                            .err()
                            .map(|error| error.to_string())
                    })
                    .flatten(),
                order: MissileOrderKind::SamLauncher { launcher: l.id, enabled: !enabled },
            });
        }
        let busy = aoww_sim_intel::raids::setup::raid_unit_busy(w, RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: l.id });
        let available = aoww_sim_naval_air::missiles::missile_loading_platform(w, bindings.naval_air, l);
        if l.count > 0 {
            orders.push(MissileOrderView {
                name: format!("#{} · unload 1 ({} / {})", l.id, l.count, w.st.defines.missile_launcher_capacity),
                blocked: (!available
                    || busy
                    || aoww_sim_naval_air::missiles::missile_stock_count(w, CountryId(owner), l.model) == u32::MAX)
                    .then(|| "missile launcher busy or not at an owned loading base".into()),
                order: MissileOrderKind::Unload { launcher: l.id, amount: 1, before: l.count },
            });
        }
        for model in models.iter().filter(|m| {
            m.available > 0
                && aoww_sim_naval_air::missiles::missile_launcher_accepts(w, bindings.naval_air, l, m.design)
                && (l.count == 0 || l.model == m.design)
        }) {
            orders.push(MissileOrderView {
                name: format!(
                    "#{} · load {} ({} / {}, stock {})",
                    l.id, model.name, l.count, w.st.defines.missile_launcher_capacity, model.available
                ),
                blocked: (!available || busy || l.count >= w.st.defines.missile_launcher_capacity)
                    .then(|| "missile launcher busy, full or not at an owned loading base".into()),
                order: MissileOrderKind::Load { launcher: l.id, design: model.design, amount: 1, before: l.count },
            });
        }
    }
    (models, launchers, orders)
}
pub fn create_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    raid_type: &str,
    target: u32,
    source: u32,
    kind: &str,
    id: u32,
    risk: u8,
) -> Result<Command, String> {
    let raid_type = *w.st.raids.type_index.get(raid_type).ok_or("unknown raid type")?;
    let unit = unit(kind, id)?;
    if let Some(error) = aoww_sim_intel::raids::setup::raid_create_error(w, bindings.intel, owner, raid_type, target, source, unit, risk) {
        return Err(error);
    }
    // Reservation errors are surfaced before a command receipt is accepted.
    aoww_sim_intel::raids::setup::create_raid(&mut w.clone(), bindings.intel, owner, raid_type, target, source, unit, risk)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::CreateRaid { owner: CountryId(owner), raid_type, target, source, unit, risk }))
}
pub fn create_captured_leader_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    raid_type: &str,
    leader: u32,
    capture_id: u64,
    source: u32,
    kind: &str,
    id: u32,
    risk: u8,
) -> Result<Command, String> {
    let raid_type = *w.st.raids.type_index.get(raid_type).ok_or("unknown raid type")?;
    let unit = unit(kind, id)?;
    if let Some(error) = aoww_sim_intel::raids::setup::captured_leader_raid_create_error(
        w,
        bindings.intel,
        owner,
        raid_type,
        leader,
        capture_id,
        source,
        unit,
        risk,
    ) {
        return Err(error);
    }
    aoww_sim_intel::raids::setup::create_captured_leader_raid(
        &mut w.clone(),
        bindings.intel,
        owner,
        raid_type,
        leader,
        capture_id,
        source,
        unit,
        risk,
    )?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::CreateCapturedLeaderRaid {
        owner: CountryId(owner),
        raid_type,
        leader,
        capture_id,
        source,
        unit,
        risk,
    }))
}
pub fn create_ship_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    raid_type: &str,
    target: u32,
    ship: u64,
    kind: &str,
    id: u32,
    risk: u8,
) -> Result<Command, String> {
    let raid_type = *w.st.raids.type_index.get(raid_type).ok_or("unknown raid type")?;
    let unit = unit(kind, id)?;
    if let Some(e) = aoww_sim_intel::raid_origins::ship_raid_create_error(w, bindings.intel, owner, raid_type, target, ship, unit, risk) {
        return Err(e);
    }
    aoww_sim_intel::raid_origins::create_ship_raid(&mut w.clone(), bindings.intel, owner, raid_type, target, ship, unit, risk)?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::CreateShipRaid {
        owner: CountryId(owner),
        raid_type,
        target,
        ship,
        unit,
        risk,
    }))
}
pub fn ship_candidates(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    raid_type: &str,
    target: u32,
) -> Result<Vec<RaidCandidateView>, String> {
    if !targets(bindings, w, owner, raid_type)?.contains(&target) {
        return Err("target unavailable or hidden".into());
    }
    let index = *w.st.raids.type_index.get(raid_type).ok_or("unknown raid type")?;
    let def = w.st.raids.types.get(index as usize).ok_or("unknown raid type")?;
    let mut out = Vec::new();
    for s in w.naval.runtime.active_ships().filter(|s| s.owner == owner) {
        let Ok(source) = aoww_sim_intel::raid_origins::raid_ship_origin(w, bindings.intel, CountryId(owner), index, s.id.0) else {
            continue;
        };
        if def.arrow == "ballistic" {
            for l in w.strategic.missile_launchers.iter().filter(|l| l.owner == owner && l.ship == Some(s.id.0)) {
                let unit = RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: l.id };
                let assessment =
                    aoww_sim_intel::raids::execution::raid_assessment(w, bindings.intel, owner, def, source, target, unit, &[]).ok();
                out.push(RaidCandidateView {
                    source,
                    source_ship: Some(s.id.0),
                    unit_kind: "missile_launcher".into(),
                    unit: l.id,
                    name: format!("{} · launcher #{} ({})", s.name, l.id, l.count),
                    blocked: aoww_sim_intel::raid_origins::ship_raid_create_error(w, bindings.intel, owner, index, target, s.id.0, unit, 0),
                    travel: assessment.as_ref().map(|(t, _)| travel(*t)),
                    route: assessment
                        .as_ref()
                        .and_then(|(_, r)| r.as_ref())
                        .map(|r| route(bindings, w, r, owner, w.controller.get(target as usize).map_or(aoww_types::NONE, |c| c.raw()))),
                });
            }
            continue;
        }
        for wing in
            w.air.wings.iter().filter(|wing| {
                wing.owner == owner && aoww_sim_naval_air::carrier_aircraft::carrier_air_wing_ship(w, wing.id) == Some(s.id.0)
            })
        {
            let unit = RaidUnit { kind: RaidUnit::WING, id: wing.id };
            out.push(RaidCandidateView {
                source,
                source_ship: Some(s.id.0),
                unit_kind: "wing".into(),
                unit: wing.id,
                name: format!("{} · {:?} #{}", s.name, wing.wing_type, wing.id),
                blocked: aoww_sim_intel::raid_origins::ship_raid_create_error(w, bindings.intel, owner, index, target, s.id.0, unit, 0),
                travel: aoww_sim_intel::raids::execution::raid_travel(w, bindings.intel, owner, def, source, target, unit, &[])
                    .ok()
                    .map(travel),
                route: None,
            });
        }
    }
    Ok(out)
}
pub fn launch_command(bindings: &crate::Bindings, w: &World, owner: u16, id: u32) -> Result<Command, String> {
    if let Some(error) = aoww_sim_intel::raids::execution::raid_launch_error(w, bindings.intel, owner, id) {
        return Err(error);
    }
    Ok(Command::Operations(aoww_commands::OperationsCommand::LaunchRaid { owner: CountryId(owner), id }))
}
pub use crate::model::preflight::cancel_raid_command as cancel_command;
pub fn panel(bindings: &crate::Bindings, w: &World, owner: u16) -> RaidPanel {
    if owner as usize >= w.st.n_countries {
        return RaidPanel::default();
    }
    let Some(&capital) = w.capital.get(owner as usize) else {
        return RaidPanel::default();
    };
    let types =
        w.st.raids
            .types
            .iter()
            .filter_map(|def| {
                let category = w.st.raids.categories.get(def.category as usize)?;
                let ctx = RaidContext {
                    id: None,
                    actor: owner,
                    victim: owner,
                    target: capital.raw(),
                    source: capital.raw(),
                    unit: RaidUnit::default(),
                    target_leader: None,
                    target_capture: None,
                    origin_ship: None,
                };
                [&def.allowed, &def.visible, &category.visible]
                    .into_iter()
                    .all(|t| t.as_ref().is_none_or(|t| (bindings.raid_trigger)(w, t, ctx) == Some(true)))
                    .then(|| RaidTypeView {
                        id: def.id.clone(),
                        category: category.id.clone(),
                        prepare_days: def.days_to_prepare,
                        command_power: def.command_power,
                        cooldown_days: def.cooldown_days.unwrap_or(w.st.defines.raid_target_cooldown_days),
                        once: def.fire_only_once,
                        icon: def.map_icon.clone(),
                        equipment: def.equipment_needed().into_iter().collect(),
                    })
            })
            .collect();
    let active = w
        .war
        .conflicts
        .active_raids
        .iter()
        .filter(|r| r.actor == owner)
        .filter_map(|r| {
            let def = w.st.raids.types.get(r.raid_type as usize)?;
            let assessment = if r.launched.is_some() {
                r.travel.map(|t| (t, r.route.clone()))
            } else {
                aoww_sim_intel::raids::execution::raid_assessment(w, bindings.intel, owner, def, r.source, r.target, r.unit, &r.cargo).ok()
            };
            let route_view = assessment.as_ref().and_then(|(_, path)| path.as_ref()).map(|path| route(bindings, w, path, owner, r.victim));
            let return_blocked = r.return_blocked || r.returning && route_view.as_ref().is_some_and(|p| p.blocked);
            Some(RaidView {
                id: r.id,
                raid_type: def.id.clone(),
                target: r.target,
                source: r.source,
                victim: r.victim,
                unit_kind: if r.unit.kind == RaidUnit::MISSILE_LAUNCHER {
                    "missile_launcher"
                } else if r.unit.kind == RaidUnit::DIVISION {
                    "division"
                } else {
                    "wing"
                }
                .into(),
                unit: r.unit.id,
                risk: r.risk,
                preparation: r.preparation,
                prepare_days: def.days_to_prepare,
                launched: r.launched.is_some(),
                remaining_hours: r.remaining_hours,
                launched_hour: r.launched_hour,
                arrival_hour: r
                    .launched_hour
                    .filter(|_| !return_blocked && !route_view.as_ref().is_some_and(|p| p.blocked))
                    .and_then(|_| r.travel_hour.checked_add(r.remaining_hours as u64)),
                travel: assessment.map(|(t, _)| travel(t)),
                route: route_view,
                target_leader: r.target_leader,
                target_capture: r.target_capture,
                source_ship: r.origin_ship,
                returning: r.returning,
                return_destination: r.return_destination,
                return_blocked,
                result: r
                    .result
                    .and_then(|n| ["failure", "limited_success", "success", "critical_success"].get(n as usize).copied())
                    .map(Into::into),
                missile: r.missile.as_ref().map(|f| (f.design, f.equipment.clone(), f.amount)),
                chances: (bindings.raid_chances)(w, r),
                launch_blocked: aoww_sim_intel::raids::execution::raid_launch_error(w, bindings.intel, owner, r.id),
                equipment: def
                    .equipment_needed()
                    .into_iter()
                    .map(|(id, needed)| {
                        let collected = r.cargo.iter().filter(|c| c.equipment == id).map(|c| c.amount).fold(0u32, u32::saturating_add);
                        (id, collected, needed)
                    })
                    .collect(),
            })
        })
        .collect();
    let history = w
        .war
        .conflicts
        .raid_history
        .iter()
        .rev()
        .filter(|r| r.actor == owner || r.victim == owner)
        .filter_map(|r| {
            Some(RaidResultView {
                id: r.id,
                raid_type: w.st.raids.types.get(r.raid_type as usize)?.id.clone(),
                target: r.target,
                victim: r.victim,
                day: r.day,
                hour: r.hour,
                outcome: ["failure", "limited_success", "success", "critical_success"]
                    .get(r.outcome as usize)
                    .copied()
                    .unwrap_or("failure")
                    .into(),
                chances: r.chances,
                target_leader: r.target_leader,
                target_capture: r.target_capture,
                source_ship: r.origin_ship,
            })
        })
        .collect();
    let reactors = w
        .strategic
        .nuclear_reactors
        .iter()
        .filter(|r| aoww_world::state_holder(w, r.state as usize) == owner)
        .filter_map(|r| {
            Some(crate::view::raids::ReactorView {
                state: w.st.states.get(r.state as usize)?.id,
                building: r.building().vanilla_id().to_owned(),
                levels: r.levels,
                damaged: r.damaged,
                damage_fraction: r.damage_fraction as f64 / 1000.0,
            })
        })
        .collect();
    let strike_view = |s: &aoww_world::state::nuclear_strikes::NuclearStrike| NuclearStrikeView {
        id: s.id,
        actor: s.actor,
        target: s.target,
        weapon: if s.kind == 0 { "nuclear_bomb" } else { "thermonuclear_bomb" }.into(),
        launched_hour: s.launched_hour,
        due_hour: s.due_hour,
        remaining_hours: s.due_hour.saturating_sub(aoww_world::military_hour(w)),
    };
    let nuclear_strikes = w.strategic.nuclear_strikes.iter().filter(|s| s.actor == owner).map(strike_view).collect();
    let nuclear_history = w
        .strategic
        .nuclear_history
        .iter()
        .rev()
        .filter(|r| r.strike.actor == owner || r.victim == owner)
        .map(|r| NuclearResultView {
            strike: strike_view(&r.strike),
            victim: r.victim,
            strength_damage: r.strength_damage,
            aircraft_lost: r.aircraft_lost,
            war_support_lost: r.war_support_lost as f64 / 1000.0,
        })
        .collect();
    let (missile_models, missile_launchers, missile_orders) = missile_projection(bindings, w, owner);
    let missile_production = w
        .production
        .production_lines
        .get(owner as usize)
        .into_iter()
        .flatten()
        .filter(|l| aoww_sim_naval_air::missiles::missile_kind(l.equipment_type))
        .filter_map(|l| {
            Some(MissileProductionLineView {
                id: l.id,
                design: l.design_id,
                equipment: aoww_sim_economy::equipment_designs::equipment_design(w, aoww_types::CountryId(owner), l.design_id)?
                    .plan
                    .equipment
                    .clone(),
                factories: l.factories,
            })
        })
        .collect();
    let flight = |s: &aoww_world::state::missiles::MissileStrike| MissileFlightView {
        id: s.id,
        launcher: s.launcher,
        target: s.target,
        design: s.flight.design,
        equipment: s.flight.equipment.clone(),
        amount: s.flight.amount,
        mission: if s.mission == 0 { "strategic_bomber" } else { "barrage_mission" }.into(),
        launched_hour: s.launched_hour,
        due_hour: s.due_hour,
        remaining_hours: s.due_hour.saturating_sub(aoww_world::military_hour(w)),
        payload: s.payload_micro as f64 / 1_000_000.0,
        effective_payload: None,
        damage: None,
    };
    let missile_flights = w.strategic.missile_strikes.iter().filter(|s| s.owner == owner).map(flight).collect();
    let missile_results = w
        .strategic
        .missile_history
        .iter()
        .rev()
        .filter(|r| r.strike.owner == owner)
        .map(|r| {
            let mut s = flight(&r.strike);
            s.effective_payload = Some(r.effective_payload_micro as f64 / 1_000_000.0);
            s.damage = Some([r.fort_levels, r.military_levels, r.civilian_levels, r.railway_levels]);
            s
        })
        .collect();
    let missile_targets = w
        .controller
        .iter()
        .enumerate()
        .filter(|(p, c)| w.st.is_land(*p) && **c != aoww_types::NONE && w.wars.at_war(owner, c.raw()))
        .map(|(p, _)| aoww_types::cast::to_u32(p))
        .collect();
    RaidPanel {
        country: owner,
        types,
        active,
        history,
        available_nukes: w.strategic.nuclear_stock.get(owner as usize).copied().unwrap_or([0; 2]),
        allocated_command_power: aoww_sim_intel::raids::setup::raid_reserved_command_power(w, CountryId(owner)) as f64 / 100.0,
        nuclear_progress: w
            .strategic
            .nuclear_production
            .get(owner as usize)
            .map(|p| p.progress)
            .unwrap_or([0; 2])
            .map(|p| p as f64 / aoww_sim_naval_air::nuclear::NUCLEAR_PROGRESS_SCALE as f64),
        nuclear_daily_rate: aoww_sim_naval_air::nuclear::nuclear_daily_rate(w, CountryId(owner)),
        reactors,
        nuclear_strikes,
        nuclear_history,
        missile_models,
        missile_launchers,
        missile_orders,
        missile_production,
        missile_flights,
        missile_results,
        missile_targets,
        sam_policy: sam_policy(w, owner),
    }
}
pub fn targets(bindings: &crate::Bindings, w: &World, owner: u16, raid_type: &str) -> Result<Vec<u32>, String> {
    if owner as usize >= w.st.n_countries {
        return Err("invalid country".into());
    }
    let index = *w.st.raids.type_index.get(raid_type).ok_or("unknown raid type")?;
    let def = w.st.raids.types.get(index as usize).ok_or("unknown raid type")?;
    let category = w.st.raids.categories.get(def.category as usize).ok_or("unknown raid category")?;
    let source = w.capital.get(owner as usize).map_or(0, |c| c.raw());
    Ok((0..w.controller.len())
        .filter(|&p| {
            if !aoww_sim_intel::raids::setup::raid_target_matches(w, bindings.intel, owner, def, aoww_types::cast::to_u32(p)) {
                return false;
            }
            let ctx = RaidContext {
                id: None,
                actor: owner,
                victim: w.controller.get(p).map_or(aoww_types::NONE, |c| c.raw()),
                target: aoww_types::cast::to_u32(p),
                source,
                unit: RaidUnit::default(),
                target_leader: None,
                target_capture: None,
                origin_ship: None,
            };
            [&def.allowed, &def.visible, &category.visible, &def.show_target]
                .into_iter()
                .all(|trigger| trigger.as_ref().is_none_or(|trigger| (bindings.raid_trigger)(w, trigger, ctx) == Some(true)))
        })
        .map(|p| aoww_types::cast::to_u32(p))
        .collect())
}
pub fn captured_leader_targets(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    raid_type: &str,
) -> Result<Vec<CapturedLeaderRaidTargetView>, String> {
    if w.alive.get(owner as usize) != Some(&true) {
        return Err("invalid country".into());
    }
    let index = *w.st.raids.type_index.get(raid_type).ok_or("unknown raid type")?;
    let def = w.st.raids.types.get(index as usize).ok_or("unknown raid type")?;
    let category = w.st.raids.categories.get(def.category as usize).ok_or("unknown raid category")?;
    if !def.targets.iter().any(|t| matches!(t, aoww_data::raids::RaidTarget::CapturedLeader)) {
        return Ok(Vec::new());
    }
    let source = w.capital.get(owner as usize).map_or(0, |c| c.raw());
    Ok(w.people
        .captured_army_leaders
        .iter()
        .filter(|c| c.owner == owner)
        .filter_map(|capture| {
            let ctx = aoww_sim_intel::raids::setup::captured_leader_raid_context(
                w,
                owner,
                capture.character,
                capture.id,
                source,
                RaidUnit::default(),
            )
            .ok()?;
            if !aoww_sim_intel::raids::setup::raid_target_context_matches(w, bindings.intel, def, ctx)
                || [&def.allowed, &def.visible, &category.visible, &def.show_target]
                    .into_iter()
                    .any(|t| t.as_ref().is_some_and(|s| (bindings.raid_trigger)(w, s, ctx) != Some(true)))
            {
                return None;
            }
            let character = w.people.character_data.characters.get(capture.character as usize)?;
            Some(CapturedLeaderRaidTargetView {
                character: capture.character,
                capture_id: capture.id,
                name: if character.name.is_empty() { character.id.clone() } else { character.name.clone() },
                province: capture.province,
                captor: capture.captor,
            })
        })
        .collect())
}
pub fn candidates(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    raid_type: &str,
    target: u32,
) -> Result<Vec<RaidCandidateView>, String> {
    if !targets(bindings, w, owner, raid_type)?.contains(&target) {
        return Err("target unavailable or hidden".into());
    }
    candidates_at(bindings, w, owner, raid_type, target, None)
}
pub fn captured_leader_candidates(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    raid_type: &str,
    leader: u32,
    capture_id: u64,
) -> Result<Vec<RaidCandidateView>, String> {
    let target = captured_leader_targets(bindings, w, owner, raid_type)?
        .into_iter()
        .find(|t| t.character == leader && t.capture_id == capture_id)
        .ok_or("captured leader target unavailable or hidden")?;
    candidates_at(bindings, w, owner, raid_type, target.province, Some((leader, capture_id)))
}
fn candidates_at(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    raid_type: &str,
    target: u32,
    capture: Option<(u32, u64)>,
) -> Result<Vec<RaidCandidateView>, String> {
    let raid_type = *w.st.raids.type_index.get(raid_type).ok_or("unknown raid type")?;
    let def = w.st.raids.types.get(raid_type as usize).ok_or("unknown raid type")?;
    let target_ctrl = w.controller.get(target as usize).map_or(aoww_types::NONE, |c| c.raw());
    let blocked = |source, unit| match capture {
        Some((leader, id)) => aoww_sim_intel::raids::setup::captured_leader_raid_create_error(
            w,
            bindings.intel,
            owner,
            raid_type,
            leader,
            id,
            source,
            unit,
            0,
        ),
        None => aoww_sim_intel::raids::setup::raid_create_error(w, bindings.intel, owner, raid_type, target, source, unit, 0),
    };
    let mut result = Vec::new();
    if def.arrow == "ballistic" {
        for l in w.strategic.missile_launchers.iter().filter(|l| l.owner == owner && l.state.is_some()) {
            let Some(location) = aoww_sim_naval_air::missiles::missile_launcher_location(w, bindings.naval_air, l.id) else {
                continue;
            };
            let source = location.province;
            let unit = RaidUnit { kind: RaidUnit::MISSILE_LAUNCHER, id: l.id };
            let assessment =
                aoww_sim_intel::raids::execution::raid_assessment(w, bindings.intel, owner, def, source, target, unit, &[]).ok();
            result.push(RaidCandidateView {
                source,
                source_ship: None,
                unit_kind: "missile_launcher".into(),
                unit: l.id,
                name: format!("launcher #{} ({})", l.id, l.count),
                blocked: blocked(source, unit),
                travel: assessment.as_ref().map(|(t, _)| travel(*t)),
                route: assessment.as_ref().and_then(|(_, r)| r.as_ref()).map(|r| route(bindings, w, r, owner, target_ctrl)),
            });
        }
        return Ok(result);
    }
    for d in w.divisions.iter().filter(|d| d.owner == owner && d.strength > 0) {
        let assessment = aoww_sim_intel::raids::execution::raid_assessment(
            w,
            bindings.intel,
            owner,
            def,
            d.loc,
            target,
            RaidUnit { kind: RaidUnit::DIVISION, id: d.id },
            &[],
        )
        .ok();
        let route_view = assessment.as_ref().and_then(|(_, path)| path.as_ref()).map(|path| route(bindings, w, path, owner, target_ctrl));
        result.push(RaidCandidateView {
            source: d.loc,
            unit_kind: "division".into(),
            unit: d.id,
            source_ship: None,
            name: aoww_world::template_of(&w.training_state.templates, d)
                .map_or_else(|| format!("#{}", d.id), |t| format!("{} #{}", t.name, d.id)),
            travel: assessment.map(|(t, _)| travel(t)),
            route: route_view,
            blocked: blocked(d.loc, RaidUnit { kind: RaidUnit::DIVISION, id: d.id }),
        });
    }
    for wing in w
        .air
        .wings
        .iter()
        .filter(|wing| wing.owner == owner && wing.count > 0 && !aoww_sim_naval_air::carrier_aircraft::is_carrier_air_wing(w, wing.id))
    {
        let Some(base) = aoww_sim_intel::raids::setup::air_base_location(w, wing.base_state as usize) else {
            continue;
        };
        let source = base.province;
        result.push(RaidCandidateView {
            source,
            unit_kind: "wing".into(),
            unit: wing.id,
            source_ship: None,
            name: format!("{:?} #{} ({})", wing.wing_type, wing.id, wing.count),
            travel: aoww_sim_intel::raids::execution::raid_travel(
                w,
                bindings.intel,
                owner,
                def,
                source,
                target,
                RaidUnit { kind: RaidUnit::WING, id: wing.id },
                &[],
            )
            .ok()
            .map(travel),
            route: None,
            blocked: blocked(source, RaidUnit { kind: RaidUnit::WING, id: wing.id }),
        });
    }
    Ok(result)
}
