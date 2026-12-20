//! Existing supply, agency, cipher and advisor commands exposed to the player protocol.
use super::Action;
use crate::sim::CountryId;
use crate::sim::{CipherAction, Command, World};
use serde_json::{Value, json};

pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    let command = match action {
        Action::SupplyHubMotorization { province, level } => {
            aoww_core::sim::hub_trucks::hub_motorization_check(w, CountryId(owner), *province, *level)?;
            Command::Economy(crate::sim::EconomyCommand::SetHubMotorization { owner: CountryId(owner), province: *province, level: *level })
        }
        Action::AgencyCreate => {
            aoww_core::sim::cmd_intelligence::can_create_agency(w, CountryId(owner))?;
            Command::Intelligence(crate::sim::IntelligenceCommand::CreateAgency { owner: CountryId(owner) })
        }
        Action::AgencyUpgrade { upgrade } => {
            let index = w.st.intel_data.upgrades.iter().position(|u| u.id == *upgrade).ok_or("unknown agency upgrade id")?;
            aoww_core::sim::cmd_intelligence::can_upgrade_agency(w, CountryId(owner), index)?;
            Command::Intelligence(crate::sim::IntelligenceCommand::UpgradeAgency { owner: CountryId(owner), upgrade: index })
        }
        Action::Cipher { target, action } => {
            let target =
                aoww_types::cast::to_u16(w.st.tags.iter().position(|t| t.eq_ignore_ascii_case(target)).ok_or("unknown cipher target")?);
            aoww_core::sim::cryptology::can_cipher_command(w, CountryId(owner), target, action)?;
            let action = match action.as_str() {
                "start" => CipherAction::Start,
                "stop" => CipherAction::Stop,
                "activate" => CipherAction::Activate,
                _ => return Err("cipher action must be start, stop, or activate".into()),
            };
            Command::Intelligence(crate::sim::IntelligenceCommand::Cipher { owner: CountryId(owner), target, action })
        }
        Action::AdvisorSet { character, advisor, seat } => {
            let index = w.people.character_data.characters.iter().position(|c| c.id == *character).ok_or("unknown character id")?;
            let Some(ch) = w.people.character_data.characters.get(index) else {
                return Err("unknown character id".into());
            };
            let role = ch.advisors.iter().position(|a| a.token == *advisor).ok_or("advisor role does not belong to this character")?;
            if let Some(reason) = aoww_core::sim::world_country::advisor_error(
                w,
                CountryId(owner),
                aoww_types::cast::to_u32(index),
                aoww_types::cast::to_u32(role),
                *seat,
            ) {
                return Err(reason.into());
            }
            Command::Country(crate::sim::CountryCommand::SetAdvisor {
                owner: CountryId(owner),
                character: aoww_types::cast::to_u32(index),
                advisor: aoww_types::cast::to_u32(role),
                seat: *seat,
            })
        }
        _ => return Err("unsupported administration action".into()),
    };
    // Refusals, including requests already in the requested state, come from
    // `World::try_apply_administration_command` when the runtime applies it.
    Ok(command)
}

