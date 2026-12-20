//! Save and load: the `Saveable` encodings of the simulation's types and `World`'s save
//! format (`state_all`, one read/write pass whose field order is the format), with the
//! loader's checks.

use super::{Bin, DivisionTemplate, HUB_MOTORIZATION_LEVELS, Header, NONE, Path, World, res, save};
use crate::sim::ai_airborne::prune_ai_airborne;
use crate::sim::ai_naval::prune_ai_naval_staging;
use crate::sim::data_configuration::state_data_configuration;
use crate::sim::leader_role_expiry::normalize_leader_role_expiries;
use crate::sim::leader_sickness::reconcile_leader_sickness;
use crate::sim::missiles::reconcile_missile_launchers;
use crate::sim::naval_assessment::prune_naval_strength_observations;
use crate::sim::nuclear_strikes::nuclear_damage_kind;
use crate::sim::save_state::sections::state_all_with_tech_count;
use crate::sim::timed_leader_traits::normalize_timed_unit_leader_traits;
use crate::sim::world_autonomy::autonomy_rank;

/// Simulation digest v2. Preserve the 16-hex-digit CLI format and save encoding.
pub(super) fn digest(bytes: &[u8]) -> u64 {
    let mut hash = aoww_data::fingerprint::PortableSha256::new();
    hash.update(bytes);
    hash.prefix64()
}

// CivilWar Saveable moved to aoww-world

/// Writes the whole simulation state to `path`. `Static` is not saved: it
/// is rebuilt from the game files, and `load_from` verifies that they
/// still describe the same world.
/// The serialised simulation state (as `save_to` writes it, before compression), e.g. to size a branch.
pub fn state_bytes(w: &mut World) -> Result<usize, String> {
    let mut b = Bin::writer();
    b.header(&mut save_header(w));
    crate::sim::save_state::sections::state_all(w, &mut b);
    Ok(b.written()?.len())
}

/// The header a complete load checks against this world's game data.
pub(crate) fn save_header(w: &World) -> Header {
    Header {
        provinces: aoww_types::cast::to_u32(w.controller.len()),
        states: aoww_types::cast::to_u32(w.st.states.len()),
        countries: aoww_types::cast::to_u32(w.st.n_countries),
        techs: aoww_types::cast::to_u32(w.st.tech.techs.len()),
        events: aoww_types::cast::to_u32(w.st.events.events.len()),
    }
}

/// Saving never changes this world: the normalised copy is what gets written.
pub fn save_to(w: &World, path: &Path) -> Result<(), save::SaveError> {
    save_with_backup(w, path, None)
}

/// Both slots are visible in the normal load menu. Explicit saves never rotate.
pub fn autosave(w: &World) -> Result<(), save::SaveError> {
    save_with_backup(w, Path::new("autosave.aoww"), Some(Path::new("autosave.previous.aoww")))
}

/// [`save_to`] for a copy the caller gives up, so a writer thread does not copy it again.
pub fn save_owned(w: World, path: &Path) -> Result<(), save::SaveError> {
    write_payload(save_payload(w)?, path, None)
}

/// [`autosave`] for a copy the caller gives up.
pub fn autosave_owned(w: World) -> Result<(), save::SaveError> {
    write_payload(save_payload(w)?, Path::new("autosave.aoww"), Some(Path::new("autosave.previous.aoww")))
}

fn save_with_backup(w: &World, path: &Path, previous: Option<&Path>) -> Result<(), save::SaveError> {
    write_payload(save_payload(w.clone())?, path, previous)
}

fn write_payload(payload: Vec<u8>, path: &Path, previous: Option<&Path>) -> Result<(), save::SaveError> {
    if let Some(previous) = previous {
        return save::write_autosave(path, previous, payload);
    }
    save::write(path, payload)
}

/// The exact bytes `save_to` writes, integrity trailer included, without touching the disk.
pub fn save_file_bytes(w: &World) -> Result<Vec<u8>, save::SaveError> {
    Ok(aoww_save_io::with_trailer(save_payload(w.clone())?))
}

