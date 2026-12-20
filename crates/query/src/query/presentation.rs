//! Country display selections and military overview queries, without frontend dependencies.
pub use crate::model::map_selection::{
    capital_position, counter_country_count, faction_leave_allowed, first_country_at_war, fleet_orders, held_provinces, is_land,
    label_regions, map_label_regions, map_province_at, owned_unit_ids, units_at,
};
use aoww_types::CountryId;

use crate::view::Snapshot;
use crate::view::presentation::*;
use aoww_data::world_data::ScenarioCatalog;
use aoww_types::NONE;
use aoww_world::World;
use aoww_world::types::AirWingType;

pub fn country_appearance(w: &World, country: u16) -> Option<CountryAppearance> {
    let original = w.st.tags.get(country as usize)?;
    let ideology = *w.politics.ideology.get(country as usize)? as usize;
    let party = aoww_data::world_data::PARTIES.get(ideology).copied()?.to_owned();
    let cosmetic = aoww_world::inspection::cosmetic_tag(w, CountryId(country));
    let mut name_keys = Vec::new();
    let mut flag_paths = Vec::new();
    for tag in cosmetic.into_iter().chain(std::iter::once(original.as_str())) {
        name_keys.extend([format!("{tag}_{party}"), tag.to_owned()]);
        flag_paths.extend([format!("gfx/flags/{tag}_{party}.tga"), format!("gfx/flags/{tag}.tga")]);
    }
    Some(CountryAppearance {
        country,
        original_tag: original.clone(),
        cosmetic_tag: cosmetic.map(str::to_owned),
        party,
        name_keys,
        flag_paths,
        flag_cache_key: format!("{original}|{}|{ideology}", cosmetic.unwrap_or("")),
        ui_color: aoww_world::inspection::country_ui_color(w, CountryId(country)),
    })
}

pub fn country_appearances(w: &World) -> Vec<CountryAppearance> {
    (0..aoww_types::cast::to_u16(w.st.n_countries)).filter_map(|c| country_appearance(w, c)).collect()
}

pub fn initial_country_name_keys(data: &dyn ScenarioCatalog) -> Vec<(String, Option<String>)> {
    data.countries()
        .iter()
        .zip(data.history())
        .map(|(c, h)| (c.tag.clone(), h.ruling_party.as_ref().map(|p| format!("{}_{p}", c.tag))))
        .collect()
}

pub fn initial_country_party<'a>(data: &'a dyn ScenarioCatalog, tag: &str) -> Option<&'a String> {
    data.tag(tag).and_then(|c| data.history().get(c as usize).and_then(|h| h.ruling_party.as_ref()))
}

pub fn country_catalog_tags(data: &dyn ScenarioCatalog) -> Vec<String> {
    data.countries().iter().map(|c| c.tag.clone()).collect()
}

pub fn country_catalog_id(data: &dyn ScenarioCatalog, tag: &str) -> Option<u16> {
    data.tag(tag)
}

pub fn province_description(
    bindings: &crate::Bindings,
    w: &World,
    snap: &Snapshot,
    data: &dyn ScenarioCatalog,
    province_states: &[u32],
    player: u16,
    province: u32,
) -> ProvinceDescription {
    let p = province as usize;
    let state_id = province_states.get(p).filter(|&&s| s != u32::MAX).and_then(|&s| data.states().get(s as usize).map(|st| st.id));
    let controller = snap.controller.get(p).copied().unwrap_or(NONE);
    ProvinceDescription {
        terrain_key: w.st.map.defs.get(p).map_or_else(String::new, |d| d.terrain.clone()),
        state_id,
        controller_tag: (controller != NONE).then(|| data.countries().get(controller as usize).map(|c| c.tag.clone())).flatten(),
        divisions: province_division_count(bindings, w, snap, player, province),
    }
}

pub fn appearance_changed(w: &World, tags: &[Option<String>], ideologies: &[aoww_country::politics::Ideology]) -> bool {
    tags != w.politics.cosmetic_tags || ideologies != w.politics.ideology
}

pub fn appearance_identity(w: &World) -> (Vec<Option<String>>, Vec<aoww_country::politics::Ideology>) {
    (w.politics.cosmetic_tags.clone(), w.politics.ideology.clone())
}

pub fn selection_order_target(
    w: &World,
    snap: &Snapshot,
    data: &dyn ScenarioCatalog,
    province_states: &[u32],
    player: u16,
    target: u32,
    control: bool,
) -> Option<SelectionOrderTarget> {
    if target == 0 || !w.st.is_land(target as usize) {
        return None;
    }
    let enemy = snap.controller.get(target as usize).copied().unwrap_or(NONE);
    Some(if control && enemy != NONE && enemy != player {
        SelectionOrderTarget::Front { enemy, country_tag: data.countries().get(enemy as usize).map_or_else(String::new, |c| c.tag.clone()) }
    } else {
        let state = province_states.get(target as usize).copied().unwrap_or(u32::MAX);
        SelectionOrderTarget::Move { state_id: data.states().get(state as usize).map(|s| s.id) }
    })
}

