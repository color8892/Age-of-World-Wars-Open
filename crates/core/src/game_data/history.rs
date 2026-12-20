use crate::pdx::{self, Block};
use aoww_data::world_data::{Country, CountryHistory, LeaderInfo, RosterLeader};
use aoww_data::world_data::{
    PARTIES, find_block, find_faction_members, find_initial_autonomy, find_operative_leaders, find_power_balance, find_puppets,
    find_recruited_characters, find_research_slots, find_technologies, find_value, find_variables_following, initial_array_effects,
    initial_cosmetic_tag, initial_elections, initial_equipment_variants, initial_history_value, initial_light_recon_designs,
    initial_special_projects, initial_tech_sharing_groups, load_character_leaders, load_ideology_groups, nested, script_files,
    scripted_effect_sources, top_level_names,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// All country leader roles, in source order, with exact sub-ideology identity.
pub(super) fn load_character_roles(
    game_dir: &Path,
    installed_dlcs: &HashSet<String>,
    ideology_groups: &HashMap<String, String>,
) -> HashMap<String, Vec<RosterLeader>> {
    load_character_leaders(game_dir, installed_dlcs)
        .into_iter()
        .map(|(id, roles)| {
            (
                id,
                roles
                    .into_iter()
                    .map(|cl| {
                        let group = ideology_groups.get(&cl.ideology).cloned().unwrap_or_else(|| cl.ideology.clone());
                        RosterLeader {
                            group,
                            ideology: cl.ideology,
                            leader: LeaderInfo { character: cl.character, name: cl.name, id: cl.id, traits: cl.traits },
                        }
                    })
                    .collect(),
            )
        })
        .collect()
}

fn find_create_country_leader(b: &Block, ideology_groups: &HashMap<String, String>, ruling_party: Option<&str>) -> Option<LeaderInfo> {
    for item in &b.items {
        if item.key == Some("create_country_leader")
            && let Some(blk) = item.value.as_block()
        {
            let sub_ideo = blk.get_str("ideology")?;
            let group = ideology_groups.get(sub_ideo).map(|s| s.as_str()).unwrap_or(sub_ideo);
            if ruling_party.is_none_or(|rp| rp == group) {
                let name = blk.get_str("name").unwrap_or_default().to_owned();
                let traits = blk
                    .get_block("traits")
                    .map(|tb| tb.values().filter_map(|v| v.as_str().map(str::to_owned)).collect())
                    .unwrap_or_default();
                let id = blk.get_i64("id").unwrap_or(-1);
                return Some(LeaderInfo { character: name.clone(), name, id, traits });
            }
        }
        if let Some(blk) = nested(item)
            && let Some(l) = find_create_country_leader(blk, ideology_groups, ruling_party)
        {
            return Some(l);
        }
    }
    None
}

/// Every `create_country_leader` block in the tree, depth first, as roster entries.
fn collect_create_country_leaders(b: &Block, ideology_groups: &HashMap<String, String>, out: &mut Vec<RosterLeader>) {
    for item in &b.items {
        if item.key == Some("create_country_leader")
            && let Some(blk) = item.value.as_block()
            && let Some(sub) = blk.get_str("ideology")
        {
            let group = ideology_groups.get(sub).cloned().unwrap_or_else(|| sub.to_owned());
            let name = blk.get_str("name").unwrap_or_default().to_owned();
            let traits =
                blk.get_block("traits").map(|tb| tb.values().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default();
            out.push(RosterLeader {
                group,
                ideology: sub.to_owned(),
                leader: LeaderInfo { character: name.clone(), name, id: blk.get_i64("id").unwrap_or(-1), traits },
            });
        }
        if let Some(blk) = nested(item) {
            collect_create_country_leaders(blk, ideology_groups, out);
        }
    }
}

pub(super) fn load_history(
    game_dir: &Path,
    countries: &[Country],
    installed_dlcs: &HashSet<String>,
    start_tables: &crate::start_tables::StartTables,
) -> Vec<CountryHistory> {
    let ideology_groups = load_ideology_groups(game_dir);
    let char_leaders = load_character_leaders(game_dir, installed_dlcs);
    let mut by_tag: HashMap<String, CountryHistory> = HashMap::new();
    let effect_sources = scripted_effect_sources(game_dir);
    let effect_roots: Vec<_> = effect_sources.iter().map(|text| pdx::parse(text).0).collect();
    let effects: HashMap<String, &Block> = effect_roots
        .iter()
        .flat_map(|root| root.items.iter())
        .filter_map(|item| Some((item.key?.to_ascii_lowercase(), item.value.as_block()?)))
        .collect();
    for file in script_files(&game_dir.join("history/countries")) {
        let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let Some(tag) = name.get(..3) else { continue };
        let Ok(text) = pdx::read_text(&file) else { continue };
        let (root, _) = pdx::parse(&text);
        let mut puppets = Vec::new();
        find_puppets(&root, &mut puppets);
        puppets.sort();
        puppets.dedup();

        let mut autonomy = std::collections::BTreeMap::new();
        find_initial_autonomy(&root, &mut autonomy);

        let mut faction_members = Vec::new();
        find_faction_members(&root, &mut faction_members);
        faction_members.sort();
        faction_members.dedup();

        let mut technologies = Vec::new();
        find_technologies(&root, &mut technologies);
        technologies.sort();
        technologies.dedup();

        let mut variables = HashMap::new();
        find_variables_following(&root, &mut variables, &effects, 0);

        let mut recruited_characters = Vec::new();
        find_recruited_characters(&root, &mut recruited_characters);

        let mut operative_leaders = Vec::new();
        find_operative_leaders(&root, &mut Vec::new(), &mut operative_leaders);

        let mut wars = Vec::new();
        aoww_data::world_data::find_history_wars(&root, &mut Vec::new(), &mut wars);

        let table = start_tables.get(tag);
        let research_slots = find_research_slots(&root).unwrap_or_else(|| table.and_then(|t| t.research_slots).unwrap_or(3));

        let faction = find_value(&root, "create_faction").or_else(|| find_value(&root, "create_faction_from_template")).map(str::to_owned);

        let ruling_party = find_value(&root, "ruling_party").map(str::to_owned);

        // Match recruited characters to ruling party to find the head of state.
        let mut leader = None;
        if let Some(party) = ruling_party.as_deref() {
            for char_id in &recruited_characters {
                if let Some(cl) = char_leaders.get(char_id).and_then(|roles| {
                    roles.iter().find(|cl| ideology_groups.get(&cl.ideology).map_or(cl.ideology.as_str(), String::as_str) == party)
                }) {
                    let group = ideology_groups.get(&cl.ideology).map(|s| s.as_str()).unwrap_or(&cl.ideology);
                    if group == party {
                        leader = Some(LeaderInfo {
                            character: cl.character.clone(),
                            name: cl.name.clone(),
                            id: cl.id,
                            traits: cl.traits.clone(),
                        });
                        break;
                    }
                }
            }
        }
        if leader.is_none() {
            leader = find_create_country_leader(&root, &ideology_groups, ruling_party.as_deref());
        }

        // The line of succession: recruited characters with a role, in recruitment order, then
        // the leaders the history creates.
        let mut roster: Vec<RosterLeader> = Vec::new();
        for char_id in &recruited_characters {
            for cl in char_leaders.get(char_id).into_iter().flatten() {
                let group = ideology_groups.get(&cl.ideology).cloned().unwrap_or_else(|| cl.ideology.clone());
                roster.push(RosterLeader {
                    group,
                    ideology: cl.ideology.clone(),
                    leader: LeaderInfo { character: cl.character.clone(), name: cl.name.clone(), id: cl.id, traits: cl.traits.clone() },
                });
            }
        }
        collect_create_country_leaders(&root, &ideology_groups, &mut roster);

        let (initial_arrays, initial_array_pending) = initial_array_effects(&root, countries, installed_dlcs, (1936, 1, 1));
        for pending in &initial_array_pending {
            diag!("native history arrays {tag}: {pending}");
        }
        by_tag.insert(
            tag.to_owned(),
            CountryHistory {
                ruling_party,
                elections: initial_elections(&root),
                light_recon_designs: if table.is_some_and(|t| t.light_recon) {
                    initial_light_recon_designs(&root, installed_dlcs, (1936, 1, 1))
                } else {
                    Vec::new()
                },
                initial_equipment_variants: initial_equipment_variants(&root, installed_dlcs, (1936, 1, 1)),
                historical_special_projects: initial_special_projects(&root, installed_dlcs, (1936, 1, 1)),
                initial_arrays,
                initial_array_pending,
                cosmetic_tag: initial_cosmetic_tag(&root, installed_dlcs, (1936, 1, 1)),
                stability: root.get_f64("set_stability").or_else(|| find_value(&root, "set_stability")?.parse().ok()),
                war_support: root.get_f64("set_war_support").or_else(|| find_value(&root, "set_war_support")?.parse().ok()),
                convoys: root.get_i64("set_convoys"),
                popularity: find_block(&root, "set_popularities").map(|b| {
                    let mut p = [0.0; 4];
                    for (i, k) in PARTIES.iter().enumerate() {
                        if let Some(slot) = p.get_mut(i) {
                            *slot = b.get_f64(k).unwrap_or(0.0) / 100.0;
                        }
                    }
                    p
                }),
                puppets,
                autonomy,
                guarantees: top_level_names(&root, "give_guarantee"),
                faction,
                faction_members,
                technologies,
                research_slots,
                power_balance: find_power_balance(&root),
                ideas: top_level_names(&root, "add_ideas"),
                grand_doctrines: top_level_names(&root, "set_grand_doctrine"),
                oob: initial_history_value(&root, installed_dlcs, (1936, 1, 1), "set_oob")
                    .or_else(|| initial_history_value(&root, installed_dlcs, (1936, 1, 1), "oob")),
                air_oob: initial_history_value(&root, installed_dlcs, (1936, 1, 1), "set_air_oob"),
                naval_oob: initial_history_value(&root, installed_dlcs, (1936, 1, 1), "set_naval_oob"),
                variables,
                recruited_characters,
                operative_leaders,
                wars,
                tech_sharing_groups: initial_tech_sharing_groups(&root, installed_dlcs, (1936, 1, 1)),
                leader,
                roster,
            },
        );
    }
    countries
        .iter()
        .map(|c| {
            by_tag.remove(&c.tag).unwrap_or_else(|| CountryHistory {
                research_slots: start_tables.get(&c.tag).and_then(|t| t.research_slots).unwrap_or(0),
                ..CountryHistory::default()
            })
        })
        .collect()
}