fn save_payload(mut w: World) -> Result<Vec<u8>, save::SaveError> {
    crate::ai_ready().map_err(|reason| save::SaveError::Encode(reason.into()))?;
    validate_templates(&w)?;
    normalize_for_save(&mut w);
    let mut b = Bin::writer();
    b.header(&mut crate::sim::save_state::save_header(&w));
    crate::sim::save_state::sections::state_all(&mut w, &mut b);
    b.written().map_err(|error| save::SaveError::Encode(error.to_string()))
}

fn validate_templates(world: &World) -> Result<(), save::SaveError> {
    for (country, templates) in world.training_state.templates.iter().enumerate() {
        for template in templates {
            let reason = if template.layout_valid(&world.st.unit_data) {
                template.unit_requirements_error(&world.st.unit_data)
            } else {
                Some("invalid template line layout".into())
            };
            if let Some(reason) = reason {
                let tag = world.st.tags.get(country).map_or("?", String::as_str);
                return Err(save::SaveError::Invalid(format!("{tag} template {}: {reason}", template.id)));
            }
        }
    }
    Ok(())
}

/// Replaces the simulation state from a `save_to` file. Call this on a
/// fresh `World` built from the same game installation.
pub fn load_from(w: &mut World, path: &Path) -> Result<(), save::SaveError> {
    crate::ai_ready().map_err(|reason| save::SaveError::Invalid(reason.into()))?;
    let bytes = save::read(path)?;
    load_payload(w, bytes)
}

/// `load_from` for the bytes of a save file held in memory, such as those of
/// `save_file_bytes`. The integrity trailer is checked the same way.
pub fn load_from_file_bytes(w: &mut World, bytes: Vec<u8>) -> Result<(), save::SaveError> {
    crate::ai_ready().map_err(|reason| save::SaveError::Invalid(reason.into()))?;
    let bytes = aoww_save_io::strip_trailer(bytes)?;
    load_payload(w, bytes)
}

fn load_payload(w: &mut World, bytes: Vec<u8>) -> Result<(), save::SaveError> {
    // Parsing and validation run on a staged world. Even a
    // late error (including trailing bytes) cannot partially replace w.
    let mut staged = w.clone();
    load_rebuild::reset_before_decode(&mut staged);
    load_bytes_in_place(&mut staged, bytes)?;
    *w = staged;
    Ok(())
}

/// A hash of everything a save holds: player actions compare it before and after a command
/// to tell a refused command (the world is unchanged) from an accepted one.
pub fn saved_state_hash(w: &World) -> u64 {
    let mut w = w.clone();
    normalize_for_save(&mut w);
    digest(&fingerprint_bytes(&mut w, crate::sim::save_state::sections::state_all))
}

/// Checks the live railway CSR and its per-edge levels before the graph is
/// used by pathfinding, rendering or the save loader.
pub(super) fn railway_graph_valid(w: &World) -> bool {
    let n = w.controller.len();
    if w.logistics.railway_start.len() != n + 1
        || w.logistics.railway_start.first().copied() != Some(0)
        || w.logistics.railway_adj.len() != w.logistics.railway_levels.len()
        || w.logistics.railway_adj.len() != w.logistics.railway_damage.len()
        || w.logistics.railway_start.last().copied().unwrap_or(0) as usize != w.logistics.railway_adj.len()
        || w.logistics.railway_start.iter().any(|&start| start as usize > w.logistics.railway_adj.len())
        || w.logistics.railway_start.windows(2).any(|pair| matches!(pair, [a, b] if a > b))
        || w.logistics
            .railway_levels
            .iter()
            .zip(&w.logistics.railway_damage)
            .any(|(&level, &damage)| level as u16 + damage as u16 > w.st.defines.max_railway_level as u16)
    {
        return false;
    }
    for u in 0..n {
        let (Some(&start), Some(&end)) = (w.logistics.railway_start.get(u), w.logistics.railway_start.get(u + 1)) else {
            return false;
        };
        let row = start as usize..end as usize;
        let Some(adjacent) = w.logistics.railway_adj.get(row.clone()) else {
            return false;
        };
        if adjacent.windows(2).any(|pair| matches!(pair, [a, b] if a >= b)) {
            return false;
        }
        for index in row {
            let Some(&v_raw) = w.logistics.railway_adj.get(index) else {
                return false;
            };
            let v = v_raw as usize;
            if v >= n || v == u {
                return false;
            }
            let (Some(&r_start), Some(&r_end)) = (w.logistics.railway_start.get(v), w.logistics.railway_start.get(v + 1)) else {
                return false;
            };
            let reverse = r_start as usize..r_end as usize;
            let Some(rev_adj) = w.logistics.railway_adj.get(reverse.clone()) else {
                return false;
            };
            let Ok(offset) = rev_adj.binary_search(&aoww_types::cast::to_u32(u)) else { return false };
            if w.logistics.railway_levels.get(reverse.start + offset).is_none_or(|lvl| Some(lvl) != w.logistics.railway_levels.get(index)) {
                return false;
            }
            if w.logistics.railway_damage.get(reverse.start + offset).is_none_or(|dmg| Some(dmg) != w.logistics.railway_damage.get(index)) {
                return false;
            }
        }
    }
    true
}