pub fn map_context_actions(w: &World, snap: &Snapshot, province_states: &[u32], player: u16, province: u32) -> Vec<MapContextAction> {
    use MapContextAction::*;
    let p = province as usize;
    let mut out = vec![State];
    if snap.units.iter().any(|u| u.owner == player && u.loc == province) {
        out.push(Select);
    }
    let state = province_states.get(p).copied().unwrap_or(u32::MAX) as usize;
    if crate::query::app::state_held_by(w, state, player) {
        out.push(Build);
    }
    let controller = snap.controller.get(p).copied().unwrap_or(NONE);
    if !aoww_sim_land::battle_plan::plans_through(w, CountryId(player), province).is_empty() {
        out.push(DeletePlan);
    }
    if controller != NONE && controller != player {
        out.push(Country);
        if snap.diplo.get(controller as usize).is_some_and(|f| f & aoww_world::types::diplo::CAN_DECLARE != 0) {
            out.push(Declare);
        }
    }
    out.push(Center);
    out
}

pub fn border_preview(
    w: &World,
    player: u16,
    province: u32,
    partial: bool,
    previous_enemy: Option<u16>,
    drag_anchor: Option<u32>,
) -> Option<BorderPreview> {
    let (hover_enemy, p) = crate::query::app::plan_target(w, player, province)?;
    let enemy = if partial { previous_enemy.unwrap_or(hover_enemy) } else { hover_enemy };
    let anchor = if partial { drag_anchor.unwrap_or(p) } else { p };
    Some(BorderPreview {
        enemy,
        path: aoww_sim_land::battle_plan::border_plan_path(w, CountryId(player), enemy, anchor, partial.then_some(p)),
    })
}

pub fn plan_path(w: &World, points: &[u32]) -> Option<Vec<u32>> {
    aoww_sim_land::battle_plan::plan_path(w, points)
}

pub fn navy_air_panel(w: &World, player: u16) -> NavyAirView {
    let fleets = w
        .naval
        .fleet_registry
        .fleets
        .iter()
        .filter(|f| f.owner == player)
        .map(|f| FleetView {
            id: f.id,
            name: w.naval.fleets.get(&f.id).and_then(|&id| w.naval.runtime.fleet(id)).map(|f| f.name.clone()),
            mission: f.mission,
            capitals: f.capitals,
            screens: f.screens,
            submarines: f.submarines,
        })
        .collect();
    let wings: Vec<_> = w
        .air
        .wings
        .iter()
        .filter(|wing| wing.owner == player)
        .map(|wing| WingView {
            id: wing.id,
            name: aoww_sim_naval_air::air_wing_names::air_wing_name(w, wing.id).map(str::to_owned),
            wing_type: wing.wing_type,
            count: wing.count,
        })
        .collect();
    let planes = wings.iter().map(|w| w.count).sum();
    NavyAirView { fleets, wings, planes }
}

pub fn air_operation(bindings: &crate::Bindings, w: &World, wing: &aoww_world::types::AirWing) -> AirOperationAssessment {
    let a = aoww_sim_naval_air::air_operations::air_mission_assessment(w, bindings.naval_air, wing);
    AirOperationAssessment {
        blocked: a.blocked,
        coverage: a.coverage,
        weather: a.weather,
        night_fraction: a.night_fraction,
        night_effect: a.night_effect,
        efficiency: a.efficiency,
        sorties: a.sorties,
    }
}

pub const DOCTRINE_FOLDERS: &[&str] = &["land", "naval", "air", "special_forces"];

pub fn doctrine_panel(bindings: &crate::Bindings, w: &World, player: u16, folder: usize) -> DoctrineView {
    let chosen = w.research.doctrines.grand_doctrines.get(player as usize).map(Vec::as_slice).unwrap_or(&[]);
    let node = |n: &aoww_data::doctrines::DoctrineNode| DoctrineNodeView {
        id: n.id.clone(),
        name_key: n.name_key.clone(),
        icon: n.icon.clone(),
        chosen: chosen.contains(&n.id),
    };
    let adopted = DOCTRINE_FOLDERS
        .iter()
        .map(|folder| chosen.iter().find_map(|id| w.st.doctrine_data.nodes.get(id).filter(|n| n.folder == *folder).map(&node)))
        .collect();
    let folder = folder.min(DOCTRINE_FOLDERS.len().saturating_sub(1));
    let name = DOCTRINE_FOLDERS.get(folder).copied().unwrap_or("");
    let choices =
        w.st.doctrine_data.nodes.values().filter(|n| n.folder == name && n.track.is_empty() && n.sub_tracks.is_empty()).map(node).collect();
    let banks = w
        .research
        .doctrines
        .doctrine_mastery_banks
        .iter()
        .filter(|b| b.owner == player && b.milli > 0)
        .filter(|b| w.st.doctrine_data.nodes.get(&b.grand).is_some_and(|n| n.folder == name))
        .map(|b| DoctrineBankView {
            track: b.track.clone(),
            reserve_milli: b.milli,
            withdrawable_milli: aoww_sim_politics::branch_doctrine_mastery::doctrine_mastery_bank_withdrawable(
                w,
                bindings.politics,
                CountryId(player),
                &b.track,
            ),
        })
        .collect();
    let mut sub_choices = Vec::new();
    let mut tracks = std::collections::BTreeSet::new();
    for grand in chosen.iter().filter_map(|id| w.st.doctrine_data.nodes.get(id)).filter(|n| n.folder == name) {
        tracks.extend(grand.tracks.iter().cloned());
    }
    for track in tracks {
        for sub in w.st.doctrine_data.nodes.values().filter(|n| n.supports_track(&track)) {
            let progress = w
                .research
                .doctrines
                .doctrine_progress
                .get(player as usize)
                .into_iter()
                .flatten()
                .find(|p| p.track == track && p.sub == sub.id);
            sub_choices.push(DoctrineSubView {
                track: track.clone(),
                doctrine: sub.id.clone(),
                name_key: sub.name_key.clone(),
                chosen: progress.is_some(),
                selectable: aoww_sim_politics::doctrine_progress::sub_doctrine_check(
                    w,
                    bindings.politics,
                    CountryId(player),
                    &track,
                    &sub.id,
                    true,
                )
                .is_ok(),
                xp_cost: sub.xp_cost.max(0),
                xp_type: sub.xp_type.clone(),
                mastery_milli: progress.map_or(0, |p| p.mastery),
                unlocked: progress.map_or(0, |p| p.unlocked),
                rewards: sub.rewards.len(),
                completed: progress.is_some_and(|p| p.milestone),
            });
        }
    }
    sub_choices.sort_by(|a, b| (&a.track, &a.doctrine).cmp(&(&b.track, &b.doctrine)));
    DoctrineView { adopted, folder, choices, banks, sub_choices }
}

