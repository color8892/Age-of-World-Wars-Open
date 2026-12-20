//! Modifier values and pure numeric source semantics.
use aoww_types::res;

#[path = "modifiers_fixed.rs"]
mod fixed;
pub use fixed::{FixedModifiers, decimal_raw as ordinary_constant_raw};
#[path = "modifiers_numeric.rs"]
pub mod numeric;

/// A script number as whole units (days, counts), truncated toward zero; `None` outside `i32`
/// rather than a wrapped value. Engine rule: docs/scripting.md#script-numbers.
pub fn whole_units(raw: i64) -> Option<i32> {
    i32::try_from(raw / numeric::SCALE).ok()
}

/// The four equipment-specific license modifier families declared by the game.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LicenseEquipmentMods {
    pub cost: f32,
    pub speed: f32,
    pub tech_difference: f32,
}

fn license_equipment_key(key: &str) -> Option<(usize, &str)> {
    let key = key.strip_prefix("license_")?;
    ["anti_tank_eq", "artillery_eq", "infantry_eq", "light_tank_eq"].iter().enumerate().find_map(|(index, category)| {
        let suffix = key.strip_prefix(category)?;
        matches!(suffix, "_cost_factor" | "_production_speed_factor" | "_tech_difference_speed_factor").then_some((index, suffix))
    })
}