pub(super) fn query(w: &World, owner: u16, topic: &str) -> Vec<Value> {
    match topic {
        "logistics_buildings" => crate::query::logistics::panel(&crate::query::RULES, w,owner).buildings.into_iter().map(|b|
            json!({"province":b.province,"state":b.state,"naval_base_built":b.naval_base_built,"naval_base_working":b.naval_base_working,
                "hub_built":b.hub_built,"hub_working":b.hub_working,"added_port_levels":b.added_port_levels,"added_hub_levels":b.added_hub_levels})).collect(),
        "unit_fuel" => crate::query::logistics::panel(&crate::query::RULES, w,owner).fuel.into_iter().map(|b|
            json!({"branch":if b.branch==0{"army"}else{"navy"},"unit_id":b.id,"province":b.province,
                "capacity_micro":b.capacity_micro,"stored_micro":b.stored_micro,"transferred_micro":b.transferred_micro,
                "consumed_micro":b.consumed_micro,"lost_micro":b.lost_micro,"last_refill_hour":b.last_refill_hour,
                "transferred_in_micro":b.transferred_in_micro,"transferred_out_micro":b.transferred_out_micro,"returned_micro":b.returned_micro,
                "last_consume_hour":b.last_consume_hour,"requested_hourly_micro":b.requested_hourly_micro,
                "fuel_per_mille":b.fuel_per_mille,"active":b.active,"route_available":b.route_available,"supply_per_mille":b.supply_per_mille})).collect(),
        "ship_fuel" => crate::query::logistics::panel(&crate::query::RULES, w,owner).ship_fuel.into_iter().map(ship_fuel_row).collect(),
        "supply_hubs" => (0..w.controller.len())
            .filter(|&p| aoww_core::sim::nuclear_strikes::supply_hub_level(w, aoww_types::cast::to_u32(p))>0 && w.controller.get(p) == Some(&aoww_types::CountryId(owner)))
            .map(|p| json!({"province":p,
                "level": if w.logistics.hub_motorization_owner.get(p).copied() == Some(owner) {
                    w.logistics.hub_motorization.get(p).copied().unwrap_or(0)
                } else {
                    0
                },
                "available":true})).collect(),
        "advisors" => w.people.character_data.characters.iter().enumerate()
            .filter(|(_, ch)| w.people.characters.get(owner as usize).is_some_and(|chars| chars.contains(&ch.id)))
            .flat_map(|(ci, ch)| ch.advisors.iter().enumerate().flat_map(move |(ai, a)| {
                (0..crate::characters::CharacterData::seat_count(&a.slot)).map(move |seat| {
                    let reason = aoww_core::sim::world_country::advisor_error(w, CountryId(owner), aoww_types::cast::to_u32(ci), aoww_types::cast::to_u32(ai), seat);
                    json!({"character":ch.id,"name":ch.name,"advisor":a.token,"slot":a.slot,"seat":seat,
                        "cost_hundredths":i64::from(aoww_core::sim::world_country::advisor_cost(w, CountryId(owner), a)) * 100,"appointed":w.politics.ideas.get(owner as usize).is_some_and(|ideas| ideas.contains(&a.token)),
                        "available":reason.is_none(),"reason":reason})
                })
            })).collect(),
        "intelligence" => {
            let agency = w.people.agency.get(owner as usize).and_then(Option::as_ref);
            let create = aoww_core::sim::cmd_intelligence::can_create_agency(w, CountryId(owner)).map_err(|error| error.to_string());
            let mut rows = vec![json!({"kind":"agency","created":agency.is_some_and(|a| a.created),
                "creating":agency.is_some_and(|a| !a.created),"creation_days":agency.map(|a| a.creation_days),
                "creation_days_required":w.st.defines.agency_creation_days,
                "factories_required":w.st.defines.agency_creation_factories,
                "available":create.is_ok(),"reason":create.err()})];
            rows.extend(w.st.intel_data.upgrades.iter().enumerate().map(|(i, upgrade)| {
                let allowed = aoww_core::sim::cmd_intelligence::can_upgrade_agency(w, CountryId(owner), i).map_err(|error| error.to_string());
                json!({"kind":"upgrade","id":upgrade.id,
                    "level":agency.and_then(|a| a.upgrades.iter().find(|(u,_)| *u as usize == i)).map_or(0,|(_,n)|*n),
                    "building":agency.is_some_and(|a| a.building.is_some_and(|(u,_)| u as usize == i)),
                    "factories_required":upgrade.factories_per_day,"available":allowed.is_ok(),"reason":allowed.err()})
            }));
            for (target, tag) in w.st.tags.iter().enumerate().filter(|&(t, _)| t != owner as usize && w.alive.get(t).copied().unwrap_or(false)) {
                let progress = agency.and_then(|a| a.ciphers.iter().find(|p| p.target as usize == target));
                for action in ["start", "stop", "activate"] {
                    let allowed = aoww_core::sim::cryptology::can_cipher_command(w, CountryId(owner), aoww_types::cast::to_u16(target), action).map_err(|error| error.to_string()).and_then(|()| {
                        if (action == "start" && progress.is_some_and(|p| p.working))
                            || (action == "stop" && progress.is_some_and(|p| !p.working)) {
                            Err("cipher already in the requested state".to_owned())
                        } else { Ok(()) }
                    });
                    rows.push(json!({"kind":"cipher","target":tag,"action":action,
                        "points":progress.map_or(0,|p|p.points),"required_points":aoww_core::sim::cryptology::cipher_strength(w, aoww_types::cast::to_u16(target)).saturating_mul(2),
                        "working":progress.is_some_and(|p|p.working),"active_days":progress.map_or(0,|p|p.active_days),
                        "available":allowed.is_ok(),"reason":allowed.err()}));
                }
            }
            rows
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "administration_unit_tests.rs"]
mod tests;

fn ship_fuel_row(b: crate::view::logistics::ShipFuelView) -> Value {
    json!({"ship":b.ship,
        "fuel_state":"measured",
        "province":b.province,"phase":b.phase.map(|p| p as u8),"capacity_micro":b.capacity_micro,"stored_micro":b.stored_micro,
        "transferred_micro":b.transferred_micro,"consumed_micro":b.consumed_micro,"lost_micro":b.lost_micro,
        "transferred_in_micro":b.transferred_in_micro,"transferred_out_micro":b.transferred_out_micro,
        "returned_micro":b.returned_micro,"last_refill_hour":b.last_refill_hour,"last_consume_hour":b.last_consume_hour,
        "fuel_per_mille":b.fuel_per_mille,"active":b.active,"route_available":b.route_available,
        "supply_per_mille":b.supply_per_mille})
}

#[cfg(test)]
#[path = "administration_ship_fuel_projection_tests.rs"]
mod ship_fuel_projection_tests;