pub fn peace_pending(w: &World, player: u16) -> Option<&aoww_world::state::peace::PeacePending> {
    w.war.peace_pending.iter().find(|p| p.participants.iter().any(|x| x.country == player && !x.done) && p.deadline > w.day)
}

pub fn peace_panel(bindings: &crate::Bindings, w: &World, player: u16) -> Option<PeaceView> {
    let p = peace_pending(w, player)?;
    Some(PeaceView {
        defeated: p.defeated,
        appearance: country_appearance(w, p.defeated),
        remaining_days: p.deadline.saturating_sub(w.day),
        turn: p.turn,
        participants: p
            .participants
            .iter()
            .map(|x| PeaceParticipantView {
                country: w.st.tags.get(x.country as usize).cloned().unwrap_or_default(),
                contribution: x.contribution,
                allocation: x.allocation,
                granted: x.granted,
                spent: x.spent,
                available: x.available(),
                submitted: x.submitted,
                done: x.done,
            })
            .collect(),
        submit_reason: (bindings.peace_validate_command)(
            w,
            &aoww_commands::Command::Peace(aoww_commands::PeaceCommand::PeaceSubmit { owner: CountryId(player), defeated: p.defeated }),
        )
        .err()
        .map(|error| error.to_string()),
        done_reason: (bindings.peace_validate_command)(
            w,
            &aoww_commands::Command::Peace(aoww_commands::PeaceCommand::PeaceDone { owner: CountryId(player), defeated: p.defeated }),
        )
        .err()
        .map(|error| error.to_string()),
        states: p
            .states
            .iter()
            .map(|&state| {
                let i = state as usize;
                let mut demands = Vec::new();
                for action in [
                    aoww_world::state::peace::PeaceAction::Take,
                    aoww_world::state::peace::PeaceAction::Puppet,
                    aoww_world::state::peace::PeaceAction::Liberate,
                ] {
                    let recipients: Vec<_> = if action == aoww_world::state::peace::PeaceAction::Take {
                        vec![player]
                    } else {
                        (0..aoww_types::cast::to_u16(w.st.n_countries)).collect()
                    };
                    for recipient in recipients {
                        if let Some(cost) =
                            aoww_sim_politics::peace::peace_cost(w, bindings.politics, p.defeated, player, state, recipient, action)
                        {
                            let command = aoww_commands::Command::Peace(aoww_commands::PeaceCommand::PeaceDemand {
                                owner: CountryId(player),
                                defeated: p.defeated,
                                state,
                                recipient,
                                action,
                            });
                            demands.push(PeaceDemandView {
                                recipient,
                                recipient_tag: w.st.tags.get(recipient as usize).cloned().unwrap_or_default(),
                                action,
                                cost,
                                reason: (bindings.peace_validate_command)(w, &command).err().map(|error| error.to_string()),
                            });
                        }
                    }
                }
                PeaceStateView {
                    index: i,
                    state_id: w.st.states.get(i).map_or(0, |s| s.id),
                    civilian: w.buildings.state_civ.get(i).copied().unwrap_or(0),
                    military: w.buildings.state_mil.get(i).copied().unwrap_or(0),
                    dockyards: w.buildings.state_dock.get(i).copied().unwrap_or(0),
                    demands,
                    bids: p
                        .bids
                        .iter()
                        .filter(|b| b.state == state)
                        .map(|b| PeaceBidView {
                            bidder: w.st.tags.get(b.bidder as usize).cloned().unwrap_or_default(),
                            recipient: w.st.tags.get(b.recipient as usize).cloned().unwrap_or_default(),
                            action: b.action,
                            cost: b.cost,
                            contests: b.contests,
                            settled: b.settled,
                        })
                        .collect(),
                    can_withdraw: (bindings.peace_validate_command)(
                        w,
                        &aoww_commands::Command::Peace(aoww_commands::PeaceCommand::PeaceWithdraw {
                            owner: CountryId(player),
                            defeated: p.defeated,
                            state,
                        }),
                    )
                    .is_ok(),
                }
            })
            .collect(),
    })
}