/// Declares the summed country modifiers once: each `f32` field with the
/// native keys that add to it. The struct and the key lookup used by
/// [`CountryMods::add`] both come from this list, so a new modifier is one
/// line here (plus any special handling in `add`). Fields without keys are
/// set by special cases in `add` or by callers.
macro_rules! country_mods {
    ($($(#[$meta:meta])* $field:ident $(= $($key:literal)|+)?;)*) => {
        /// Summed modifiers of one country. Factors are fractions (0.1 = +10%).
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct CountryMods {
            $($(#[$meta])* pub $field: f32,)*
            /// Explicit zero expected consumption is distinct from an absent law.
            pub consumer_goods_set: bool,
            /// `local_resources_<resource>_factor`, on top of [`Self::local_resources_factor`].
            pub resource_factor: [f32; res::N],
            /// `country_resource_<resource>`: units the country gets without a deposit.
            pub country_resource: [f32; res::N],
            /// Derived from idea/trait data; not part of the save format.
            pub min_export_set: bool,
            /// Anti-tank, artillery, infantry equipment and light tanks, in that order.
            pub license_equipment: [LicenseEquipmentMods; 4],
        }

        impl CountryMods {
            /// The summed field a plain native key adds to.
            fn keyed_field(&mut self, key: &str) -> Option<&mut f32> {
                match key {
                    $($($($key)|+ => Some(&mut self.$field),)?)*
                    _ => None,
                }
            }
        }
    };
}

country_mods! {
    /// Extra political power per day.
    political_power_gain = "political_power_gain";
    /// Signed free reserve people per seven days; daily calendar quotas retain micro-people.
    weekly_manpower = "weekly_manpower";
    /// Flat daily political power cost, separate from gain-factor scaling.
    political_power_cost = "political_power_cost";
    political_power_factor = "political_power_factor";
    /// Raises what the deposits of the states the country holds give.
    local_resources_factor = "local_resources_factor";
    stability = "stability_factor";
    war_support = "war_support_factor";
    research_speed = "research_speed_factor";
    /// Military factory output.
    factory_output = "industrial_capacity_factory";
    /// `industrial_capacity_factory_powered`, part of the energy-sensitive factory bonus.
    factory_powered_output = "industrial_capacity_factory_powered";
    dockyard_output = "industrial_capacity_dockyard";
    dockyard_powered_output = "industrial_capacity_dockyard_powered";
    /// Construction speed of buildings.
    construction_speed = "production_speed_buildings_factor" | "cic_construction_boost" | "cic_construction_boost_factor";
    /// `production_speed_buildings_powered_factor`, part of the energy-sensitive build bonus.
    construction_powered_speed = "production_speed_buildings_powered_factor";
    army_attack = "army_attack_factor";
    army_defence = "army_defence_factor";
    /// Units fewer that each factory of the buyer's trade deals buys, at least one (`resource_trade_cost_bonus_per_factory`, absolute).
    resource_trade_cost_bonus_per_factory = "resource_trade_cost_bonus_per_factory";
    /// Factories and dockyards a host gets from the governments in exile it hosts on top of their legitimacy
    /// share (`industrial_factory_donations`, `military_factory_donations`, `dockyard_donations`).
    industrial_factory_donations = "industrial_factory_donations";
    military_factory_donations = "military_factory_donations";
    dockyard_donations = "dockyard_donations";
    /// Scales the share of a colonial division's manpower the subject pays (`autonomy_manpower_share_from_subjects`).
    autonomy_manpower_share_from_subjects = "autonomy_manpower_share_from_subjects";
    /// Scales the resources a subject keeps back for its overlord (`resources_to_overlord_factor`).
    resources_to_overlord_factor = "resources_to_overlord_factor";
    /// Command power points added to the cost of choosing a preferred tactic (`choose_preferred_tactics_cost`).
    choose_preferred_tactics_cost = "choose_preferred_tactics_cost";
    /// World tension (fraction of 1) added when the country declares war on a country in a civil war.
    civil_war_involvement_tension = "civil_war_involvement_tension";
    /// Scales the same-faction part of trade opinion (`faction_trade_opinion_factor`).
    faction_trade_opinion_factor = "faction_trade_opinion_factor";
    /// Scales the air power projection a country adds to its faction influence (`air_power_projection_factor`).
    air_power_projection_factor = "air_power_projection_factor";
    /// Thousands of fuel the fuel buildings give (`max_fuel_building`), and the flat naval supply of floating harbours.
    max_fuel_building = "max_fuel_building";
    floating_harbor_supply = "floating_harbor_supply";
    /// Scales the supply the ships of the country use (`naval_supply_consumption_factor`).
    naval_supply_consumption_factor = "naval_supply_consumption_factor";
    /// Scales the attack of the country's railway guns (`railway_gun_bombardment_factor`).
    railway_gun_bombardment_factor = "railway_gun_bombardment_factor";
    /// Share of the ships that join a naval battle in its first hour is `1 + this`, at most all (`ships_at_battle_start`).
    ships_at_battle_start = "ships_at_battle_start";
    /// Share of the energy shortfall that does not hurt (`out_of_power_impact_factor`).
    out_of_power_impact_factor = "out_of_power_impact_factor";
    /// Hours added to the minimum time between the air battles of a carrier (`carrier_sortie_hours_delay`).
    carrier_sortie_hours_delay = "carrier_sortie_hours_delay";
    /// Armor of the divisions (`armor_factor`) and attack of rocket artillery (`rocket_attack_factor`).
    armor_factor = "armor_factor";
    rocket_attack_factor = "rocket_attack_factor";
    /// Agility of carrier planes and of planes on naval strikes against ship anti-air.
    navy_carrier_air_agility_factor = "navy_carrier_air_agility_factor";
    naval_strike_agility_factor = "naval_strike_agility_factor";
    /// Added to the distance of naval commando raids (`naval_commando_raid_distance`).
    naval_commando_raid_distance = "naval_commando_raid_distance";
    /// Scale the personnel a country loses when its ships are hit and when they sink.
    navy_casualty_on_hit = "navy_casualty_on_hit";
    navy_casualty_on_sink = "navy_casualty_on_sink";
    /// Scales the chance a fighting commander is wounded (`wounded_chance_factor`).
    wounded_chance_factor = "wounded_chance_factor";
    /// Shortens the organisation lost in a forced retreat (`army_retreat_speed_factor`).
    army_retreat_speed_factor = "army_retreat_speed_factor";
    /// Scales the world tension needed to embargo (`embargo_threshold_factor`).
    embargo_threshold_factor = "embargo_threshold_factor";
    /// Scales the share of peace score a subject passes to its overlord (`peace_score_ratio_transferred_to_players`).
    peace_score_ratio_transferred_to_players = "peace_score_ratio_transferred_to_players";
    /// Share of each attacker's fire that goes to the one priority target (`coordination_bonus`).
    coordination_bonus = "coordination_bonus";
    /// Divisions a commander of the country leads without penalty, on top of 24 (`max_commander_army_size`).
    max_commander_army_size = "max_commander_army_size";
    /// Scales the political power cost of annexing a subject (`annex_subject_cost_factor`).
    annex_subject_cost_factor = "annex_subject_cost_factor";
    /// Percent change of how often the AI of the country calls its allies into a war (`ai_call_ally_desire_factor`).
    ai_call_ally_desire_factor = "ai_call_ally_desire_factor";
    /// Added to the range factor of underway replenishment, and scale of the convoys it needs.
    underway_replenishment_range = "underway_replenishment_range";
    underway_replenishment_convoy_cost = "underway_replenishment_convoy_cost";
    /// Daily chance scale of an accident hurting a ship of the country (`naval_accidents_chance`).
    naval_accidents_chance = "naval_accidents_chance";
    /// Added to the retreat chance of the enemy ships fighting the country (`naval_enemy_retreat_chance`).
    naval_enemy_retreat_chance = "naval_enemy_retreat_chance";
    /// Damage of the ships of the country against capital ships (`navy_capital_ship_attack_factor_against`).
    navy_capital_ship_attack_against = "navy_capital_ship_attack_factor_against";
    /// Navy leaders the country recruits: cost scale and levels added to the base ones.
    navy_leader_cost_factor = "navy_leader_cost_factor";
    navy_leader_start_level = "navy_leader_start_level";
    navy_leader_start_attack_level = "navy_leader_start_attack_level";
    navy_leader_start_defense_level = "navy_leader_start_defense_level";
    navy_leader_start_maneuvering_level = "navy_leader_start_maneuvering_level";
    /// Weekly war support from the bombing the country took and the convoys it lost that week.
    weekly_bombing_war_support = "weekly_bombing_war_support";
    weekly_convoys_war_support = "weekly_convoys_war_support";
    /// Flat organisation of the divisions (`army_org`): organisation damage taken is divided by `1 + army_org / 60`.
    army_org_flat = "army_org";
    /// Scales the experience a division needs for each training level (`max_training`).
    max_training = "max_training";
    /// Scales the experience cost of special forces sub-doctrines (`special_forces_doctrine_cost_factor`).
    special_forces_doctrine_cost = "special_forces_doctrine_cost_factor";
    /// Speed of the slow self-repair of damaged factories (`industry_free_repair_factor`).
    industry_free_repair = "industry_free_repair_factor";
    /// How threatening the AI finds the country (`ai_badass_factor`) and how aggressive its own AI is (`ai_focus_aggressive_factor`).
    ai_badass_factor = "ai_badass_factor";
    ai_focus_aggressive_factor = "ai_focus_aggressive_factor";
    /// Added to the hit chance multiplier of the ships of the country at night (`naval_night_attack`), against the
    /// night penalty of naval combat.
    naval_night_attack = "naval_night_attack";
    /// Added to `carrier_traffic` while it is night at the carrier (`carrier_night_traffic`).
    carrier_night_traffic = "carrier_night_traffic";
    /// Medals: cost scale, chance a division that fought gets one by itself each day, and the strength of what they give.
    grant_medal_cost_factor = "grant_medal_cost_factor";
    automatic_grant_medal_chance = "automatic_grant_medal_chance";
    unit_medal_effectiveness = "unit_medal_effectiveness";
    /// Scales how many divisions the AI of the country raises (`ai_desired_divisions_factor`); below zero it recruits
    /// on fewer days.
    ai_desired_divisions_factor = "ai_desired_divisions_factor";
    /// Navy attack and defence for a country's ships in a battle its flagship (its most experienced capital ship)
    /// takes part in (`naval_has_potf_in_combat_attack`, `naval_has_potf_in_combat_defense`).
    naval_potf_attack = "naval_has_potf_in_combat_attack";
    naval_potf_defense = "naval_has_potf_in_combat_defense";
    /// Scales the experience an air wing loses for each plane shot down (`air_wing_xp_loss_when_killed_factor`).
    air_wing_xp_loss_when_killed = "air_wing_xp_loss_when_killed_factor";
    /// Scales the penalties of air wings with too little experience (`air_untrained_pilots_penalty_factor`).
    air_untrained_pilots_penalty = "air_untrained_pilots_penalty_factor";
    /// March speed of armor and cavalry divisions (`army_armor_speed_factor`).
    army_armor_speed_factor = "army_armor_speed_factor";
    /// Scales the damage the attacking divisions of the country deal each hour (`army_attack_speed_factor`).
    army_attack_speed_factor = "army_attack_speed_factor";
    /// Carrier deck: `carrier_traffic` lets more planes fly, `carrier_capacity_penalty_reduction` shrinks the
    /// penalty of an overcrowded deck.
    carrier_traffic = "carrier_traffic";
    carrier_capacity_penalty_reduction = "carrier_capacity_penalty_reduction";
    /// Scales how fast the organisation of the ships of the country recovers (`naval_morale`).
    naval_morale = "naval_morale";
    /// Autonomy a subject gains from lend-leasing to its overlord: flat points added, and a scale on all of it
    /// (`autonomy_gain_ll_to_overlord`, `autonomy_gain_ll_to_overlord_factor`).
    autonomy_gain_ll_to_overlord = "autonomy_gain_ll_to_overlord";
    autonomy_gain_ll_to_overlord_factor = "autonomy_gain_ll_to_overlord_factor";
    /// Scales the autonomy a subject gains from lend-lease it receives (`autonomy_gain_ll_to_subject_factor`).
    autonomy_gain_ll_to_subject_factor = "autonomy_gain_ll_to_subject_factor";
    /// Share of the experience the divisions of an army lose when its commander is promoted to field marshal
    /// (`field_officer_promotion_penalty`).
    field_officer_promotion_penalty = "field_officer_promotion_penalty";
    /// Above zero the country cannot change laws or advisors by hand (`disabled_ideas`).
    disabled_ideas = "disabled_ideas";
    /// Strength of the divisions: the strength damage they take falls by this much (`army_strength_factor`).
    army_strength_factor = "army_strength_factor";
    /// Land attack in provinces the country claims.
    army_claim_attack = "army_claim_attack_factor";
    /// Land defence in provinces the country claims.
    army_claim_defence = "army_claim_defence_factor";
    /// Scales the organisation a division loses while its organisation is low.
    org_loss_at_low_org = "org_loss_at_low_org_factor";
    /// Training time of templates with special forces.
    special_forces_training_time = "special_forces_training_time_factor";
    /// How much marines count toward the special forces limit.
    marines_sf_contribution = "marines_special_forces_contribution_factor";
    /// How much paratroopers count toward the special forces limit.
    paratroopers_sf_contribution = "paratroopers_special_forces_contribution_factor";
    /// How much mountaineers count toward the special forces limit.
    mountaineers_sf_contribution = "mountaineers_special_forces_contribution_factor";
    /// How much rangers count toward the special forces limit.
    rangers_sf_contribution = "rangers_special_forces_contribution_factor";
    /// Scales the impact of close air support in land combat.
    air_cas_present = "air_cas_present_factor";
    /// Scales the organisation damage close air support does.
    air_cas_org_damage = "air_close_air_support_org_damage_factor";
    /// Scales the combat bonus air superiority gives on land.
    air_superiority_bonus_in_combat = "air_superiority_bonus_in_combat";
    /// Defence of the airplanes of the country in air combat.
    air_defence_factor = "air_defence_factor";
    /// Extra defence of airplanes defending the air zones of their own states.
    air_home_defence_factor = "air_home_defence_factor";
    /// Attack of fighters in air combat.
    air_escort_efficiency = "air_escort_efficiency";
    /// Added to the night penalty of strategic bombing wings.
    air_strategic_bomber_night_penalty = "air_strategic_bomber_night_penalty";
    /// Scales the damage anti-air buildings of the enemy do to the planes of the country.
    tech_air_damage = "tech_air_damage_factor";
    /// Scales the manpower an air wing needs.
    air_manpower_requirement = "air_manpower_requirement_factor";
    /// Shrinks the penalty naval shore bombardment gives the divisions of the country (`shore_bombardment_bonus`).
    shore_bombardment_bonus = "shore_bombardment_bonus";
    /// Raises the chance the enemy lands a critical hit on the ships of the country (`critical_receive_chance`).
    critical_receive_chance = "critical_receive_chance";
    /// Scales the synthetic oil (refinery) share of the daily fuel (`production_oil_factor`).
    production_oil_factor = "production_oil_factor";
    /// Added to the attrition divisions take in desert heat (`heat_attrition`).
    heat_attrition = "heat_attrition";
    /// World tension needed for the country to request lend-lease (`request_lease_tension`).
    request_lease_tension = "request_lease_tension";
    /// Scale the weekly gain of stability and of war support (`stability_weekly_factor`, `war_support_weekly_factor`).
    stability_weekly_factor = "stability_weekly_factor";
    war_support_weekly_factor = "war_support_weekly_factor";
    /// Scales the experience the divisions of the country earn in combat (`experience_gain_army_unit_factor`).
    experience_gain_army_unit = "experience_gain_army_unit_factor";
    /// Scale what a member earns of faction influence (`faction_influence_*_factor`).
    faction_influence_contribution_factor = "faction_influence_contribution_factor";
    faction_influence_war_score_factor = "faction_influence_war_score_factor";
    faction_influence_industrial_capacity_factor = "faction_influence_industrial_capacity_factor";
    /// Scales the political power an embargo costs (`embargo_cost_factor`).
    embargo_cost = "embargo_cost_factor";
    /// Scales the combat penalty of divisions cut off from their own country (`pocket_penalty`).
    pocket_penalty = "pocket_penalty";
    /// Torpedo fire rate (`naval_torpedo_cooldown_factor`) and the chance a submarine is revealed when it fires one
    /// (`naval_torpedo_reveal_chance_factor`).
    naval_torpedo_cooldown = "naval_torpedo_cooldown_factor";
    naval_torpedo_reveal = "naval_torpedo_reveal_chance_factor";
    /// How much the enemy attack falls for every ship it has more than this side
    /// (`naval_enemy_fleet_size_ratio_penalty_factor`).
    naval_enemy_fleet_ratio_penalty = "naval_enemy_fleet_size_ratio_penalty_factor";
    /// Breakthrough of the divisions against a major or minor enemy (`army_breakthrough_against_*_factor`).
    army_breakthrough_against_major = "army_breakthrough_against_major_factor";
    army_breakthrough_against_minor = "army_breakthrough_against_minor_factor";
    /// Land attack at night (`land_night_attack`).
    land_night_attack = "land_night_attack";
    /// Scales the river crossing penalty of the enemies that attack a province of this country.
    river_crossing_against = "river_crossing_factor_against";
    /// Scales the initiative of the divisions of the country (`initiative_factor`).
    initiative_factor = "initiative_factor";
    /// Added to the organisation regain of every division of the country (`local_org_regain`).
    local_org_regain = "local_org_regain";
    /// Attack and targeting of the planes of a carrier strike (`navy_carrier_air_*_factor`), and of any naval strike
    /// (`naval_strike_*_factor`).
    navy_carrier_air_attack = "navy_carrier_air_attack_factor";
    navy_carrier_air_targeting = "navy_carrier_air_targetting_factor";
    naval_strike_attack = "naval_strike_attack_factor";
    naval_strike_targeting = "naval_strike_targetting_factor";
    /// Added to `naval_retreat_chance` and `naval_retreat_speed` once a naval battle is past its first hour.
    naval_retreat_chance_after_initial = "naval_retreat_chance_after_initial_combat";
    naval_retreat_speed_after_initial = "naval_retreat_speed_after_initial_combat";
    /// Chance of a mine to hit a ship of an enemy sailing through a field of this country, and the damage it does.
    naval_mine_hit_chance = "naval_mine_hit_chance";
    naval_mines_damage_factor = "naval_mines_damage_factor";
    /// How much of the screening of the enemy side the torpedoes of this country get through.
    naval_torpedo_screen_penetration = "naval_torpedo_screen_penetration_factor";
    /// Screening a side has without any screen ship (share of full screening).
    screening_without_screens = "screening_without_screens";
    /// A major country with this above zero guarantees countries of other ideologies too.
    can_guarantee_other_ideologies = "can_guarantee_other_ideologies";
    /// Added to the justification time factor while the country fights a major power.
    justify_war_goal_when_in_major_war_time = "justify_war_goal_when_in_major_war_time";
    /// Scales how likely the country's own operatives are to be caught on a mission.
    own_operative_capture_chance_factor = "own_operative_capture_chance_factor";
    /// Scales the manpower a government in exile gets every day (`exile_manpower_factor`).
    exile_manpower_factor = "exile_manpower_factor";
    /// People a government in exile gets every week on top of that (`exiled_government_weekly_manpower`).
    exiled_government_weekly_manpower = "exiled_government_weekly_manpower";
    /// Attack and defence of the divisions of a government in exile
    /// (`exiled_divisions_*_factor` and `own_exiled_divisions_*_factor`).
    exiled_divisions_attack = "exiled_divisions_attack_factor" | "own_exiled_divisions_attack_factor";
    exiled_divisions_defense = "exiled_divisions_defense_factor" | "own_exiled_divisions_defense_factor";
    /// Autonomy points a subject gains every day while at war, scaled by `autonomy_gain_warscore_factor`.
    autonomy_gain_warscore = "autonomy_gain_warscore";
    autonomy_gain_warscore_factor = "autonomy_gain_warscore_factor";
    /// Added to the fuel stockpile capacity of the country (`max_fuel`).
    max_fuel_add = "max_fuel";
    /// Scales the fuel stockpile capacity of the country (`max_fuel_factor`).
    max_fuel_factor = "max_fuel_factor";
    /// Fuel added every day on top of what the country makes (`fuel_gain_from_states`).
    fuel_gain_from_states = "fuel_gain_from_states";
    /// Scales the fuel made from oil and refineries (`fuel_gain_factor_from_states`).
    fuel_gain_factor_from_states = "fuel_gain_factor_from_states";
    /// Scales the fuel tank of every division of the country (`army_fuel_capacity_factor`).
    army_fuel_capacity = "army_fuel_capacity_factor";
    /// Levels added to the overall level of an army leader the country makes.
    army_leader_start_level = "army_leader_start_level";
    /// Levels added to one stat of an army leader the country makes.
    army_leader_start_attack_level = "army_leader_start_attack_level";
    army_leader_start_defense_level = "army_leader_start_defense_level";
    army_leader_start_planning_level = "army_leader_start_planning_level";
    army_leader_start_logistics_level = "army_leader_start_logistics_level";
    /// Scales the political power cost of promoting a corps commander to field marshal.
    promote_cost_factor = "promote_cost_factor";
    /// Shrinks the damage strategic bombers do to the states of this country.
    air_strategic_bomber_defence = "air_strategic_bomber_defence_factor";
    /// Speed of building special-project facilities (`production_speed_facility_factor`).
    facility_build_speed = "production_speed_facility_factor";
    /// Scales the political power cost of guaranteeing another country (`guarantee_cost`).
    guarantee_cost = "guarantee_cost";
    /// Slots added to the base building slots of every state the country holds (`global_building_slots`).
    global_building_slots_add = "global_building_slots";
    /// Percent change of how much the AI of the country wants a new ally in its faction.
    ai_get_ally_desire_factor = "ai_get_ally_desire_factor";
    /// Percent change of how much the AI of the country wants to join the faction of another.
    ai_join_ally_desire_factor = "ai_join_ally_desire_factor";
    /// Added to the training level (a share of full training) new divisions leave deployment with.
    minimum_training_level = "minimum_training_level";
    /// Scales the cost of converting a civilian factory into a military one.
    conversion_cost_civ_to_mil = "conversion_cost_civ_to_mil_factor";
    /// Scales the cost of converting a military factory into a civilian one.
    conversion_cost_mil_to_civ = "conversion_cost_mil_to_civ_factor";
    /// Shrinks the monthly ideology drift pushed onto the country (`drift_defence_factor`).
    drift_defence = "drift_defence_factor";
    /// Scales how strongly a subject follows the ideology of its overlord (`master_ideology_drift`).
    master_ideology_drift = "master_ideology_drift";
    /// Scales the monthly population growth of the states the country holds (`monthly_population`).
    monthly_population = "monthly_population";
    /// Scales the winter attrition of the divisions of the country (`winter_attrition_factor`,
    /// and `winter_attrition`, which has the same effect).
    winter_attrition = "winter_attrition_factor" | "winter_attrition";
    /// Scales the world tension the justifications against the country add.
    generate_wargoal_tension_against = "generate_wargoal_tension_against";
    /// Scales the political power cost of recruiting any leader (`military_leader_cost_factor`).
    military_leader_cost = "military_leader_cost_factor";
    /// Land attack against a major country.
    army_attack_against_major = "army_attack_against_major_factor";
    /// Land defence against a major country.
    army_defence_against_major = "army_defence_against_major_factor";
    /// Land attack against a minor country.
    army_attack_against_minor = "army_attack_against_minor_factor";
    /// Land defence against a minor country.
    army_defence_against_minor = "army_defence_against_minor_factor";
    /// Land attack in provinces that are not cores of the country.
    army_non_core_attack = "army_non_core_attack_factor";
    /// Land defence in provinces that are not cores of the country.
    army_non_core_defence = "army_non_core_defence_factor";
    /// Land attack in provinces that are cores of an enemy.
    attack_bonus_against_cores = "attack_bonus_against_cores";
    /// Attack of special forces.
    special_forces_attack = "special_forces_attack_factor";
    /// Defence of special forces.
    special_forces_defence = "special_forces_defence_factor";
    /// Land attack of every division.
    ground_attack = "ground_attack_factor";
    /// Scales the fuel the divisions of the country burn.
    army_fuel_consumption = "army_fuel_consumption_factor";
    /// Extra hours of supply grace for special forces.
    special_forces_no_supply_grace = "special_forces_no_supply_grace";
    /// Scales the world tension the country adds when it joins a war as a guarantor.
    guarantee_tension = "guarantee_tension";
    /// Scales the world tension a war declared on the country adds.
    enemy_declare_war_tension = "enemy_declare_war_tension";
    /// Scales the fuel the country gains every day (`fuel_gain_factor`).
    fuel_gain = "base_fuel_gain_factor" | "fuel_gain_factor";
    /// Scales the building slots of every state the country holds.
    global_building_slots = "global_building_slots_factor";
    /// Scales the speed of repairing damaged buildings.
    industry_repair = "industry_repair_factor";
    /// Autonomy points a subject gains every day.
    autonomy_gain = "autonomy_gain";
    /// Autonomy points all subjects of the country gain every day.
    subjects_autonomy_gain = "subjects_autonomy_gain";
    /// Defence of capital ships.
    navy_capital_defence = "navy_capital_ship_defence_factor";
    /// Defence of screen ships.
    navy_screen_defence = "navy_screen_defence_factor";
    /// Defence of submarines.
    navy_submarine_defence = "navy_submarine_defence_factor";
    /// Scales the industrial capacity cost of ship refits (`refit_ic_cost`).
    refit_ic_cost = "refit_ic_cost";
    /// Scales the political power cost to hire an air chief or air advisor (`air_advisor_cost_factor`).
    air_advisor_cost_factor = "air_advisor_cost_factor";
    /// Scales the political power cost to hire an army chief or army advisor (`army_advisor_cost_factor`).
    army_advisor_cost_factor = "army_advisor_cost_factor";
    /// Scales the political power cost to hire a navy chief or navy advisor (`navy_advisor_cost_factor`).
    navy_advisor_cost_factor = "navy_advisor_cost_factor";
    /// Scales strategic bombing damage to buildings (`air_strategic_bomber_bombing_factor`).
    air_strategic_bomber_bombing_factor = "air_strategic_bomber_bombing_factor";
    /// Scales damage received by industry from strategic bombing (`industry_air_damage_factor`).
    industry_air_damage_factor = "industry_air_damage_factor";
    /// Scales naval mine planting rate by aircraft (`mines_planting_by_air_factor`).
    mines_planting_by_air_factor = "mines_planting_by_air_factor";
    /// Scales naval mine sweeping rate by aircraft (`mines_sweeping_by_air_factor`).
    mines_sweeping_by_air_factor = "mines_sweeping_by_air_factor";
    /// Scales naval mine planting rate by fleets (`mines_planting_by_fleets_factor`).
    mines_planting_by_fleets_factor = "mines_planting_by_fleets_factor";
    /// Scales naval mine sweeping rate by fleets (`mines_sweeping_by_fleets_factor`).
    mines_sweeping_by_fleets_factor = "mines_sweeping_by_fleets_factor";
    /// Reduces the hit chance and penalty of enemy naval mines on friendly ships (`naval_mines_effect_reduction`).
    naval_mines_effect_reduction = "naval_mines_effect_reduction";
    /// Reduces night penalty for carrier aircraft missions (`air_carrier_night_penalty_reduction_factor`).
    air_carrier_night_penalty_reduction_factor = "air_carrier_night_penalty_reduction_factor";
    /// Scales retreat speed of surface ships from naval combat (`naval_retreat_speed`).
    naval_retreat_speed = "naval_retreat_speed";
    /// Scales retreat speed of submarines from naval combat (`sub_retreat_speed`).
    sub_retreat_speed = "sub_retreat_speed";
    /// Scales the hourly chance to successfully begin retreating from naval combat (`naval_retreat_chance`).
    naval_retreat_chance = "naval_retreat_chance";
    /// Adds to the country's operative slot capacity (`operative_slot`).
    operative_slot = "operative_slot";
    /// Scales the negative status/capture chance of enemy operatives caught in country territory (`enemy_operative_capture_chance_factor`).
    enemy_operative_capture_chance_factor = "enemy_operative_capture_chance_factor";
    /// Scales the stability contribution from ruling party popularity (`party_popularity_stability_factor`).
    party_popularity_stability_factor = "party_popularity_stability_factor";
    /// Scales the minimum division requirement to send volunteers (`send_volunteer_divisions_required`).
    send_volunteer_divisions_required = "send_volunteer_divisions_required";
    /// Adds flat division capacity to the volunteer limit (`send_volunteer_size`).
    send_volunteer_size = "send_volunteer_size";
    /// Scales the volunteer division limit (`send_volunteer_factor`).
    send_volunteer_factor = "send_volunteer_factor";
    /// Extra air wings the country may lend as volunteers at once (`air_volunteer_cap`).
    air_volunteer_cap = "air_volunteer_cap";
    /// Scales the trade opinion when prioritizing trade contracts (`trade_opinion_factor`).
    trade_opinion_factor = "trade_opinion_factor";
    /// Base stability change every seven days (`stability_weekly`), as a fraction.
    stability_weekly = "stability_weekly";
    /// Base war support change every seven days (`war_support_weekly`), as a fraction.
    war_support_weekly = "war_support_weekly";
    /// Scales the days its own war goal justifications take (`justify_war_goal_time`).
    justify_war_goal_time = "justify_war_goal_time";
    /// Scales the days others need to justify a war goal against the country.
    enemy_justify_war_goal_time = "enemy_justify_war_goal_time";
    /// Lowers the share of its starting victory points the country keeps before it capitulates.
    surrender_limit = "surrender_limit" | "max_surrender_limit_offset" | "forced_surrender_limit";
    /// Scales the world tension the justifications of the country add.
    generate_wargoal_tension = "generate_wargoal_tension";
    /// Scales the maximum organisation of the ships of the country.
    navy_org = "navy_org" | "navy_org_factor";
    /// Scales the fuel the ships of the country burn.
    navy_fuel_consumption = "navy_fuel_consumption_factor";
    /// Scales the army experience a land sub-doctrine costs.
    land_doctrine_cost = "land_doctrine_cost_factor";
    /// Scales the air experience an air sub-doctrine costs.
    air_doctrine_cost = "air_doctrine_cost_factor";
    /// Scales the navy experience a naval sub-doctrine costs.
    naval_doctrine_cost = "naval_doctrine_cost_factor";
    /// Added to the share of its population a country can recruit (`conscription`).
    conscription = "conscription";
    /// Scales the conscription law's recruitable share (`conscription_factor`).
    conscription_factor = "conscription_factor";
    /// Division training time, all templates (`training_time_factor`); -0.1 trains 10% faster.
    training_time_factor = "training_time_factor";
    /// Division training time, land templates (`training_time_army_factor`).
    training_time_army_factor = "training_time_army_factor";
    /// Scales the daily efficiency gain of every production line.
    production_efficiency_gain = "production_factory_efficiency_gain_factor";
    /// Scales the daily output penalty of a line short of resources.
    production_lack_of_resource_penalty = "production_lack_of_resource_penalty_factor";
    /// Scales the efficiency a new or changed production line starts at.
    production_start_efficiency = "production_factory_start_efficiency_factor";
    /// Share of its efficiency a line keeps when it switches to another model of the same equipment.
    line_change_efficiency = "line_change_production_efficiency_factor";
    /// Land attack of divisions fighting in a province of one of the country's own cores.
    army_core_attack = "army_core_attack_factor";
    /// Land defence of divisions fighting in a province of one of the country's own cores.
    army_core_defence = "army_core_defence_factor";
    /// Scales the organisation the country's divisions regain each hour.
    army_morale = "army_morale" | "army_morale_factor";
    /// Added to the share of lost organisation the country's divisions regain each hour.
    army_org_regain = "army_org_regain";
    /// Additional hourly reinforcement probability, in percentage-point fractions.
    land_reinforce_rate = "land_reinforce_rate";
    /// Country air support against enemy divisions, distinct from wing mission efficiency.
    army_bonus_air_superiority_factor = "army_bonus_air_superiority_factor";
    /// Receiving country's modifier on hostile air support against its own divisions.
    enemy_army_bonus_air_superiority_factor = "enemy_army_bonus_air_superiority_factor";
    /// Direct CAS protection; also used by deployed HQ support in division-scoped copies.
    cas_damage_reduction = "cas_damage_reduction";
    /// Relative planning preparation speed; +0.2 means +20% daily gain.
    planning_speed = "planning_speed";
    /// Additive maximum planning bonus; +0.1 adds ten percentage points.
    max_planning = "max_planning";
    max_planning_factor = "max_planning_factor";
    /// Army XP gained each day from advisors and national spirits.
    army_experience_daily = "experience_gain_army";
    army_experience_factor = "experience_gain_army_factor";
    navy_experience_daily = "experience_gain_navy";
    navy_experience_factor = "experience_gain_navy_factor";
    navy_unit_experience = "experience_gain_navy_unit";
    navy_unit_experience_factor = "experience_gain_navy_unit_factor";
    naval_damage_factor = "naval_damage_factor";
    naval_defense_factor = "naval_defense_factor";
    carrier_sortie_efficiency = "sortie_efficiency";
    carrier_fighter_sortie_efficiency = "fighter_sortie_efficiency";
    air_experience_daily = "experience_gain_air";
    air_experience_factor = "experience_gain_air_factor";
    /// Share of civilian factories on consumer goods, from the economy law
    /// (`consumer_goods_expected_value`); 0 when no law sets it.
    consumer_goods;
    consumer_goods_factor;
    energy_trade_export_factor;
    /// Share of each resource offered on the trade market, from the trade
    /// and economy laws (`min_export`). Explicit zero is distinct from no rule.
    min_export;
    /// Multipliers on a subject's autonomy gained from all sources and trade.
    autonomy_gain_global_factor = "autonomy_gain_global_factor";
    autonomy_gain_trade_factor = "autonomy_gain_trade_factor";
    /// `equipment_capture_factor`: added to the share of an enemy's lost equipment the country captures.
    equipment_capture = "equipment_capture_factor" | "equipment_capture";
    /// `command_power_gain` (a day) and `command_power_gain_mult`; `max_command_power` and
    /// `max_command_power_mult`.
    command_power_gain = "command_power_gain";
    command_power_gain_mult = "command_power_gain_mult";
    max_command_power = "max_command_power";
    max_command_power_mult = "max_command_power_mult";
    /// `energy_gain_factor`: more energy per coal.
    energy_gain = "energy_gain_factor";
    /// `factory_energy_consumption`: the factories' energy demand, relative.
    factory_energy_consumption = "factory_energy_consumption";
    /// `research_sharing_per_country_bonus` (added to each group's per-country share) and
    /// `research_sharing_per_country_bonus_factor` (scales it).
    research_sharing_bonus = "research_sharing_per_country_bonus";
    research_sharing_factor = "research_sharing_per_country_bonus_factor";
    /// `legitimacy_daily` (points a day) and `legitimacy_gain_factor` (scales daily gains) of a
    /// government in exile.
    legitimacy_daily = "legitimacy_daily";
    legitimacy_gain_factor = "legitimacy_gain_factor";
    /// `military_industrial_organization_funds_gain`, `_size_up_requirement` and `_research_bonus`:
    /// what the country's ideas add to all its military industrial organizations.
    mio_funds_gain = "military_industrial_organization_funds_gain";
    mio_size_up_requirement = "military_industrial_organization_size_up_requirement";
    mio_research_bonus = "military_industrial_organization_research_bonus";
    mio_design_team_assign_cost = "military_industrial_organization_design_team_assign_cost";
    mio_manufacturer_assign_cost = "military_industrial_organization_industrial_manufacturer_assign_cost";
    mio_design_team_change_cost = "military_industrial_organization_design_team_change_cost";
    mio_task_capacity = "military_industrial_organization_task_capacity";
    mio_policy_cost = "military_industrial_organization_policy_cost";
    mio_policy_cooldown = "military_industrial_organization_policy_cooldown";
    /// Country-wide transport and amphibious modifiers from technology, spirits and rewards.
    transport_capacity = "transport_capacity";
    special_forces_cap = "special_forces_cap";
    special_forces_min = "special_forces_min";
    special_forces_cap_flat = "special_forces_cap_flat";
    naval_invasion_capacity = "naval_invasion_capacity";
    naval_invasion_division_cap = "naval_invasion_division_cap";
    naval_invasion_plan_cap = "naval_invasion_plan_cap";
    naval_invasion_prep_days = "naval_invasion_prep_days";
    naval_invasion_prep_speed = "naval_invasion_prep_speed";
    naval_invasion_penalty = "naval_invasion_penalty";
    invasion_preparation = "invasion_preparation";
    amphibious_invasion = "amphibious_invasion";
    amphibious_invasion_defence = "amphibious_invasion_defence";
    naval_invasion_planning_bonus_speed = "naval_invasion_planning_bonus_speed";
    static_anti_air_hit_chance_factor = "static_anti_air_hit_chance_factor";
    static_anti_air_damage_factor = "static_anti_air_damage_factor";
    air_detection = "air_detection";
    /// Detection engine rules (docs/navy.md#detection-modifiers, docs/air.md#detection-modifiers).
    spotting_chance = "spotting_chance";
    /// Engine rule: own naval source detection at the observer's night position.
    night_spotting_chance = "night_spotting_chance";
    navy_visibility = "navy_visibility";
    spotting_chance_against = "spotting_chance_against";
    strategic_bomb_visibility = "strategic_bomb_visibility";
    air_interception_detect_factor = "air_interception_detect_factor";
    air_superiority_detect_factor = "air_superiority_detect_factor";
    encryption_factor = "encryption_factor";
    equipment_conversion_speed = "equipment_conversion_speed";
    ship_refit_speed_factor = "refit_speed";
    ship_repair_speed_factor = "repair_speed_factor";
    naval_equipment_upgrade_xp_cost = "naval_equipment_upgrade_xp_cost";
    equipment_upgrade_xp_cost = "equipment_upgrade_xp_cost";
    land_equipment_upgrade_xp_cost = "land_equipment_upgrade_xp_cost";
    air_equipment_upgrade_xp_cost = "air_equipment_upgrade_xp_cost";
    /// `lend_lease_tension`: the world tension (0..1) the country needs before it may send
    /// lend-lease, from its economy law.
    lend_lease_tension = "lend_lease_tension";
    /// `license_purchase_cost` (every license) and `license_armor/infantry/air/naval_purchase_cost`
    /// (by equipment family): factors on the civilian factories licenses cost; and
    /// `license_production_speed`, added to the speed of lines making licensed equipment.
    license_purchase_cost = "license_purchase_cost";
    license_armor_purchase_cost = "license_armor_purchase_cost";
    license_infantry_purchase_cost = "license_infantry_purchase_cost";
    license_air_purchase_cost = "license_air_purchase_cost";
    license_naval_purchase_cost = "license_naval_purchase_cost";
    license_production_speed = "license_production_speed";
    /// Subject-side country ideas can adjust the autonomy-level license cost as well.
    license_subject_master_purchase_cost = "license_subject_master_purchase_cost";
    /// Reduction of the technology-difference penalty, separate from base license speed.
    license_tech_difference_speed = "license_tech_difference_speed";
    /// `air_ace_generation_chance_factor` (scales the chance of new aces), `ace_effectiveness_factor`
    /// and `air_ace_bonuses_factor` (scale what aces add to their wings).
    ace_generation = "air_ace_generation_chance_factor";
    ace_effectiveness = "ace_effectiveness_factor" | "air_ace_bonuses_factor";
    /// `opinion_gain_monthly` (+ `_same_ideology`) and their `_factor`s: the monthly opinion an
    /// improve-relations action builds; `improve_relations_maintain_cost_factor` on its upkeep.
    opinion_gain_monthly = "opinion_gain_monthly";
    opinion_gain_monthly_same_ideology = "opinion_gain_monthly_same_ideology";
    opinion_gain_monthly_factor = "opinion_gain_monthly_factor";
    opinion_gain_monthly_same_ideology_factor = "opinion_gain_monthly_same_ideology_factor";
    improve_relations_cost = "improve_relations_maintain_cost_factor";
    /// `power_balance_daily` / `power_balance_weekly`: the change of the active balance of power.
    power_balance_daily = "power_balance_daily";
    power_balance_weekly = "power_balance_weekly";
    /// Air mission modifiers: mission efficiency for air superiority, interception, close air
    /// support and naval / port strikes; less weather and night penalty; more range.
    air_superiority_efficiency = "air_superiority_efficiency";
    air_intercept_efficiency = "air_intercept_efficiency";
    air_cas_efficiency = "air_cas_efficiency";
    air_nav_efficiency = "air_nav_efficiency";
    air_weather_penalty = "air_weather_penalty";
    air_night_penalty = "air_night_penalty";
    air_range_factor = "air_range_factor";
    /// Naval combat modifiers applied to each ship's combat snapshot (see `naval_country_modifiers`).
    navy_capital_ship_attack_factor = "navy_capital_ship_attack_factor";
    navy_screen_attack_factor = "navy_screen_attack_factor";
    navy_submarine_attack_factor = "navy_submarine_attack_factor";
    navy_anti_air_attack_factor = "navy_anti_air_attack_factor";
    naval_speed_factor = "naval_speed_factor";
    navy_submarine_detection_factor = "navy_submarine_detection_factor";
    naval_detection = "naval_detection";
    naval_general_support_factor = "naval_general_support_factor";
    naval_general_support_value_factor = "naval_general_support_value_factor";
    naval_repair_support_factor = "naval_repair_support_factor";
    naval_repair_support_value_factor = "naval_repair_support_value_factor";
    naval_light_gun_hit_chance_factor = "naval_light_gun_hit_chance_factor";
    naval_heavy_gun_hit_chance_factor = "naval_heavy_gun_hit_chance_factor";
    naval_torpedo_hit_chance_factor = "naval_torpedo_hit_chance_factor";
    naval_torpedo_damage_reduction_factor = "naval_torpedo_damage_reduction_factor";
    naval_torpedo_enemy_critical_chance_factor = "naval_torpedo_enemy_critical_chance_factor";
    naval_weather_penalty_factor = "naval_weather_penalty_factor" | "navy_weather_penalty";
    /// Convoy war: raiders' and escorts' efficiency; and organisation after a paradrop.
    convoy_raiding_efficiency_factor = "convoy_raiding_efficiency_factor";
    convoy_escort_efficiency = "convoy_escort_efficiency";
    paradrop_organization_factor = "paradrop_organization_factor";
    paratrooper_weight_factor = "paratrooper_weight_factor";
    extra_paratrooper_supply_grace = "extra_paratrooper_supply_grace";
    command_abilities_cost_factor = "command_abilities_cost_factor";
    air_invasion_preparation = "air_invasion_preparation";
    paratrooper_aa_defense = "paratrooper_aa_defense";
    /// `air_training_xp_gain_factor`: country air experience from training wings.
    air_training_xp_gain_factor = "air_training_xp_gain_factor";
    air_fuel_consumption_factor = "air_fuel_consumption_factor";
    air_mission_xp_gain_factor = "air_mission_xp_gain_factor";
    /// `special_project_speed_factor`: daily special project progress.
    special_project_speed_factor = "special_project_speed_factor";
    /// Production enables are numeric in the installed techs (including 0.5).
    nuclear_production = "nuclear_production";
    thermonuclear_production = "thermonuclear_production";
    nuclear_production_factor = "nuclear_production_factor";
    thermonuclear_production_factor = "thermonuclear_production_factor";
    /// Flight accident factor; both air accident modifier keys add to this estimate.
    air_accidents = "air_accidents" | "air_accidents_factor";
    war_stability_factor = "war_stability_factor";
    defensive_war_stability_factor = "defensive_war_stability_factor";
    offensive_war_stability_factor = "offensive_war_stability_factor";
    weekly_casualties_war_support = "weekly_casualties_war_support";
    army_leader_cost_factor = "army_leader_cost_factor";
    annex_cost_factor = "annex_cost_factor";
    puppet_cost_factor = "puppet_cost_factor";
    supply_node_range = "supply_node_range";
    supply_combat_penalties_on_core_factor = "supply_combat_penalties_on_core_factor";
    extra_marine_supply_grace = "extra_marine_supply_grace";
    special_forces_out_of_supply_factor = "special_forces_out_of_supply_factor";
    naval_coordination = "naval_coordination";
    screening_efficiency = "screening_efficiency";
    positioning = "positioning";
    convoy_retreat_speed = "convoy_retreat_speed";
    naval_critical_score_chance_factor = "naval_critical_score_chance_factor";
}

impl CountryMods {
    /// Whether the simulation models `key`. Derived from [`Self::add`], so a key wired there is supported
    /// without a second list to keep in step.
    pub fn supports(key: &str) -> bool {
        // Evaluated per project from the original modifier sources, not summed here.
        if (key.starts_with("sp_") || key.starts_with("specialization_")) && key.ends_with("_speed_factor") {
            return true;
        }
        let mut probe = Self::default();
        probe.add(key, 1.0);
        probe != Self::default()
    }

    /// Adds one modifier; keys the simulation does not model are ignored.
    pub fn add(&mut self, key: &str, v: f32) {
        if let Some((index, suffix)) = license_equipment_key(key) {
            let Some(m) = self.license_equipment.get_mut(index) else { return };
            let field = match suffix {
                "_cost_factor" => &mut m.cost,
                "_production_speed_factor" => &mut m.speed,
                _ => &mut m.tech_difference,
            };
            *field += v;
            return;
        }
        let resource = |name: &str| res::NAMES.iter().position(|&n| n == name);
        if let Some(i) = key.strip_prefix("local_resources_").and_then(|k| k.strip_suffix("_factor")).and_then(resource) {
            if let Some(cell) = self.resource_factor.get_mut(i) {
                *cell += v;
            }
            return;
        }
        if let Some(i) = key.strip_prefix("country_resource_").and_then(resource) {
            if let Some(cell) = self.country_resource.get_mut(i) {
                *cell += v;
            }
            return;
        }
        // `experience_gain_factor` scales what every branch gains.
        if key == "experience_gain_factor" {
            self.army_experience_factor += v;
            self.navy_experience_factor += v;
            self.air_experience_factor += v;
            return;
        }
        let field = match key {
            "consumer_goods_expected_value" => {
                self.consumer_goods_set = true;
                &mut self.consumer_goods
            }
            "consumer_goods_factor" => &mut self.consumer_goods_factor,
            "energy_scale_per_trade_factory_export_factor" => &mut self.energy_trade_export_factor,
            "min_export" => {
                self.min_export_set = true;
                &mut self.min_export
            }
            _ => match self.keyed_field(key) {
                Some(field) => field,
                None => return,
            },
        };
        *field += v;
    }

    /// Consumer goods share per mille, or `default` when no law sets it.
    #[cfg(test)]
    pub fn consumer_goods_per_mille(&self, default: i64) -> i64 {
        (self.consumer_goods_fraction(default) * 1000.0) as i64
    }

    pub fn consumer_goods_fraction(&self, default: i64) -> f64 {
        let expected =
            if self.consumer_goods_set || self.consumer_goods != 0.0 { self.consumer_goods as f64 } else { default as f64 / 1000.0 };
        (expected * (1.0 + self.consumer_goods_factor as f64).max(0.0)).clamp(0.0, 1.0)
    }

    /// The share of each resource offered on the trade market, or `default`
    /// when no law sets one; laws sum, as all modifiers do.
    pub fn min_export_share(&self, default: f32) -> f32 {
        if self.min_export_set || self.min_export != 0.0 { self.min_export.clamp(0.0, 1.0) } else { default }
    }
}

/// The 2025-11-19 developer diary says energy scales the *sum* of factory,
/// construction, or dockyard output modifiers only when that sum is positive.
/// A negative sum keeps its full penalty even at zero energy.
pub fn energy_scaled_positive_modifier(total: f64, coverage: f32) -> f64 {
    if total > 0.0 { total * if coverage.is_finite() { coverage.clamp(0.0, 1.0) as f64 } else { 0.0 } } else { total }
}

#[cfg(test)]
#[path = "modifiers_unit_tests.rs"]
mod tests;