/// Drops records that ownership changes or scripts left stale since the
/// last hourly reconciliation. Only ever applied to the copy being saved
/// or fingerprinted; the live world reconciles on its own schedule.
pub(crate) fn normalize_for_save(w: &mut World) {
    prune_ai_naval_staging(w);
    prune_ai_airborne(w);
    crate::sim::peace::war_coalitions::prune_war_coalitions(w);
    prune_naval_strength_observations(w);
    reconcile_missile_launchers(w);
    normalize_leader_role_expiries(w);
    normalize_timed_unit_leader_traits(w);
    reconcile_leader_sickness(w);
    let day = w.day;
    w.experience.unit_mastery_daily.retain(|p| p.day == day);
}

fn load_bytes_in_place(world: &mut World, bytes: Vec<u8>) -> Result<(), save::SaveError> {
    let mut b = Bin::reader(bytes);
    let mut h = Header::default();
    b.header(&mut h);
    let matches = h.provinces as usize == world.controller.len()
        && h.states as usize == world.st.states.len()
        && h.countries as usize == world.st.n_countries
        && h.techs as usize == world.st.tech.techs.len()
        && h.events as usize == world.st.events.events.len();
    if !matches {
        b.fail_with(aoww_save::BinError::GameDataMismatch);
    }
    if b.is_err() {
        return b.done().map_err(Into::into);
    }
    state_all_with_tech_count(world, &mut b, Some(h.techs as usize));
    b.done()?;
    // The derived rebuilds below index province tables by these ids.
    if world.divisions.iter().any(|d| d.loc as usize >= world.controller.len()) {
        return Err(save::SaveError::Invalid("存檔的師所在省份無效".into()));
    }
    if world.capital.len() != world.st.n_countries || world.capital.iter().any(|&p| p != u32::MAX && p.index() >= world.controller.len()) {
        return Err(save::SaveError::Invalid("存檔的首都省份無效".into()));
    }
    load_rebuild::rebuild_after_decode(world);
    if world.state_owner.len() != world.st.states.len()
        || world.state_owner.len() != world.buildings.state_civ.len()
        || world.state_grid.state_demilitarized.len() != world.st.states.len()
        || world.state_grid.state_scorched.len() != world.st.states.len()
    {
        return Err(save::SaveError::GameDataMismatch("存档的州数据与当前游戏不符".into()));
    }
    if world.buildings.state_civ_damage.len() != world.st.states.len()
        || world.buildings.state_mil_damage.len() != world.st.states.len()
        || world.buildings.land_fort_damage.len() != world.controller.len()
        || world.buildings.state_civ_damage.iter().any(|&level| level < 0)
        || world.buildings.state_mil_damage.iter().any(|&level| level < 0)
        || world.buildings.land_fort_damage.iter().any(|&level| level > 10)
        || world.production.build_queue.len() != world.st.n_countries
        || world.production.build_queue.iter().flatten().any(|project| {
            let Some(state) = world.st.states.get(project.state as usize) else { return true };
            project.repair
                && !project.kind.is_facility()
                && project.kind.reactor_index().is_none()
                && !nuclear_damage_kind(project.kind)
                && !matches!(
                    project.kind,
                    crate::country_ai::BuildingKind::CivilFactory
                        | crate::country_ai::BuildingKind::MilitaryFactory
                        | crate::country_ai::BuildingKind::LandFort
                        | crate::country_ai::BuildingKind::Railway
                )
                || project.kind.is_provincial() && !state.provinces.contains(&project.province)
                || if project.kind == crate::country_ai::BuildingKind::Railway {
                    let a = project.province as usize;
                    let b = project.target_province as usize;
                    project.rail_level == 0
                        || project.rail_level > world.st.defines.max_railway_level
                        || a >= world.controller.len()
                        || b >= world.controller.len()
                        || !world.st.is_land(a)
                        || !world.st.is_land(b)
                        || !world.st.map.neighbors(a).contains(&project.target_province)
                } else {
                    project.target_province != 0 || project.rail_level != 0
                }
        })
    {
        return Err(save::SaveError::Invalid("存档的受损建筑或修复队列无效".into()));
    }
    if world.logistics.hub_motorization.len() != world.controller.len()
        || world.logistics.hub_motorization_owner.len() != world.controller.len()
        || world.logistics.hub_motorization.iter().enumerate().any(|(p, &level)| {
            let owner = world.logistics.hub_motorization_owner.get(p).copied().unwrap_or(NONE);
            level > HUB_MOTORIZATION_LEVELS
                || (level == 0 && owner != NONE)
                || (level > 0
                    && (crate::sim::logistics_runtime::built_supply_hub_level(world, aoww_types::cast::to_u32(p)) == 0
                        || owner as usize >= world.st.n_countries))
        })
    {
        return Err(save::SaveError::Invalid("存档的补给枢纽摩托化数据无效".into()));
    }
    if world.logistics.railway_conversion_cooldown.len() != world.controller.len()
        || world.logistics.railway_controller_snapshot.len() != world.controller.len()
        || world.logistics.railway_conversion_cooldown.iter().any(|&days| {
            days > world
                .st
                .defines
                .railway_conversion_cooldown
                .max(world.st.defines.railway_conversion_cooldown_core)
                .max(world.st.defines.railway_conversion_cooldown_civilwar)
        })
        || world.logistics.railway_controller_snapshot.iter().any(|&country| country != NONE && country as usize >= world.st.n_countries)
    {
        return Err(save::SaveError::Invalid("存档的铁路转换冷却数据无效".into()));
    }
    if !railway_graph_valid(world) {
        return Err(save::SaveError::Invalid("存档的铁路图结构或等级数据无效".into()));
    }
    let mut grouped: Vec<u32> = Vec::new();
    for group in &world.army_command.army_groups {
        if world.st.tags.get(group.owner as usize).is_none()
            || group.marshal.is_some_and(|m| {
                world.people.character_data.characters.get(m as usize).and_then(|c| c.leader.as_ref()).is_none_or(|l| !l.is_field_marshal())
            })
            || group.armies.iter().any(|id| !world.army_command.armies.iter().any(|a| a.id == *id && a.owner == group.owner))
            || group.armies.iter().any(|id| grouped.contains(id))
        {
            return Err(save::SaveError::Invalid("存档的集团军数据无效".into()));
        }
        grouped.extend(group.armies.iter().copied());
    }
    if !world.diplomacy.subjects.is_consistent(world.st.n_countries, world.day)
        || world.diplomacy.subjects.autonomy_state.iter().any(|state| autonomy_rank(world, state).is_none())
    {
        return Err(save::SaveError::GameDataMismatch("存档的附庸自治数据与当前游戏不符".into()));
    }
    validate_templates(world)?;
    if world.training_state.training.len() != world.st.n_countries
        || world.training_state.training.iter().enumerate().any(|(c, queue)| {
            queue.iter().any(|t| {
                t.priority > DivisionTemplate::PRIORITY_HIGH
                || (t.deploy_state != u32::MAX && world.state_owner.get(t.deploy_state as usize).is_none())
                || world.training_state.templates.get(c).is_none_or(|ts| t.template_id as usize >= ts.len())
                // A colonial run names a real subject; what the subject paid exists only once
                // training has started and only for a colonial run.
                || t.colonial_from.is_some_and(|s| s as usize >= world.st.n_countries || s as usize == c)
                || t.subject_manpower < 0
                || (t.veteran_manpower && (t.colonial_from.is_some() || t.subject_manpower != 0))
                || (t.subject_manpower > 0 && (t.colonial_from.is_none() || !t.started))
            })
        })
    {
        return Err(save::SaveError::Invalid("存档的训练队列无效".into()));
    }
    if world.experience.army_training_xp_carry.len() != world.st.n_countries
        || world.experience.army_training_xp_carry.iter().any(|&xp| !(0..10_000).contains(&xp))
    {
        return Err(save::SaveError::Invalid("存档的操练经验余数无效".into()));
    }
    if world.occupation.default_occupation_law.len() != world.st.n_countries
        || world
            .occupation
            .default_occupation_law
            .iter()
            .any(|&law| law as usize >= world.st.occupation_laws.laws.len() && !world.st.occupation_laws.laws.is_empty())
        || world.occupation.occupation_policies.iter().any(|&(occupier, original, law)| {
            occupier as usize >= world.st.n_countries
                || original as usize >= world.st.n_countries
                || (law as usize >= world.st.occupation_laws.laws.len() && !world.st.occupation_laws.laws.is_empty())
        })
    {
        return Err(save::SaveError::GameDataMismatch("存档的占领法令与当前游戏不符".into()));
    }
    if world.occupation.state_resistance.len() != world.st.states.len()
        || world.state_grid.state_cores.len() != world.st.states.len()
        || world.state_grid.state_cores.iter().any(|cores| {
            cores.windows(2).any(|pair| matches!(pair, [a, b] if a >= b))
                || cores.iter().any(|&country| country as usize >= world.st.n_countries)
        })
        || world.occupation.state_compliance_growth_remainder.len() != world.st.states.len()
        || world.state_grid.state_population_growth.len() != world.st.states.len()
        || world.state_grid.state_population_growth.iter().any(|&n| n < 0)
        || world.countries.faction_influence_added.len() != world.st.n_countries
        || world.people.unit_medals_awarded.iter().any(|&(_, m)| m as usize >= world.st.unit_medals.medals.len())
        || world.people.unit_medals_awarded.windows(2).any(|w| matches!(w, [a, b] if a >= b))
        || world.army_command.preferred_tactics.iter().any(|p| p.country as usize >= world.st.n_countries || p.tactic.is_empty())
        || world.countries.weekly_bombed.len() != world.st.n_countries
        || world.countries.weekly_convoys_lost.len() != world.st.n_countries
        || world.countries.weekly_bombed.iter().chain(&world.countries.weekly_convoys_lost).any(|&n| n < 0)
        || world.occupation.compliance_memory.windows(2).any(|pair| matches!(pair, [a, b] if (a.0, a.1) >= (b.0, b.1)))
        || world.occupation.compliance_memory.iter().any(|&(state, country, value)| {
            state as usize >= world.st.states.len() || country as usize >= world.st.n_countries || value == 0 || value > 10_000
        })
        || world.state_grid.state_claims.len() != world.st.states.len()
        || world.state_grid.state_claims.iter().any(|claims| {
            claims.windows(2).any(|pair| matches!(pair, [a, b] if a >= b))
                || claims.iter().any(|&country| country as usize >= world.st.n_countries)
        })
        || world.occupation.state_resistance_target.len() != world.st.states.len()
        || world.occupation.state_resistance_boost.len() != world.st.states.len()
        || world.resources.state_sabotage.len() != world.st.states.len() * 5
        || world.buildings.infra_damage.len() != world.controller.len()
        || world.resources.resource_sabotage.iter().any(|r| r.state as usize >= world.st.states.len() || r.res as usize >= res::N)
        || world.resources.state_resources.len() != world.st.states.len()
        || world.resources.state_resources.iter().flatten().any(|&amount| amount < 0)
        || world.resources.timed_resource_changes.iter().any(|c| c.state as usize >= world.st.states.len() || c.resource as usize >= res::N)
        || world.people.leader_progress.iter().any(|p| p.character as usize >= world.people.character_data.characters.len())
        || world.war.peace_pending.iter().any(|p| p.defeated as usize >= world.st.n_countries || p.winner as usize >= world.st.n_countries)
        || world.army_command.battle_plans.iter().any(|p| {
            p.owner as usize >= world.st.n_countries
                || p.path.iter().any(|&q| q as usize >= world.controller.len())
                || p.target.is_some_and(|q| q as usize >= world.controller.len())
                || p.kind.is_advance() != p.parent.is_some()
        })
        || world.occupation.state_garrison_coverage.len() != world.st.states.len()
        || world.occupation.garrison_template.len() != world.st.n_countries
        || world.occupation.garrison_manpower.len() != world.st.n_countries
        || world.occupation.garrison_equipment.len() != world.st.n_countries
        || world.occupation.state_resistance.iter().any(|&v| v > 10_000)
        || world.occupation.garrison_template.iter().enumerate().any(|(c, &id)| {
            world
                .training_state
                .templates
                .get(c)
                .is_none_or(|ts| (!ts.is_empty() && id as usize >= ts.len()) || ts.get(id as usize).is_some_and(|t| t.mixed_armor()))
        })
        || world.occupation.garrison_manpower.iter().any(|&v| v < 0)
        || world.occupation.garrison_equipment.iter().flatten().any(|&v| v < 0)
    {
        return Err(save::SaveError::Invalid("存档的抵抗或驻军数据无效".into()));
    }
    if !world.wars.fits(world.st.n_countries) {
        return Err(save::SaveError::GameDataMismatch("存档的国家外交表与当前游戏不符".into()));
    }
    if world.diplomacy.military_access.iter().any(|&(a, b)| a as usize >= world.st.n_countries || b as usize >= world.st.n_countries)
        || world.diplomacy.non_aggression.iter().any(|&(a, b, until, signed)| {
            a as usize >= world.st.n_countries || b as usize >= world.st.n_countries || a >= b || signed > until
        })
        || world
            .diplomacy
            .non_aggression
            .iter()
            .enumerate()
            .any(|(i, p)| world.diplomacy.non_aggression.get(i + 1..).is_some_and(|rest| rest.iter().any(|q| (p.0, p.1) == (q.0, q.1))))
        || world
            .diplomacy
            .pending_diplomacy
            .iter()
            .any(|r| r.from as usize >= world.st.n_countries || r.to as usize >= world.st.n_countries)
        || world
            .diplomacy
            .diplomacy_outcomes
            .iter()
            .any(|r| r.from as usize >= world.st.n_countries || r.to as usize >= world.st.n_countries)
        || world.session.human_country.is_some_and(|c| c as usize >= world.st.n_countries)
    {
        return Err(save::SaveError::GameDataMismatch("存档的外交关系与当前游戏不符".into()));
    }
    load_rebuild::rebuild_after_validation(world);
    Ok(())
}

/// The simulation part of the save: everything after the header and the data
/// configuration, so cosmetic data (localisation, art) never changes it.
pub(crate) fn simulation_digest(world: &World) -> u64 {
    let mut w = world.clone();
    normalize_for_save(&mut w);
    let bytes = fingerprint_bytes(&mut w, crate::sim::save_state::sections::state_all);
    let skip = fingerprint_bytes(&mut w, state_data_configuration).len();
    digest(bytes.get(skip..).unwrap_or(&[]))
}

/// Header plus `section` in save format, written even where the world fails save validation.
fn fingerprint_bytes(w: &mut World, section: impl FnOnce(&mut World, &mut Bin)) -> Vec<u8> {
    let mut b = Bin::digest_writer();
    b.header(&mut crate::save::Header::default());
    section(w, &mut b);
    b.written().unwrap_or_default()
}

#[path = "save_state/load_rebuild.rs"]
mod load_rebuild;
#[path = "save_state/sections.rs"]
pub(crate) mod sections;