fn military_country(bindings: &crate::Bindings, w: &World, snap: &Snapshot, player: u16, c: u16) -> Option<CountryMilitaryView> {
    use aoww_intel::visibility::IntelCountKind;
    let appearance = country_appearance(w, c)?;
    let (civ, mil) = snap.factories.get(c as usize).copied().unwrap_or((0, 0));
    Some(CountryMilitaryView {
        appearance,
        divisions: aoww_sim_intel::intel_visibility::country_intel_count(
            bindings.intel,
            w,
            player,
            c,
            IntelCountKind::Divisions,
            snap.units.iter().filter(|u| u.owner == c).count() as u64,
        ),
        factories: aoww_sim_intel::intel_visibility::country_intel_count(
            bindings.intel,
            w,
            player,
            c,
            IntelCountKind::Production,
            aoww_types::cast::to_u64(civ.saturating_add(mil).max(0)),
        ),
    })
}

pub fn faction_panel(
    bindings: &crate::Bindings,
    w: &World,
    snap: &Snapshot,
    data: &dyn aoww_data::world_data::ScenarioCatalog,
    player: u16,
) -> Option<FactionView> {
    let leader = snap.faction_leader.get(player as usize).copied().flatten()?;
    Some(FactionView {
        leader,
        appearance: country_appearance(w, leader),
        history_name: data.history().get(leader as usize).and_then(|h| h.faction.clone()),
        members: (0..aoww_types::cast::to_u16(snap.faction_leader.len()))
            .filter(|&c| snap.faction_leader.get(c as usize).copied().flatten() == Some(leader))
            .filter_map(|c| military_country(bindings, w, snap, player, c))
            .collect(),
        theater_management: (player == leader && w.st.installed_dlcs.contains("Thunder at Our Gates")).then(|| {
            let commanders =
                aoww_sim_politics::faction_theaters::faction_theater_commander_choices(w, bindings.politics, CountryId(player));
            crate::view::presentation::FactionTheaterManagementView {
                initiative: aoww_sim_politics::faction_theaters::faction_initiative_balance(w, CountryId(player)).unwrap_or(0.0),
                commanders,
                regions: data.regions().regions.iter().map(|r| (r.id, r.name.clone())).collect(),
                appointments: aoww_sim_politics::faction_theaters::faction_theater_rows(w, leader)
                    .into_iter()
                    .map(|r| (r.id, r.commander, r.members, r.regions))
                    .collect(),
            }
        }),
    })
}

pub fn war_panel(bindings: &crate::Bindings, w: &World, snap: &Snapshot, player: u16) -> Option<WarView> {
    let enemies: Vec<_> = w.wars.enemies(player).collect();
    if enemies.is_empty() {
        return None;
    }
    let leader = snap.faction_leader.get(player as usize).copied().flatten();
    let mut own: Vec<_> = (0..aoww_types::cast::to_u16(snap.faction_leader.len()))
        .filter(|&c| leader.is_some_and(|l| snap.faction_leader.get(c as usize).copied().flatten() == Some(l)))
        .collect();
    if !own.contains(&player) {
        own.insert(0, player);
    }
    let rows = |countries: &[u16]| countries.iter().filter_map(|&c| military_country(bindings, w, snap, player, c)).collect::<Vec<_>>();
    let own = rows(&own);
    let enemy_rows = rows(&enemies);
    Some(WarView {
        first_enemy: enemies.first().and_then(|&e| country_appearance(w, e)),
        enemy_count: enemies.len(),
        own_divisions: aoww_intel::visibility::IntelCount::sum(own.iter().map(|c| c.divisions.clone())),
        enemy_divisions: aoww_intel::visibility::IntelCount::sum(enemy_rows.iter().map(|c| c.divisions.clone())),
        own,
        enemies: enemy_rows,
    })
}

