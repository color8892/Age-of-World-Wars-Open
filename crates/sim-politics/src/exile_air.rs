//! Host-owned exile wings retain the actual veteran manpower nationality.
use super::{AirWingType, Bin, CommandError, CountryId, PoliticsHost, World, military_hour};
pub use aoww_world::state::exile_air::{ExileAirCrew, ExileAirWing};
use aoww_world::state::raids::WingExperience;

pub fn exile_air_nationality_tag(w: &World, wing: u32) -> Option<&str> {
    w.people.exile.air_wings.iter().find(|r| r.wing == wing).map(|r| r.nationality_tag.as_str())
}

pub fn exile_air_deployment_check(
    w: &World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    exile: u16,
    base_state: u16,
    wing_type: AirWingType,
    count: u32,
) -> Result<(), String> {
    let mut staged = w.clone();
    deploy_exile_air_wing(&mut staged, host, owner, CountryId(exile), base_state, wing_type, count)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub fn deploy_exile_air_wing(
    world: &mut World,
    host: &dyn PoliticsHost,
    owner: CountryId,
    exile: CountryId,
    base_state: u16,
    wing_type: AirWingType,
    count: u32,
) -> Result<u32, CommandError> {
    host.air_deploy_count_check(world, count)?;
    if crate::exile::exile_host(world, exile.raw()) != Some(owner.raw())
        || world.alive.get(owner.index()) != Some(&true)
        || world.alive.get(exile.index()) != Some(&true)
        || crate::exile::legitimacy(world, exile.raw()) < world.st.defines.gie_air_recruitment_legitimacy as f64
    {
        return Err(CommandError::Forbidden("exile wing requires its current living host and sufficient legitimacy".into()));
    }
    host.player_operation_validate_deploy_air_wing(world, owner, base_state, wing_type, count)?;
    let mut staged = world.clone();
    let id = staged.air.air_service.next_wing_id;
    host.apply_deploy_air_wing(&mut staged, owner, base_state, wing_type, count)?;
    host.synchronize_aircraft_service(&mut staged).map_err(CommandError::forbidden)?;
    if !staged.air.wings.iter().any(|w| w.id == id && w.owner == owner && w.count == count) {
        return Err(CommandError::Forbidden("host wing allocation failed".into()));
    }
    let batches = host.aircraft_wing_crew_batches(&staged, id)?;
    let total = batches.iter().try_fold(0i64, |sum, (_, planes, staff)| {
        (*planes as i64)
            .checked_mul(*staff as i64)
            .and_then(|amount| sum.checked_add(amount))
            .ok_or(CommandError::Forbidden("exile air manpower overflow".into()))
    })?;
    if batches.iter().map(|b| b.1 as u64).sum::<u64>() != count as u64
        || total <= 0
        || staged.people.exile.veteran_manpower.get(exile.index()).is_none_or(|&v| v < total)
    {
        return Err(CommandError::forbidden("insufficient known exile veteran manpower for actual plane batches"));
    }
    if let Some(slot) = staged.people.exile.veteran_manpower.get_mut(exile.index()) {
        *slot -= total;
    }
    staged.people.exile.air_wings.push(ExileAirWing {
        wing: id,
        owner: owner.raw(),
        nationality: exile.raw(),
        nationality_retired: false,
        nationality_tag: staged.st.tags.get(exile.index()).cloned().unwrap_or_default(),
        created_hour: military_hour(&staged),
        crew: batches.into_iter().map(|(model, planes, manpower_per_plane)| ExileAirCrew { model, planes, manpower_per_plane }).collect(),
    });
    staged.people.exile.air_wings.sort_by_key(|r| r.wing);
    let xp = crate::exile::exile_starting_wing_experience(&staged, exile);
    staged.air.wing_experience.retain(|r| r.wing != id);
    if xp > 0 {
        staged.air.wing_experience.push(WingExperience { wing: id, xp });
        staged.air.wing_experience.sort_by_key(|r| r.wing);
    }
    *world = staged;
    Ok(id)
}

/// Called inside the aircraft transaction before committing replacement or
/// reassignment. Actual combat losses pass false and never refund crew.
pub fn settle_exile_air_crew_change(
    w: &mut World,
    wing: u32,
    batches: &[(Option<u32>, u32, u32)],
    return_removed: bool,
) -> Result<(), String> {
    let Some(at) = w.people.exile.air_wings.iter().position(|r| r.wing == wing) else {
        return Ok(());
    };
    if batches.windows(2).any(|b| matches!(b, [a, c] if a.0 >= c.0)) || batches.iter().any(|b| b.1 == 0 || b.2 == 0) {
        return Err("invalid actual exile crew batches".into());
    }
    let Some(old) = w.people.exile.air_wings.get(at) else {
        return Ok(());
    };
    let nationality = old.nationality as usize;
    let mut balance = 0i64;
    for crew in &old.crew {
        let retained = batches.iter().find(|b| b.0 == crew.model).map_or(0, |b| b.1.min(crew.planes));
        if return_removed {
            balance = ((crew.planes - retained) as i64)
                .checked_mul(crew.manpower_per_plane as i64)
                .and_then(|amount| balance.checked_add(amount))
                .ok_or("exile crew overflow")?;
        }
    }
    for &(model, planes, staff) in batches {
        let previous = old.crew.iter().find(|c| c.model == model);
        if previous.is_some_and(|c| c.manpower_per_plane != staff) {
            return Err("actual plane manpower changed under live crew".into());
        }
        balance = (planes.saturating_sub(previous.map_or(0, |c| c.planes)) as i64)
            .checked_mul(staff as i64)
            .and_then(|amount| balance.checked_sub(amount))
            .ok_or("exile crew overflow")?;
    }
    if old.nationality_retired {
        if balance < 0 {
            return Err("retired nationality cannot recruit replacement veterans".into());
        }
    } else {
        if balance < 0 && w.alive.get(nationality) != Some(&true) {
            return Err("dead nationality cannot recruit replacement veterans".into());
        }
        let current = w.people.exile.veteran_manpower.get(nationality).copied().ok_or("insufficient exile replacement manpower")?;
        let remaining = current.checked_add(balance).filter(|v| *v >= 0).ok_or("insufficient exile replacement manpower")?;
        if let Some(slot) = w.people.exile.veteran_manpower.get_mut(nationality) {
            *slot = remaining;
        }
    }
    if let Some(wing_row) = w.people.exile.air_wings.get_mut(at) {
        wing_row.crew =
            batches.iter().map(|&(model, planes, manpower_per_plane)| ExileAirCrew { model, planes, manpower_per_plane }).collect();
    }
    Ok(())
}

pub fn disband_exile_air_crew(w: &mut World, wing: u32) -> Result<(), CommandError> {
    let Some(at) = w.people.exile.air_wings.iter().position(|r| r.wing == wing) else {
        return Ok(());
    };
    settle_exile_air_crew_change(w, wing, &[], true).map_err(CommandError::forbidden)?;
    w.people.exile.air_wings.remove(at);
    Ok(())
}

pub fn reconcile_exile_air_wings(world: &mut World) {
    settle_air_crews(aoww_world::split_air_naval_settlement(world).0);
}

pub fn settle_air_crews(aoww_world::AirCrewSettlement { air, crews }: aoww_world::AirCrewSettlement<'_>) {
    crews.retain(|r| air.wings.iter().any(|w| w.id == r.wing && w.owner == r.owner));
    for row in crews {
        let assignment = air.air_service.aircraft_service.wing_assignment(row.wing);
        for crew in &mut row.crew {
            crew.planes = crew.planes.min(assignment.and_then(|a| a.batch_of(crew.model)).unwrap_or(0));
        }
        row.crew.retain(|c| c.planes > 0);
    }
}

/// Political reinstatement keeps nationality history on surviving host wings.
pub fn clear_exile_air_country(world: &mut World, c: u16) {
    world.people.exile.air_wings.retain(|r| r.owner != c || world.air.wings.iter().any(|w| w.id == r.wing && w.owner == r.owner));
}

/// A recycled tag must never inherit an old wing's manpower claim. The
/// actual foreign host wing and its already-earned XP remain untouched.
pub fn retire_exile_air_country(w: &mut World, c: u16) {
    w.people.exile.air_wings.retain(|r| r.owner != c);
    for r in &mut w.people.exile.air_wings {
        if r.nationality == c {
            r.nationality_retired = true;
        }
    }
    if let Some(slot) = w.people.exile.veteran_manpower.get_mut(c as usize) {
        *slot = 0;
    }
}

pub fn exile_air_valid(world: &World, host: &dyn crate::PoliticsMilitaryHost) -> bool {
    world.people.exile.veteran_manpower.len() == world.st.n_countries
        && world.people.exile.veteran_manpower.iter().all(|n| *n >= 0)
        && world.people.exile.air_wings.windows(2).all(|r| matches!(r, [a, b] if a.wing < b.wing))
        && world.people.exile.air_wings.iter().all(|r| {
            r.wing > 0
                && r.wing < world.air.air_service.next_wing_id
                && r.owner != r.nationality
                && (r.nationality as usize) < world.st.n_countries
                && (r.owner as usize) < world.st.n_countries
                && r.created_hour <= world.day as u64 * 24 + 24
                && !r.nationality_tag.is_empty()
                && world
                    .air
                    .wings
                    .iter()
                    .any(|w| w.id == r.wing && w.owner == r.owner && w.count as u64 == r.crew.iter().map(|c| c.planes as u64).sum::<u64>())
                && r.crew.windows(2).all(|c| matches!(c, [a, b] if a.model < b.model))
                && host.aircraft_wing_crew_batches(world, r.wing).is_ok_and(|batches| {
                    r.crew.iter().all(|c| batches.iter().any(|b| b.0 == c.model && b.1 == c.planes && b.2 == c.manpower_per_plane))
                })
                && r.crew.iter().all(|c| {
                    c.planes > 0
                        && c.manpower_per_plane > 0
                        && c.model.is_none_or(|m| aoww_world::shared_reads::equipment_design_any(world, m).is_some())
                        && world
                            .air
                            .air_service
                            .aircraft_service
                            .wing_assignment(r.wing)
                            .and_then(|a| a.batch_of(c.model))
                            .is_some_and(|n| n == c.planes)
                })
        })
}

pub fn state_exile_air(w: &mut World, host: &dyn PoliticsHost, b: &mut Bin) {
    #[cfg(feature = "layout-proofs")]
    let start = b.schema_position();
    b.vec_len(&mut w.people.exile.veteran_manpower, w.st.n_countries);
    b.vec(&mut w.people.exile.air_wings);
    #[cfg(feature = "layout-proofs")]
    b.record_schema_extension(start, "exile air wing nationality");
    if b.writing() && !b.is_err() && !exile_air_valid(w, host) {
        b.fail("invalid exile air wing nationality or actual crew");
    }
}