pub fn province_division_count(
    bindings: &crate::Bindings,
    w: &World,
    snap: &Snapshot,
    player: u16,
    province: u32,
) -> aoww_intel::visibility::IntelCount {
    use aoww_intel::visibility::IntelCount;
    use aoww_intel::visibility::IntelCountKind;
    if !crate::query::app::province_flags(w, snap, player, true).get(province as usize).is_some_and(|f| f & 1 != 0) {
        return IntelCount::Unknown;
    }
    let mut owners = std::collections::BTreeMap::<u16, u64>::new();
    for unit in snap.units.iter().filter(|u| u.loc == province) {
        *owners.entry(unit.owner).or_default() += 1;
    }
    if owners.is_empty() {
        return snap.controller.get(province as usize).map_or(IntelCount::Unknown, |&owner| {
            aoww_world::state_of_province(w, province).map_or_else(
                || aoww_sim_intel::intel_visibility::country_intel_count(bindings.intel, w, player, owner, IntelCountKind::Divisions, 0),
                |state| {
                    aoww_sim_intel::intel_visibility::state_intel_count(
                        bindings.intel,
                        w,
                        player,
                        owner,
                        state,
                        IntelCountKind::Divisions,
                        0,
                    )
                },
            )
        });
    }
    IntelCount::sum(owners.into_iter().map(|(owner, count)| {
        aoww_world::state_of_province(w, province).map_or_else(
            || aoww_sim_intel::intel_visibility::country_intel_count(bindings.intel, w, player, owner, IntelCountKind::Divisions, count),
            |state| {
                aoww_sim_intel::intel_visibility::state_intel_count(
                    bindings.intel,
                    w,
                    player,
                    owner,
                    state,
                    IntelCountKind::Divisions,
                    count,
                )
            },
        )
    }))
}
pub fn visible_counters(bindings: &crate::Bindings, w: &World, snap: &Snapshot, flags: &[u32], player: u16) -> Vec<CounterView> {
    use aoww_intel::visibility::IntelCount;
    use aoww_intel::visibility::IntelCountKind;
    // A map visibility/contact grants presence, never an enemy's health bars.
    // Group by the actual unit owner, rather than attributing visiting allies to
    // the province controller and leaking their strength through own territory.
    let visible = crate::query::app::province_flags(w, snap, player, true);
    let mut stacks = std::collections::BTreeMap::<(u32, u16), (u32, u64, u64, Option<aoww_world::types::DivisionKind>)>::new();
    let mut kind_visible = std::collections::BTreeMap::<u16, bool>::new();
    for unit in &snap.units {
        let p = unit.loc as usize;
        if unit.owner != player && (!visible.get(p).is_some_and(|f| f & 1 != 0) || !flags.get(p).is_some_and(|f| f & 1 != 0)) {
            continue;
        }
        let kind = (unit.owner == player
            || *kind_visible.entry(unit.owner).or_insert_with(|| {
                aoww_sim_intel::intel_visibility::country_intel_capabilities(bindings.intel, w, player, unit.owner).basic_templates
            }))
        .then_some(unit.kind);
        let row = stacks.entry((unit.loc, unit.owner)).or_insert((0, 0, 0, kind));
        if row.3 != kind {
            row.3 = None;
        }
        row.0 += 1;
        row.1 += unit.strength as u64;
        row.2 += unit.org as u64;
    }
    stacks
        .into_iter()
        .map(|((province, country), (count, strength, org, kind))| CounterView {
            kind,
            province: province as usize,
            country,
            count: if country == player {
                IntelCount::Exact(count as u64)
            } else {
                aoww_world::state_of_province(w, province).map_or_else(
                    || {
                        aoww_sim_intel::intel_visibility::country_intel_count(
                            bindings.intel,
                            w,
                            player,
                            country,
                            IntelCountKind::Divisions,
                            count as u64,
                        )
                    },
                    |state| {
                        aoww_sim_intel::intel_visibility::state_intel_count(
                            bindings.intel,
                            w,
                            player,
                            country,
                            state,
                            IntelCountKind::Divisions,
                            count as u64,
                        )
                    },
                )
            },
            strength: (country == player).then_some(strength as f32 / count as f32 / 1000.0),
            org: (country == player).then_some(org as f32 / count as f32 / 1000.0),
        })
        .collect()
}

pub fn military_reserves(w: &World, player: u16) -> aoww_world::types::Reserves {
    aoww_sim_naval_air::air_navy::reserves(w).get(player as usize).copied().unwrap_or_default()
}

pub fn air_missions(wing_type: aoww_world::types::AirWingType) -> &'static [(u8, aoww_world::types::AirMission)] {
    use aoww_world::types::AirMission::*;
    use aoww_world::types::AirWingType;
    match wing_type {
        AirWingType::Fighter => &[(0, None), (1, AirSuperiority), (2, Interception), (9, Training), (12, NavalKamikaze)],
        AirWingType::CAS => &[
            (0, None),
            (3, CloseAirSupport),
            (7, PortStrike),
            (8, NavalStrike),
            (9, Training),
            (12, NavalKamikaze),
            (13, NavalMineLaying),
            (14, NavalMineSweeping),
        ],
        AirWingType::StrategicBomber => {
            &[(0, None), (4, StrategicBombing), (5, LogisticsStrike), (9, Training), (13, NavalMineLaying), (14, NavalMineSweeping)]
        }
        AirWingType::Transport => &[(0, None), (6, AirSupply)],
        AirWingType::Scout => &[(0, None), (10, Recon), (11, NavalPatrol)],
    }
}

/// Actual model capabilities, independent of whether a region is selected.
pub fn air_wing_missions(bindings: &crate::Bindings, w: &World, id: u32) -> Vec<(u8, aoww_world::types::AirMission)> {
    use aoww_world::types::AirMission::*;
    let Some(wing) = w.air.wings.iter().find(|wing| wing.id == id) else {
        return Vec::new();
    };
    [
        (0, None),
        (1, AirSuperiority),
        (2, Interception),
        (3, CloseAirSupport),
        (4, StrategicBombing),
        (5, LogisticsStrike),
        (6, AirSupply),
        (7, PortStrike),
        (8, NavalStrike),
        (9, Training),
        (10, Recon),
        (11, NavalPatrol),
        (12, NavalKamikaze),
        (13, NavalMineLaying),
        (14, NavalMineSweeping),
    ]
    .into_iter()
    .filter(|&(_, mission)| {
        if mission == NavalKamikaze && !aoww_world::country_rule(w, wing.owner, "can_use_kamikaze_pilots").unwrap_or(false) {
            return false;
        }
        mission == None
            || aoww_sim_naval_air::aircraft_designs::aircraft_wing_mission_supported(
                w,
                bindings.naval_air,
                &aoww_world::types::AirWing { mission, ..*wing },
            )
            .unwrap_or_else(|| air_missions(wing.wing_type).iter().any(|&(_, m)| m == mission))
    })
    .collect()
}

pub fn naval_missions() -> &'static [(u8, aoww_world::types::NavalMission)] {
    use aoww_world::types::NavalMission::*;
    &[
        (0, Hold),
        (1, Patrol),
        (2, StrikeForce),
        (3, ConvoyEscort),
        (4, ConvoyRaiding),
        (5, NavalInvasionSupport),
        (6, Training),
        (7, MineLaying),
        (8, MineSweeping),
    ]
}

/// Yard operations expose copied display facts; the GUI never reads naval runtime state.
pub fn naval_yard(bindings: &crate::Bindings, w: &World, owner: u16) -> NavalYardView {
    let repairs: std::collections::BTreeMap<_, _> =
        aoww_sim_naval_air::naval_construction::naval_repair_projection(w, bindings.naval_air, CountryId(owner))
            .into_iter()
            .map(|(id, n, status)| (id, (n, status)))
            .collect();
    let positions: std::collections::BTreeMap<_, _> =
        crate::query::app::naval_ship_positions(bindings, w, owner).into_iter().map(|row| (row.ship, row)).collect();
    NavalYardView {
        dockyards: aoww_sim_naval_air::naval_construction::work_orders::naval_dockyard_counts(w).get(owner as usize).copied().unwrap_or(0),
        daily_used: w.naval.dockyards_used.get(owner as usize).copied().unwrap_or(0),
        repair_limit: aoww_sim_naval_air::naval_construction::work_orders::naval_repair_limit(w, CountryId(owner)),
        ports: (0..w.controller.len())
            .filter_map(|p| {
                let capacity = aoww_sim_naval_air::naval_construction::work_orders::naval_port_capacity(
                    w,
                    bindings.naval_air,
                    CountryId(owner),
                    aoww_types::cast::to_u32(p),
                );
                (capacity > 0).then_some((aoww_types::cast::to_u32(p), capacity))
            })
            .collect(),
        designs: aoww_sim_naval_air::naval_construction::work_orders::naval_design_choices(w, bindings.naval_air, CountryId(owner))
            .into_iter()
            .map(|(hull, variant, name, cost, max_dockyards)| NavalDesignView { hull, variant, name, cost, max_dockyards })
            .collect(),
        work: w
            .naval
            .work
            .iter()
            .filter(|q| q.owner == owner)
            .map(|q| NavalWorkView {
                id: q.id,
                ship: q.ship,
                hull: q.hull.clone(),
                variant: q.variant.clone(),
                name: q.name.clone(),
                port: q.port,
                dockyards: q.dockyards,
                allocated: q.allocated,
                progress: q.progress,
                cost: q.cost,
                paused: q.paused,
                status: q.status.clone(),
            })
            .collect(),
        ships: w
            .naval
            .runtime
            .active_ships()
            .filter(|s| s.owner == owner)
            .map(|s| NavalShipView {
                id: s.id.0,
                name: s.name.clone(),
                hull: s.hull.clone(),
                variant: s.variant.as_ref().map(|(_, v)| v.clone()),
                hp: s.hp,
                hp_max: s.hp_max,
                port: s.home_port,
                status: positions
                    .get(&s.id.0)
                    .filter(|row| row.transfer_kind.is_some() || row.status == "unknown")
                    .map_or_else(|| repairs.get(&s.id.0).map_or_else(|| "ready".into(), |(_, s)| s.clone()), |row| row.status.into()),
                repair_paused: w.naval.repair_paused.contains(&s.id.0),
                repair_dockyards: repairs.get(&s.id.0).map_or(0, |(n, _)| *n),
                experience: s.experience,
                experience_level: aoww_sim_naval_air::naval_ships::naval_ship_experience_level(w, s.id.0).unwrap_or_default(),
                training_max: aoww_sim_naval_air::naval_ships::naval_training_experience_cap(w),
                support: {
                    let effects = aoww_sim_naval_air::naval_support::naval_ship_support_info(w, bindings.naval_air, s.id.0);
                    let design =
                        aoww_sim_naval_air::naval_construction::designs::resolve_naval_service_design_with_host(w, bindings.naval_air, s)
                            .map_err(aoww_commands::CommandError::from)
                            .ok();
                    NavalShipSupportView {
                        organisation: aoww_sim_naval_air::naval_condition::naval_ship_organisation(w, bindings.naval_air, s.id.0),
                        sources: aoww_sim_naval_air::naval_support::naval_ship_support_sources(w, bindings.naval_air, s.id.0),
                        general_ratio: effects.general_ratio,
                        repair_ratio: effects.repair_ratio,
                        recovery_refusal: aoww_sim_naval_air::naval_repair_return::naval_support_recovery_refusal(
                            w,
                            bindings.naval_air,
                            s.id.0,
                        )
                        .map(str::to_owned),
                        source_refusal: aoww_sim_naval_air::naval_support::naval_ship_has_support_actor(w, s.id.0)
                            .then(|| aoww_sim_naval_air::naval_support::naval_support_catalog_refusal(w))
                            .flatten(),
                        general_capacity: design.as_ref().map_or(0.0, |d| d.stats.naval_general_support),
                        repair_capacity: design.as_ref().map_or(0.0, |d| d.stats.naval_repair_support),
                        crew: aoww_sim_naval_air::naval_support::naval_support_crew(w, s.id.0),
                    }
                },
            })
            .collect(),
    }
}

fn carrier_air_base(bindings: &crate::Bindings, w: &World, ship: u64) -> CarrierAirBaseView {
    let capacity = aoww_sim_naval_air::carrier_aircraft::carrier_deck_capacity(w, bindings.naval_air, ship);
    let location = aoww_sim_naval_air::carrier_aircraft::carrier_location(w, bindings.naval_air, ship);
    let owner = w.naval.runtime.ship(aoww_navy::naval_ship_runtime::ShipId(ship)).map(|s| s.owner);
    CarrierAirBaseView {
        naval_combat_air: aoww_sim_naval_air::carrier_aircraft::carrier_naval_air_capable(w, bindings.naval_air, ship),
        mega_carrier: aoww_sim_naval_air::carrier_platforms::mega_carrier_platform(w, bindings.naval_air, ship),
        generic_sortie: owner.and_then(|c| {
            aoww_sim_naval_air::carrier_sortie_modifiers::carrier_sortie_modifiers(
                w,
                bindings.naval_air,
                CountryId(c),
                ship,
                AirWingType::CAS,
            )
        }),
        fighter_sortie: owner.and_then(|c| {
            aoww_sim_naval_air::carrier_sortie_modifiers::carrier_sortie_modifiers(
                w,
                bindings.naval_air,
                CountryId(c),
                ship,
                AirWingType::Fighter,
            )
        }),
        ship,
        name: w.naval.runtime.ship(aoww_navy::naval_ship_runtime::ShipId(ship)).map_or_else(|| format!("#{ship}"), |s| s.name.clone()),
        capacity,
        planes: aoww_sim_naval_air::carrier_aircraft::carrier_deck_planes(w, ship),
        province: location.as_ref().map(|l| l.province),
        available: capacity > 0 && location.is_some(),
        embark_blocked: None,
        offensive_stance: aoww_sim_naval_air::carrier_battle::carrier_battle_deck(w, ship)
            .and_then(|r| r.stance)
            .unwrap_or(w.st.defines.carrier_battle.default_stance),
        stance_choices: if aoww_sim_naval_air::carrier_aircraft::carrier_naval_air_capable(w, bindings.naval_air, ship) {
            w.st.defines.carrier_battle.offensive_ratios.iter().enumerate().map(|(i, &ratio)| (aoww_types::cast::to_u8(i), ratio)).collect()
        } else {
            Vec::new()
        },
        last_cycle_hour: aoww_sim_naval_air::carrier_battle::carrier_battle_deck(w, ship).and_then(|r| r.last_cycle_hour),
        cycle_hours: w.st.defines.carrier_battle.combat_delay,
        last_sorties: aoww_sim_naval_air::carrier_battle::carrier_battle_deck(w, ship).map_or(0, |r| r.sorties),
        last_air_losses: aoww_sim_naval_air::carrier_battle::carrier_battle_deck(w, ship).map_or(0, |r| r.air_losses),
        last_fuel_used: aoww_sim_naval_air::carrier_battle::carrier_battle_deck(w, ship).map_or(0, |r| r.fuel_used),
        air_damage: w
            .naval
            .battles
            .iter()
            .flat_map(|r| &r.hits)
            .filter(|hit| hit.attacker.0 == ship && hit.weapon == aoww_navy::naval_ship_combat::WeaponKind::CarrierAirStrike)
            .map(|hit| hit.damage)
            .sum(),
        air_sunk: w
            .naval
            .battles
            .iter()
            .flat_map(|r| &r.sunk)
            .filter(|s| s.by.is_some_and(|id| id.0 == ship) && s.weapon == Some(aoww_navy::naval_ship_combat::WeaponKind::CarrierAirStrike))
            .map(|s| (s.ship.0, w.naval.runtime.ship(s.ship).map_or_else(|| format!("#{}", s.ship.0), |ship| ship.name.clone())))
            .collect(),
    }
}

pub fn carrier_air_bases(bindings: &crate::Bindings, w: &World, player: u16) -> Vec<CarrierAirBaseView> {
    let mut carriers: Vec<_> = w
        .naval
        .runtime
        .active_ships()
        .filter(|s| {
            s.owner == player
                && (aoww_sim_naval_air::carrier_aircraft::carrier_deck_capacity(w, bindings.naval_air, s.id.0) > 0
                    || aoww_sim_naval_air::carrier_aircraft::carrier_deck_planes(w, s.id.0) > 0)
        })
        .map(|s| carrier_air_base(bindings, w, s.id.0))
        .collect();
    carriers.sort_by_key(|s| s.ship);
    carriers
}

pub fn carrier_stance_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    ship: u64,
    stance: u8,
) -> Result<aoww_commands::Command, String> {
    aoww_sim_naval_air::carrier_battle::carrier_offensive_stance_check(w, bindings.naval_air, CountryId(owner), ship, stance)
        .map_err(aoww_commands::CommandError::from)?;
    Ok(aoww_commands::Command::Operations(aoww_commands::OperationsCommand::SetCarrierOffensiveStance {
        owner: CountryId(owner),
        ship,
        stance,
    }))
}

pub fn air_wing_orders(bindings: &crate::Bindings, w: &World, player: u16, id: u32) -> Option<AirWingOrders> {
    let wing = w.air.wings.iter().find(|wing| wing.owner == player && wing.id == id)?;
    let mut carrier_choices = carrier_air_bases(bindings, w, player);
    for carrier in &mut carrier_choices {
        carrier.embark_blocked =
            aoww_sim_naval_air::carrier_aircraft::carrier_embark_check(w, bindings.naval_air, CountryId(player), id, carrier.ship)
                .map_err(aoww_commands::CommandError::from)
                .err()
                .map(|error| error.to_string());
    }
    Some(AirWingOrders {
        id,
        name: aoww_sim_naval_air::air_wing_names::air_wing_name(w, id).map(str::to_owned),
        count: wing.count,
        wing_type: wing.wing_type,
        mission: wing.mission,
        target_zone: wing.target_zone,
        missions: air_wing_missions(bindings, w, id),
        assessment: air_operation(bindings, w, wing),
        models: aoww_sim_naval_air::aircraft_service::operations::aircraft_model_choices(w, bindings.naval_air, CountryId(player), id),
        named_model_kinds: w.air.air_service.aircraft_service.wing_assignment(id).map(|a| a.named.len()),
        carrier: aoww_sim_naval_air::carrier_aircraft::carrier_air_wing_ship(w, id).map(|ship| carrier_air_base(bindings, w, ship)),
        carrier_choices,
        airborne_planes: aoww_sim_naval_air::carrier_recovery::carrier_airborne_planes(w, bindings.naval_air, id),
        recovery_hour: aoww_sim_naval_air::carrier_recovery::carrier_recovery(w, id).map(|r| r.recover_hour),
        airport_fuel: aoww_sim_naval_air::airport_fuel::air_fuel_budget_key(w, bindings.naval_air, wing)
            .1
            .and_then(|province| crate::query::airport_fuel::panel(bindings, w, player).bases.into_iter().find(|r| r.province == province)),
        experience: aoww_sim_naval_air::air_training::air_wing_xp(w, bindings.naval_air, id),
        experience_level: aoww_sim_naval_air::air_training::air_wing_level(w, bindings.naval_air, id),
        training_max: w.st.defines.air_wing_training_max as f64,
        training_fuel_estimate: (wing.mission == aoww_world::types::AirMission::Training)
            .then(|| {
                aoww_sim_naval_air::air_training::air_mission_fuel(
                    w,
                    bindings.naval_air,
                    wing,
                    aoww_sim_naval_air::air_operations::air_mission_assessment(w, bindings.naval_air, wing).sorties,
                )
            })
            .flatten(),
        training_fuel_used: w
            .air
            .wing_flights
            .iter()
            .find(|r| r.wing == id && r.mission == aoww_world::types::AirMission::Training)
            .map(|r| r.fuel_used),
        training_settled_day: w
            .air
            .wing_flights
            .iter()
            .find(|r| r.wing == id && r.mission == aoww_world::types::AirMission::Training)
            .and_then(|r| r.last_day),
        mission_fuel_estimate: (wing.wing_type != aoww_world::types::AirWingType::Transport
            && wing.mission != aoww_world::types::AirMission::None)
            .then(|| {
                aoww_sim_naval_air::air_training::air_mission_fuel(
                    w,
                    bindings.naval_air,
                    wing,
                    aoww_sim_naval_air::air_operations::air_mission_assessment(w, bindings.naval_air, wing).sorties,
                )
            })
            .flatten(),
        mission_fuel_used: w.air.wing_flights.iter().find(|r| r.wing == id && r.last_day.is_some()).map(|r| r.fuel_used),
        flight_settled_day: w.air.wing_flights.iter().find(|r| r.wing == id).and_then(|r| r.last_day),
        flight_settled_mission: w.air.wing_flights.iter().find(|r| r.wing == id && r.last_day.is_some()).map(|r| r.mission),
        fuel_shortfall: w.air.wing_flights.iter().find(|r| r.wing == id && r.last_day == Some(w.day)).is_some_and(|r| r.fuel_shortfall),
        completion_day: w.air.wing_flights.iter().find(|r| r.wing == id).and_then(|r| r.completion_day),
        completed_sorties: w
            .air
            .wing_flights
            .iter()
            .find(|r| r.wing == id)
            .map_or(0.0, |r| r.completion_sorties_micro as f64 / 1_000_000.0),
    })
}

pub fn air_wing_picker(w: &World, player: u16) -> Vec<(u32, aoww_world::types::AirMission, u32)> {
    w.air.wings.iter().filter(|wing| wing.owner == player).map(|wing| (wing.id, wing.mission, wing.count)).collect()
}

pub fn peace_take_allowed(w: &World, player: u16, state: usize) -> bool {
    peace_pending(w, player).is_some_and(|p| aoww_sim_politics::peace::peace_takeable(w, p.defeated).contains(&state))
}

mod catalog;
pub use catalog::*;
