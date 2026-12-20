//! Single field/type/default table for the simulation's define values.
//! The explicit initialization order preserves the previous constructor order,
//! including nested rule constructors and collection allocations.
use super::*;

macro_rules! define_constants {
    (fields { $( $(#[$doc:meta])* $field:ident: $ty:ty = $default:expr; )* }
     initialization_order { $($initialize:ident,)* }) => {
        /// All game balance constants used by the simulation.
        /// Fields mirror the corresponding `NDefines` keys.
        #[derive(Debug, Clone)]
        pub struct Defines { $( $(#[$doc])* pub $field: $ty, )* }

        impl Default for Defines {
            fn default() -> Self {
                macro_rules! initial_value { $( ($field) => { $default }; )* }
                Self { $($initialize: initial_value!($initialize),)* }
            }
        }
    };
}

define_constants! {
    fields {
    /// NCountry: days between random event checks for each country.
    event_process_offset: u32 = 20;
    /// NCountry recruitment parameters; application is an engine rule.
    local_manpower_accessible_non_core_factor: Option<f64> = Some(0.02);
    max_non_core_manpower_factor: Option<f64> = Some(1.0);
    /// NDiplomacy: autonomy-level change rules and costs.
    autonomy_level_change_sanctuary: u16 = 30;
    autonomy_level_change_pp_cost_base: f32 = 50.0;
    autonomy_level_change_pp_annex: i32 = 300;
    autonomy_level_change_pp_free: i32 = 300;
    max_score_diff_to_change_autonomy: f32 = 10.0;
    /// NDiplomacy: daily freedom gained when a subject exports resources to its overlord.
    resource_sent_autonomy_daily_base: f32 = 0.0;
    resource_sent_autonomy_daily_factor: f32 = 0.005;
    /// NDiplomacy: autonomy-score points the subject gains per 100 construction
    /// points its overlord invests in the subject's territory (negative: loses).
    master_build_autonomy_factor: f32 = -0.7;
    /// NDiplomacy: autonomy score needed to fill the complete scale.
    autonomous_total_score: i32 = 5000;
    /// NOperatives: agency creation, upgrade, and operative recruitment rules.
    agency_creation_days: u16 = 30;
    agency_upgrade_days: u16 = 30;
    agency_creation_factories: i32 = 5;
    /// `NAP_EXPIRY_MONTHS`: a non-aggression pact dissolves this many months after it is signed.
    nap_expiry_months: u32 = 48;
    /// `NAP_UNBREAKABLE_MONTHS`: months after signing during which neither side may leave the pact.
    nap_unbreakable_months: u32 = 12;
    /// `NAP_FORCE_BALANCE_RULE_MONTHS`: the border force ratio needed to break it steps down this often.
    nap_force_balance_rule_months: u32 = 6;
    /// `NAP_BREAK_FORCE_BALANCE_1..3`: the border force ratio (own : their) needed, by stage.
    nap_break_force_balance: [f32; 3] = [2.0, 1.0, 0.5];
    operative_recruitment_days: u16 = 30;
    crypto_base_strength: u32 = 12000;
    crypto_strength_per_level: u32 = 4250;
    crypto_active_days: u16 = 30;
    /// Days a captured operative stays in the captor's cells.
    operative_capture_days: u16 = 270;
    /// Per unit of collaboration: the cut to the surrender limit, and the
    /// compliance an annexed state starts with.
    collab_surrender_reduction: f32 = 0.15;
    collab_compliance: f32 = 1.0;
    /// Weight of the best battalion's armour / piercing against the average.
    armor_vs_average: f32 = 0.4;
    pen_vs_average: f32 = 0.4;
    // ── Supply ──────────────────────────────────────────────────────────────
    supply_capital: i32 = 8000;
    supply_hub: i32 = 5000;
    supply_rail: i32 = 2000;
    // NSupply
    railway_base_flow: f32 = 10.0;
    railway_flow_per_level: f32 = 5.0;
    railway_flow_penalty_per_damaged: f32 = 5.0;
    max_railway_level: u8 = 5;
    railway_min_flow: f32 = 5.0;
    /// NSupply: captured railway conversion cooldowns, in days.
    railway_conversion_cooldown: u16 = 10;
    railway_conversion_cooldown_core: u16 = 5;
    railway_conversion_cooldown_civilwar: u16 = 0;
    /// NSupply train logistics rules.
    default_starting_train_ratio: f32 = 1.0;
    supply_points_per_train: f32 = 1.0;
    num_railways_train_factor: f32 = 0.03;
    min_train_supply_factor: f32 = 0.5;
    min_train_requirement: f32 = 2.0;
    capital_supply_base: f32 = 5.0;
    capital_supply_civilian_factories: f32 = 0.3;
    capital_supply_military_factories: f32 = 0.6;
    capital_supply_dockyards: f32 = 0.4;
    capital_initial_supply_flow: f32 = 5.0;
    capital_starting_penalty_per_province: f32 = 0.5;
    capital_added_penalty_per_province: f32 = 1.2;
    node_initial_supply_flow: f32 = 2.8;
    node_starting_penalty_per_province: f32 = 0.5;
    node_added_penalty_per_province: f32 = 0.7;
    node_flow_bonus_per_rail_level: f32 = 0.34;
    supply_hub_full_motorization_bonus: f32 = 2.2;
    supply_hub_full_motorization_truck_cost: f32 = 60.0;
    supply_hub_motorization_marginal_effect_decay: f32 = 1.6;
    /// Engine rule (docs/economy-supply.md#reinforcement-distance): days of
    /// reinforcement travel per railway / truck province crossed
    /// (`NSupply.RAILWAY_ / TRUCK_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED`), the
    /// longest travel (`SUPPLY_PATH_MAX_DISTANCE`) and the slowest delivery
    /// (`NCountry.REINFORCEMENT_DELIVERY_SPEED_MIN`).
    reinforce_rail_days: f32 = 0.3;
    reinforce_truck_days: f32 = 0.01;
    reinforce_naval_days: f32 = 0.08;
    reinforce_max_days: f32 = 15.0;
    reinforce_delivery_min: f32 = 0.6;
    naval_base_initial_supply_flow: f32 = 3.3;
    naval_base_starting_penalty_per_province: f32 = 0.84;
    naval_base_added_penalty_per_province: f32 = 1.1;
    naval_base_flow: f32 = 5.0;
    naval_flow_per_level: f32 = 3.0;
    supply_flow_drop_reduction_at_max_infra: f32 = 0.30;
    supply_flow_penalty_crossing_rivers: f32 = 0.20;
    infra_to_supply: f32 = 0.3;
    vp_to_supply_base: f32 = 0.2;
    vp_to_supply_bonus_conversion: f32 = 0.05;
    supply_base_mult: f32 = 0.2;
    army_supply_ratio_speed_gain_per_hour: f32 = 0.01;
    army_max_supply_ratio_gain_per_hour: f32 = 0.15;
    combat_supply_lack_attacker_attack: f32 = -0.25;
    combat_supply_lack_attacker_defend: f32 = -0.65;
    combat_supply_lack_defender_attack: f32 = -0.35;
    combat_supply_lack_defender_defend: f32 = -0.15;
    /// Out of supply (NMilitary / NSupply): the most attrition, the hourly
    /// equipment loss per point of attrition, the supply ratio below which
    /// attrition starts, the organisation cap when fully cut off, and the
    /// most organisation recovery lost.
    out_of_supply_attrition: f32 = 0.20;
    attrition_equipment_loss_chance: f32 = 0.005;
    /// Engine rule: the attrition level of a division in deep snow while at war (see `winter_attrition_millionths`).
    winter_attrition_level: f32 = 0.2;
    /// `NMilitary.RELIABILITY_ORG_REGAIN` (-0.3), `RELIABILITY_ORG_MOVING` (-1.0) and
    /// `RELIABILITY_WEATHER` (3.0): how a division's missing reliability (1 - reliability) scales
    /// its organisation regain, its organisation loss on the move and the weather's toll.
    reliability_org_regain: f32 = -0.3;
    reliability_org_moving: f32 = -1.0;
    reliability_weather: f32 = 3.0;
    base_mobilization_speed: Option<f64> = None;
    truck_natural_attrition: Option<f64> = None;
    truck_natural_attrition_factor: Option<f64> = None;
    acclimatization_speed_gain: f32 = 0.15;
    acclimatization_in_combat_speed_factor: f32 = 3.0;
    acclimatization_loss_speed_factor: f32 = 2.0;
    /// `NMilitary.HOURLY_ORG_MOVEMENT_IMPACT` (-0.2): organisation (points) a moving army loses an hour.
    hourly_org_movement_impact: f32 = -0.2;
    /// `EXPERIENCE_LOSS_FACTOR`: the share of a division's experienced soldiers that dies with the
    /// manpower it loses.
    experience_loss_factor: f32 = 1.0;
    experience_combat_factor: f32 = 0.25;
    unit_exp_levels: [f32; 4] = [0.1, 0.3, 0.75, 0.9];
    base_capture_equipment_ratio: f32 = 0.0;
    /// `REINFORCE_CHANCE`: the hourly chance a division in reserve joins a battle with room in its front line.
    reinforce_chance: f32 = 0.02;
    /// `SPEED_REINFORCEMENT_BONUS`: added for each 100% a division's speed exceeds infantry's (up to 200%).
    speed_reinforcement_bonus: f32 = 0.01;
    /// `ARMY_INITIATIVE_REINFORCE_FACTOR`: the division's initiative, times this, is added to the chance.
    army_initiative_reinforce_factor: f32 = 0.25;
    dig_in_factor: f32 = 0.02;
    /// `NMilitary.TRAINING_ATTRITION`: the attrition level units in training (field exercise) suffer.
    training_attrition: f32 = 0.05;
    /// `NMilitary.SPECIAL_FORCES_CAP_BASE` / `SPECIAL_FORCES_CAP_MIN`: special forces battalions allowed per non-special battalion, and at least.
    special_forces_cap_base: f32 = 0.05;
    special_forces_cap_min: f32 = 24.0;
    /// `NAir.MIN_PLANE_COUNT_PARADROP` and `BASE_UNIT_WEIGHT_IN_TRANSPORT_PLANES`: the fewest
    /// transport planes a paradrop needs, and the men one plane carries (C3).
    /// `NCountry.AIR_SUPPLY_CONVERSION_SCALE`: supply points one transport plane on an air supply mission delivers a day (C4a).
    air_supply_scale: f32 = 0.01;
    /// `NAir.AIR_INVASION_PREPARE_DAYS`, `AIR_INVASION_PLAN_CAP` and `BASE_AIR_INVASION_DIVISION_CAP` (C4b).
    air_invasion_prepare_days: u32 = 7;
    air_invasion_plan_cap: u32 = 1000;
    air_invasion_division_cap: u32 = 1000;
    /// `NNavy.NAVAL_INVASION_PREPARE_DAYS`, `NAVAL_INVASION_PLAN_CAP` and `BASE_NAVAL_INVASION_DIVISION_CAP` (C4c).
    /// `NNavy.AMPHIBIOUS_LANDING_PENALTY`, `AMPHIBIOUS_INVADE_SPEED_BASE`, `AMPHIBIOUS_INVADE_MOVEMENT_COST`, `AMPHIBIOUS_INVADE_ATTACK_LOW`/`_HIGH` (C4d).
    amphibious_landing_penalty: f32 = -0.5;
    amphibious_invade_speed: f32 = 0.5;
    amphibious_invade_cost: f32 = 24.0;
    amphibious_invade_attack_low: f32 = 0.2;
    amphibious_invade_attack_high: f32 = 1.0;
    amphibious_invade_defend_low: f32 = 1.5;
    amphibious_invade_defend_high: f32 = 1.0;
    naval_invasion_prepare_days: u32 = 60;
    naval_invasion_plan_cap: u32 = 1;
    naval_invasion_division_cap: u32 = 4;
    /// `NProduction.EQUIPMENT_BASE_LEND_LEASE_WEIGHT` x `EQUIPMENT_LEND_LEASE_WEIGHT_FACTOR`: convoys one `lend_lease_cost` point takes.
    convoys_per_lend_lease_point: f32 = 0.01;
    /// `NProduction.LEND_LEASE_DELIVERY_TOTAL_DAYS`: length, in days, of one lend-lease delivery cycle.
    lend_lease_delivery_days: u32 = 30;
    /// `NAI.LENDLEASE_FRACTION_OF_STOCKPILE`: the share of its stock the AI offers as lend-lease;
    /// the diplomacy panel's one-click lend-lease uses it too.
    lend_lease_stockpile_fraction: f32 = 0.25;
    /// `NProduction` licensed production: `BASE_LICENSE_IC_COST` and `LICENSE_IC_COST_YEAR_INCREASE`
    /// (civilian factories a license costs, plus per year of the model after 1936), and the speed
    /// of lines making licensed equipment: `LICENSE_EQUIPMENT_BASE_SPEED`, `_TECH_SPEED_PER_YEAR`
    /// up to `_TECH_SPEED_MAX_YEARS` of technology difference, and `_SPEED_NOT_FACTION`.
    license_base_cost: f32 = 1.0;
    /// `NMilitary.BORDER_WAR_VICTORY`, `BORDER_WAR_ATTRITION_FACTOR` and
    /// `BORDER_WAR_WIN_DAYS_AGAINST_EMPTY_OPPONENTS`.
    border_war_victory: f32 = 0.8;
    /// `NMarket`: `PURCHASE_CONTRACT_DELIVERY_TOTAL_DAYS`, `IC_TO_CIC_FACTOR`,
    /// `MAX_CIV_FACTORIES_PER_CONTRACT`, `LOW_/HIGH_PRICE_LEVEL_FACTOR` and
    /// `PURCHASE_CONTRACT_SUBSIDY_BONUS_SPEED_FACTOR`; `NProduction.BASE_FACTORY_SPEED` (CIC a
    /// civilian factory pays a day).
    market_delivery_days: u32 = 30;
    market_ic_to_cic: f32 = 2.0;
    market_max_factories: u32 = 15;
    market_low_price: f32 = 0.75;
    market_high_price: f32 = 1.25;
    market_subsidy_speed: f32 = 1.0;
    base_civ_factory_speed: f32 = 4.0;
    /// `NDiplomacy.EQUIPMENT_PURCHASE_ACCEPTANCE_SAME_IDEOLOGY`, `_NON_AGGRESSION_PACT`,
    /// `_COMPETING_FACTIONS`, `_EMBARGO`; `EMBARGO_COST` (political power).
    market_accept_same_ideology: f32 = 15.0;
    market_accept_nap: f32 = 25.0;
    market_accept_competing_factions: f32 = -30.0;
    market_accept_embargo: f32 = -200.0;
    embargo_cost: f32 = 100.0;
    /// NAir port strikes: `NAVAL_STRIKE_TARGETTING_TO_AMOUNT`, `NAVAL_STRIKE_DAMAGE_TO_STR`,
    /// `NAVAL_STRIKE_BASE_STR_TO_PLANES_RATIO`.
    port_strike_targetting: f32 = 0.3;
    port_strike_damage_to_str: f32 = 1.0;
    port_strike_planes_ratio: f32 = 0.03;
    /// NNavy ship anti-air against planes: `SHIP_TO_FLEET_ANTI_AIR_RATIO`,
    /// `ANTI_AIR_POW_ON_INCOMING_AIR_DAMAGE`, `ANTI_AIR_MULT_ON_INCOMING_AIR_DAMAGE`,
    /// `MAX_ANTI_AIR_REDUCTION_EFFECT_ON_INCOMING_AIR_DAMAGE`, `ANTI_AIR_ATTACK_TO_AMOUNT`,
    /// `ANTI_AIR_TARGETTING_TO_CHANCE`.
    ship_to_fleet_anti_air: f32 = 0.25;
    ship_anti_air_pow: f32 = 0.225;
    ship_anti_air_mult: f32 = 0.18;
    ship_anti_air_max_reduction: f32 = 0.75;
    ship_anti_air_to_amount: f32 = 0.01;
    ship_anti_air_chance: f32 = 0.2;
    ship_anti_air_targeting: f32 = 0.9;
    /// NNavy strike target picking: `NAVAL_COMBAT_AIR_SUB/SCREEN/CAPITAL/CARRIER_TARGET_SCALE`,
    /// `NAVAL_COMBAT_AIR_STRENGTH_TARGET_SCORE`, `NAVAL_COMBAT_AIR_LOW_AA_TARGET_SCORE`.
    naval_air_target_sub: f32 = 10.0;
    naval_air_target_screen: f32 = 10.0;
    naval_air_target_capital: f32 = 50.0;
    naval_air_target_carrier: f32 = 200.0;
    naval_air_target_strength: f32 = 5.0;
    naval_air_target_low_aa: f32 = 5.0;
    /// Training: `NAir.AIR_WING_COUNTRY_XP_FROM_TRAINING_FACTOR`, `AIR_WING_XP_TRAINING_MISSION_GAIN_DAILY`,
    /// `AIR_WING_XP_TRAINING_MISSION_ACCIDENT_FACTOR`; `NNavy.MISSION_DAILY_COUNTRY_EXP_FACTOR`,
    /// `MISSION_DAILY_COUNTRY_EXP_MANPOWER_FACTOR`.
    air_training_country_xp: f32 = 0.003;
    air_training_wing_xp: f32 = 7.0;
    air_training_accidents: f32 = 0.2;
    air_wing_xp_max: f32 = 1000.0;
    air_wing_training_max: f32 = 300.0;
    air_wing_xp_levels: [f32;4] = [100.0,300.0,700.0,900.0];
    air_wing_xp_killed: f32 = 300.0;
    air_wing_xp_friendly_reduction: f32 = 0.3;
    air_wing_xp_combat: f32 = 0.8;
    air_wing_xp_ground: f32 = 0.28;
    air_wing_xp_recon: f32 = 0.05;
    air_recon: AirReconRules = AirReconRules::default();
    air_wing_experience_min: AirWingExperienceModifiers = AirWingExperienceModifiers {attack:-0.15,agility:-0.15,night_penalty:0.15,accidents:0.5};
    air_wing_experience_max: AirWingExperienceModifiers = AirWingExperienceModifiers {attack:0.2,agility:0.3,night_penalty:-0.2,accidents:-1.0};
    navy_training_country_xp: f32 = 0.001;
    navy_training_manpower_xp: f32 = 0.006;
    /// `NNavy.TRAINING_DAILY_COUNTRY_EXP_MANPOWER_RATIO_FACTOR`, `_SHIP_RATIO_FACTOR` and
    /// `TRAINING_MAX_DAILY_COUNTRY_EXP` (the navy's): the defines' own training formula.
    navy_training_manpower_ratio_xp: f32 = 0.01;
    navy_training_ship_ratio_xp: f32 = 300.0;
    navy_training_max_daily: f32 = 1.0;
    navy_ship_experience: NavyShipExperienceRules = NavyShipExperienceRules::default();
    carrier_battle: CarrierBattleRules = CarrierBattleRules::default();
    supply_routing: SupplyRoutingRules = SupplyRoutingRules::default();
    prison_preferred_vp: u32 = 5;
    missile_launcher_capacity: u32 = 10;
    missile_launcher_slots: u32 = 1;
    division_same_battalion_xp_drop: f32 = 0.0;
    division_changed_battalion_xp_drop: f32 = 0.5;
    /// NDiplomacy relations: improve-relations cost and daily upkeep (same / different ideology),
    /// remembered lend-lease (`MAX_REMEMBERED_LEASED_IC`, `MAX_OPINION_FOR_LEASED_IC`,
    /// `MONTHLY_LEASED_IC_DECAY`), `OPINION_FOR_DEMO_FROM_WT_GENERATION`, the opinion factor of
    /// equipment purchases and the `LICENSE_ACCEPTANCE_*` terms.
    improve_relation_cost: f32 = 10.0;
    improve_relation_same_cost: f32 = 0.2;
    improve_relation_diff_cost: f32 = 0.4;
    leased_ic_max: f32 = 1000.0;
    leased_ic_opinion: f32 = 30.0;
    leased_ic_decay: f32 = 35.0;
    opinion_demo_wt: f32 = -2.0;
    market_accept_opinion: f32 = 1.1;
    license_accept_opinion: f32 = 0.4;
    /// Native diplomatic reasons consume signed whole points, not f32 coefficients.
    license_accept_puppet: i32 = 15;
    license_accept_tech_year: i32 = 2;
    license_accept_tech_base: i32 = 10;
    license_accept_same_faction: i32 = 20;
    /// `NAI.DIPLOMATIC_ACTION_GOOD_BAD_RATIO_THRESHOLD` (1): the integer
    /// acceptance score an AI needs to accept a production license request.
    diplomatic_good_bad_threshold: i32 = 1;
    /// `NRailwayGun.BASE_CAPTURE_CHANCE` (0.2), borrowed as the share of a
    /// captured supply hub's reserved trucks the captor seizes (engine rule).
    hub_truck_capture_share: f32 = 0.2;
    /// `NAI.EQUIPMENT_MARKET_UPDATE_FREQUENCY_DAYS`, `_MAX_CIVS_FOR_PURCHASES_RATIO`,
    /// `_BASE_MARKET_RATIO`, `_DEFAULT_CIC_CHUNK_FOR_SALE`, `_NR_DELIVERIES_SOFT_MAX`.
    ai_market_every: u32 = 11;
    ai_market_civ_ratio: f32 = 0.1;
    ai_market_sale_ratio: f32 = 0.2;
    ai_market_chunk_cic: f32 = 150.0;
    ai_market_deliveries: u32 = 10;
    border_war_attrition: f32 = 0.1;
    border_war_empty_days: u32 = 14;
    border_war_rejoin_hours: i32 = -1;
    /// `NAir` aces: `ACE_EARN_CHANCE_BASE` and `_PLANES_MULT` (percent), `ACE_DEATH_CHANCE_BASE`,
    /// `_PLANES_MULT` (percent) and `ACE_DEATH_BY_OTHER_ACE_CHANCE`, `ACE_WING_SIZE` and
    /// `ACE_WING_SIZE_MAX_BONUS`.
    ace_earn_chance_base: f32 = 0.01;
    ace_earn_chance_planes: f32 = 0.005;
    ace_death_chance_base: f32 = 0.005;
    ace_death_chance_planes: f32 = 0.001;
    ace_death_by_other_ace: f32 = 1.0;
    ace_wing_size: f32 = 100.0;
    ace_wing_size_max_bonus: f32 = 2.0;
    /// NAir flight-accident defines. Base is a percentage; daily integration is estimated.
    air_accident_chance_base: f32 = 0.1;
    air_accident_balance: f32 = 0.10;
    air_accident_reliability: f32 = 2.0;
    air_accident_effect: f32 = 0.007;
    carrier_accident_mult: f32 = 1.5;
    carrier_size_increment: i32 = 10;
    submarine_carrier_size_increment: i32 = 3;
    carrier_sortie_efficiency: f32 = 0.5;
    carrier_transfer_reinforce_hours: u32 = 48;
    /// `NDiplomacy.LL_TO_OVERLORD_AUTONOMY_DAILY_BASE`/`_FACTOR` and `LL_TO_PUPPET_…`: autonomy a
    /// subject gains lend-leasing to its overlord, and loses receiving lend-lease from it.
    ll_to_overlord_autonomy_base: f32 = 0.0;
    ll_to_overlord_autonomy_factor: f32 = 0.05;
    ll_to_puppet_autonomy_base: f32 = 0.0;
    ll_to_puppet_autonomy_factor: f32 = -0.01;
    /// `NAI` lend-lease: `LENDLEASE_FRACTION_OF_PRODUCTION`, `MINIMUM_MONTHLY_LEND_LEASE_EQUIPMENT`,
    /// `MINIMUM_EQUIPMENT_TO_ASK_LEND_LEASE`, `DIPLOMACY_LEND_LEASE_MONTHS_TO_CANCEL`,
    /// `PROPOSE_LEND_LEASE_AIDESIRE_SAME_IDEOLOGY` and `_CIVIL_WAR`.
    ai_lend_lease_production_fraction: f32 = 0.5;
    ai_lend_lease_min_monthly: i64 = 10;
    ai_lend_lease_min_to_ask: i64 = -100;
    ai_lend_lease_months_to_cancel: u32 = 1;
    ai_lend_lease_same_ideology: i32 = 40;
    ai_lend_lease_same_ideology_civil_war: i32 = 25;
    /// `NAI.PRODUCTION_EQUIPMENT_SURPLUS_FACTOR`: share of the equipment in use the AI keeps in stock.
    ai_production_surplus_factor: f32 = 0.8;
    /// `NAI.WANTED_LAND_PLANES_PER_DIVISION`: land-based planes the AI wants per division.
    ai_wanted_planes_per_division: f32 = 20.0;
    /// `NAI.RESEARCH_*`: how the AI weighs a technology besides its `ai_will_do`.
    ai_research_ahead_factor: f32 = 4.0;
    ai_research_max_ahead: f32 = 3.0;
    ai_research_years_behind_factor: f32 = 0.2;
    ai_research_length_factor: f32 = 3.0;
    ai_research_base_days: f32 = 60.0;
    ai_research_bonus_factor: f32 = 5.0;
    ai_research_truncation: f32 = 0.75;
    license_cost_per_year: f32 = 1.0;
    license_base_speed: f32 = -0.25;
    license_speed_per_year: f32 = -0.05;
    license_speed_max_years: u32 = 4;
    license_speed_not_faction: f32 = -0.10;
    license_upgrade_xp_factor: f64 = 2.0;
    license_speed_no_license: f32 = -0.50;
    /// `NTechnology.LICENSE_PRODUCTION_TECH_BONUS`: speed when researching the licensed model.
    license_research_bonus: f32 = 0.2;
    license_min_active_days: u32 = 30;
    mio_enable_task_capacity: bool = false;
    opinion_min: i32 = -100;
    opinion_max: i32 = 100;
    /// Per-template trust limits, distinct from the final relation opinion caps.
    trust_min: i32 = -100;
    trust_max: i32 = 100;
    conversion_speed_bonus: f32 = 0.0;
    land_conversion_ic_factor: f64 = 0.9;
    land_conversion_resource_min: f64 = 0.0;
    mio_initial_task_capacity: i32 = 0;
    mio_policy_attach_cost: f32 = 25.0;
    mio_policy_cooldown: u32 = 180;
    amphibious_landing_penalty_decrease: f32 = 3.5;
    naval_invasion_planning_gain: f32 = 0.02;
    naval_invasion_planning_malus: f32 = 0.0;
    air_supply_expiration_hours: u32 = 168;
    air_supply_priority_factor: f32 = 100.0;
    air_mission_command_power_costs: Vec<f32> = (0..20).map(|i| if i == 10 { 0.05 } else { 0.0 }).collect();
    air_mission_fuel_costs: Vec<f32> = vec![1.0, 1.0, 0.2, 1.0, 1.0, 1.0, 1.0, 0.75, 1.2, 1.2, 1.0, 0.6, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    air_fuel_cost_mult: f32 = 0.35;
    air_paradrop_experience_scale: f32 = 0.03;
    transport_plane_fuel: f32 = 1.0;
    attache_mastery_transfer: f32 = 0.1;
    mastery_target_manpower: f32 = 100_000.0;
    mastery_training_factor: f32 = 0.1;
    mastery_max_monthly: f32 = 40.0;
    mastery_min_daily: f64 = 0.0;
    mastery_bank_rate: f64 = 0.25;
    mastery_bank_max: f64 = 200.0;
    mastery_hq_per_skill: f64 = 0.01;
    /// Raw NDoctrines mission order; preserve appended mission entries.
    naval_mission_mastery_factors: Vec<f64> = vec![0.0, 0.2, 0.05, 0.3, 0.2, 0.2, 0.2, 0.0, 0.0, 0.0];
    aircraft_thrust_weight_agility_factor: f64 = 0.5;
    aircraft_single_naval_armament_category: bool = true;
    lend_lease_field_experience_scale: f32 = 0.0005;
    lend_lease_air_experience_scale: f32 = 0.5;
    air_field_experience_scale: f32 = 0.0004;
    air_field_experience_factor: f32 = 0.7;
    air_field_experience_max_per_day: f32 = 2.0;
    air_interception_distance_scale: f32 = 50.0;
    air_interception_damage_scale: f32 = 0.3;
    air_disruption_factor: f32 = 4.0;
    air_disruption_factor_carrier: f32 = 6.0;
    air_disruption_speed_factor: f32 = 1.0;
    air_disruption_agility_factor: f32 = 0.0;
    air_disruption_attack_factor: f32 = 0.0;
    air_disruption_detection_factor: f32 = 1.0;
    air_disruption_defence_defence_factor: f32 = 0.5;
    air_disruption_defence_speed_factor: f32 = 1.0;
    air_disruption_defence_attack_factor: f32 = 0.5;
    parachute_failed_equipment_div: f32 = 50.0;
    parachute_failed_manpower_div: f32 = 100.0;
    parachute_failed_strength_div: f32 = 10.0;
    parachute_disrupted_equipment_div: f32 = 1.5;
    parachute_disrupted_manpower_div: f32 = 1.9;
    parachute_disrupted_strength_div: f32 = 2.2;
    parachute_penalty_randomness: f32 = 0.1;
    parachute_disrupted_aa_penalty: f32 = 1.0;
    supply_convoy_factor: f32 = 0.25;
    /// `NProduction` energy constants (docs/economy-supply.md#script-energy-evidence): energy per coal, a country's
    /// base energy, the per-factory base cost, its growth per factory and its cap.
    energy_per_coal: f32 = 9.0;
    base_country_energy: f32 = 10.0;
    base_energy_cost: f32 = 0.25;
    energy_scaling_cost: f32 = 0.0225;
    energy_trade_export_scale: f32 = 0.25;
    relation_trade_factor: f64 = 1.0;
    faction_kick_truce_days: u32 = 60;
    faction_kick_min_membership_days: u32 = 90;
    faction_reinvite_days: u32 = 90;
    faction_theaters: FactionTheaterRules = FactionTheaterRules::default();
    spymaster: Option<SpymasterRules> = None;
    mastery_sharing_monthly: f32 = 10.0;
    mastery_sharing_per_commander: f32 = 2.0;
    consumer_goods_min_factories: i64 = 1;
    consumer_goods_min_fraction: f64 = 0.1;
    bombing: BombingRules = Default::default();
    naval_search: NavalSearchRules = Default::default();
    army_hq: ArmyHqRules = Default::default();
    naval_condition: NavalConditionRules = Default::default();
    naval_position: NavalPositionRules = Default::default();
    naval_mines: NavalMineRules = Default::default();
    naval_shore: ShoreBombardmentRules = Default::default();
    decision_runtime: DecisionRuntimeRules = Default::default();
    energy_cost_cap: f32 = 6.6;
    /// `NProduction.BASE_FACTORY_SPEED`, `_MIL`, `_NAV`: what a civilian factory, a military factory
    /// and a dockyard give a day with no energy (4, 3.5, 2).
    factory_speed: [f32; 3] = [4.0, 3.5, 2.0];
    /// `NProduction.POWERED_FACTORY_SPEED`, `_MIL`, `_NAV`: the same with full energy (5, 4.5, 2.5).
    /// The endpoints for the energy interpolation (docs/economy-supply.md#script-energy-evidence).
    powered_factory_speed: [f32; 3] = [5.0, 4.5, 2.5];
    /// NProduction line limits and same-hull conversion constants.
    naval_line_max: u32 = 10;
    naval_capital_line_max: u32 = 5;
    naval_refit_base_cost: f32 = 0.2;
    /// NMilitary legacy upgrade costs, stored in hundredths of navy XP.
    naval_upgrade_base_xp: i32 = 2500;
    naval_upgrade_ramp_xp: i32 = 500;
    naval_refit_cancel_max: f32 = 0.2;
    naval_refit_resource_min: f32 = 0.2;
    naval_refit_damage_progress: f32 = 0.5;
    production_resource_lack_penalty: f32 = -0.05;
    /// NNavy default repair budget; NBuildings per-port-level repair strength.
    naval_repair_ratio: f32 = 0.25;
    naval_repair_strength: f32 = 0.05;
    /// NNavy strength triggers and maximum split group; priority is low/medium/high.
    naval_repair_return_strength: [f32;3] = [0.45,0.65,0.90];
    naval_repair_return_fraction: [f32;3] = [0.2;3];
    naval_repair_dying_strength: f32 = 0.2;
    naval_repair_split_size: u32 = 5;
    naval_ally_repair_wait_hours: u32 = 48;
    /// `NTechnology.MAX_TECH_SHARING_BONUS`: the most technology sharing adds to one research (0.5).
    max_tech_sharing_bonus: f32 = 0.5;
    /// `NCountry.GIE_MAX_LEGITIMACY` (100) and `GIE_LIBERATED_NATION_DAILY_LEGITIMACY_CHANGE` (-1.5):
    /// a government in exile's legitimacy cap, and its daily change once its land is liberated.
    gie_max_legitimacy: f32 = 100.0;
    gie_liberated_daily_legitimacy: f32 = -1.5;
    /// Capitulation into exile (`NCountry.GIE_*`): starting legitimacy per percent of war
    /// contribution (0.5) and per week of war (1.0); the most of the stockpile kept (0.1) and the
    /// legitimacy needed to keep any (5); the share of divisions that escape (0.1), both scaled by
    /// starting legitimacy.
    gie_legitimacy_per_contribution: f32 = 0.5;
    gie_legitimacy_per_war_week: f32 = 1.0;
    gie_stockpile_transfer_max: f32 = 0.1;
    gie_stockpile_transfer_min_legitimacy: f32 = 5.0;
    gie_escaping_divisions_ratio: f32 = 0.1;
    /// Exile manpower (`NCountry`): the share of the pool kept on capitulation
    /// (`COUNTRY_MANPOWER_CAPITULATED_FREE_POOL_FACTOR`, 0.1) and on moving to another host
    /// (`GIE_EXILE_TRANSFER_ON_LEADER_CAPITULATION_MANPOWER_FACTOR`, 0.1); the daily gain per
    /// thousand people of an owned state an enemy holds (`GIE_VETERAN_MANPOWER_CORE_GAIN_FACTOR`
    /// 0.01 for a core, `_NON_CORE_` 0.005); the most that can be gained, in percent of those
    /// states' people (`GIE_MANPOWER_TOTAL_MAX_FACTOR`, 0.5), and the penalty that grows from
    /// `GIE_MANPOWER_RATO_OF_MAX_START_PENALTY` (0.5) of it to `GIE_MANPOWER_GAIN_PENALTY_MAX` (0.95).
    gie_capitulated_manpower_kept: f32 = 0.1;
    gie_transfer_manpower_kept: f32 = 0.1;
    gie_manpower_core_gain: f32 = 0.01;
    gie_manpower_non_core_gain: f32 = 0.005;
    gie_manpower_max_factor: f32 = 0.5;
    gie_manpower_penalty_start: f32 = 0.5;
    gie_manpower_penalty_max: f32 = 0.95;
    /// `GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY` (25): legitimacy an exile needs to raise divisions.
    gie_troop_recruitment_legitimacy: f32 = 25.0;
    /// `GIE_HOST_CIC_FROM_LEGITIMACY_MAX` / `_MIC_` (5 each): the host's factories at full legitimacy.
    gie_host_civ_max: f32 = 5.0;
    gie_host_mil_max: f32 = 5.0;
    /// `GIE_CONVOY_ON_CREATION` (10): convoys a government in exile receives on capitulation.
    gie_convoys_on_creation: i32 = 10;
    /// Escaping divisions: `GIE_ESCAPING_DIVISIONS_XP_BOOST` (0.4) experience added and
    /// `GIE_ESCAPING_DIVISIONS_EQUIPMENT_RATIO` (0.2) of their equipment kept.
    gie_escaping_xp_boost: f32 = 0.4;
    gie_escaping_equipment_ratio: f32 = 0.2;
    /// Exile divisions: `GIE_DIVISION_ATTACK/DEFENSE_BONUS_AGAINST_OCCUPIER` (0.1 each) against a
    /// country holding the exile's cores, `GIE_DIVISION_ATTACK/DEFENSE_BONUS_ON_CORE` (0.1 each)
    /// fighting on its cores.
    gie_attack_vs_occupier: f32 = 0.1;
    gie_defense_vs_occupier: f32 = 0.1;
    gie_attack_on_core: f32 = 0.1;
    gie_defense_on_core: f32 = 0.1;
    /// `GIE_WARSCORE_GAIN_LEGITIMACY_FACTOR` (1): legitimacy per point of war score the exile earns.
    gie_warscore_legitimacy: f32 = 1.0;
    /// `GIE_ESCAPING_DIVISIONS_TRANSFER_DAYS` (30): days escaping divisions take to reach the host.
    gie_escape_transfer_days: u32 = 30;
    /// `GIE_EXILE_AIR_RECRUITMENT_LEGITIMACY` (50): legitimacy an exile needs to fly from its
    /// host's air bases.
    gie_air_recruitment_legitimacy: f32 = 50.0;
    gie_exile_air_start_experience: u8 = 3;
    gie_exile_troops_deploy_training_max_level: u8 = 2;
    /// `GIE_EXILE_ARMY_LEADER_LEGITIMACY_LEVELS` (30, 60, 90): each level reached grants one exiled
    /// army leader of `GIE_EXILE_ARMY_LEADER_START_LEVEL` (1). At most 8 levels are kept.
    gie_army_leader_levels: Vec<f32> = vec![30.0, 60.0, 90.0];
    gie_army_leader_start_level: u8 = 1;
    /// Military attachés: `NDiplomacy.BASE_SEND_ATTACHE_COST` (100 political power) and
    /// `BASE_SEND_ATTACHE_CP_COST` (50 command power); `NCountry.ATTACHE_XP_SHARE` (0.15 of the
    /// host's army experience); `NAI.DIPLOMACY_ACCEPT_ATTACHE_BASE` (50) and the
    /// `_OPINION_PENALTY` (-100) below `_OPINION_TRASHHOLD` (20).
    attache_pp_cost: f32 = 100.0;
    attache_cp_cost: f32 = 50.0;
    attache_xp_share: f32 = 0.15;
    /// NProject (special projects): reward weights, supply and resource speed floors, scientist
    /// experience and levels, capture rules and breakthrough gains. See docs/scripting.md.
    sp_empty_reward_weight: f32 = 1.0;
    sp_reward_weight: f32 = 1.0;
    sp_min_supply_factor: f32 = 0.2;
    sp_supply_for_full_speed: f32 = 3.0;
    sp_min_resource_factor: f32 = 0.2;
    sp_completion_xp: f32 = 192.0;
    sp_injured_factor: f32 = 0.0;
    sp_recruit_trait_chance: f32 = 0.35;
    sp_basic_research_xp: f32 = 0.28;
    sp_recruit_cost: Vec<f32> = vec![25.0, 50.0, 75.0, 100.0];
    sp_level_thresholds: Vec<f32> = vec![100.0, 100.0, 300.0, 700.0, 1500.0];
    sp_level_speed: Vec<f32> = vec![-1.0, -0.05, 0.05, 0.1, 0.15, 0.25];
    sp_capture_loss: f32 = 0.2;
    sp_capture_gain: f32 = 0.2;
    sp_capture_breakthrough: f32 = 0.1;
    sp_capture_diminishing: f32 = 0.6;
    sp_basic_research_tech_bonus: f32 = 0.02;
    sp_basic_research_diminishing: f32 = 0.5;
    sp_supportive_limit: u32 = 3;
    sp_supportive_fraction: f32 = 0.25;
    sp_supportive_progress: f32 = 0.1;
    sp_supportive_sharing: f32 = 0.05;
    /// Daily breakthrough progress in hundredths of a percent.
    sp_breakthrough_tech_gain: f32 = 12.0;
    sp_breakthrough_skill_gain: f32 = 5.0;
    sp_breakthrough_reactor_gain: f32 = 1.0;
    nuclear_production_scale: [f64; 2] = [2555.0; 2];
    nuke_delay_hours: u32 = 2;
    nuclear_damage_range: [[f64; 2]; 2] = [[0.1, 0.9], [0.6, 0.9]];
    nuclear_war_support: [[f64; 2]; 2] = [[0.2, 3.0]; 2];
    raid_target_cooldown_days: u32 = 365;
    raid_unit_speed_multiplier: f32 = 0.1;
    raid_naval_commando_distance: f32 = 1500.0;
    raid_risk_success: [f32; 3] = [0.0, 0.1, 0.25];
    raid_risk_disaster: [f32; 3] = [0.0, 0.1, 0.25];
    raid_report_lifetime: u32 = 30;
    /// NDiplomacy: daily autonomy score from attachés between subject and master.
    attache_to_subject: f32 = -0.05;
    attache_to_overlord: f32 = 0.05;
    attache_accept_base: f32 = 50.0;
    attache_accept_opinion_threshold: f32 = 20.0;
    attache_accept_opinion_penalty: f32 = -100.0;
    /// `NIndustrialOrganisation`: funds a size-up needs (`FUNDS_FOR_SIZE_UP` 700, plus
    /// `_LEVEL_FACTOR` 100 × size ^ `_LEVEL_POW` 1.8), trait points per size-up
    /// (`UNLOCKED_TRAITS_PER_SIZE_UP` 1), funds per IC produced (`FUNDS_FROM_MANUFACTURER_PER_IC_PER_DAY`
    /// 0.1) and their daily cap (`MAX_FUNDS_FROM_MANUFACTURER_PER_DAY` 100, 0 for none).
    mio_funds_for_size_up: f32 = 700.0;
    mio_size_up_level_factor: f32 = 100.0;
    mio_size_up_level_pow: f32 = 1.8;
    mio_traits_per_size_up: u16 = 1;
    mio_funds_per_ic: f32 = 0.1;
    mio_max_funds_per_day: f32 = 100.0;
    mio_design_team_research_bonus: f32 = 0.05;
    mio_design_team_pp_per_day: f32 = 0.1;
    mio_manufacturer_pp_per_day: f32 = 0.0;
    mio_funds_per_research_cost: f32 = 500.0;
    mio_design_team_change_xp_cost: f32 = 0.0;
    mio_variant_funds: f32 = 0.0;
    /// `NResistance.RESISTANCE_TARGET_MODIFIER_OCCUPIED_IS_EXILE_MIN/MAX` (2..20 points, by
    /// legitimacy) and `COMPLIANCE_DECAY_PER_EXILE_LEGITIMACY` (-0.015 points a day at 100).
    resistance_target_exile_min: f32 = 2.0;
    resistance_target_exile_max: f32 = 20.0;
    compliance_decay_exile_legitimacy: f32 = -0.015;
    paradrop_min_planes: u32 = 50;
    /// Engine heuristic, not a game define: an AI division attacks a bordering enemy province only if the
    /// defence strength in its own province, reduced by the target's fort penalty, is at least this many
    /// thousandths of the target's (0 = always attack). See docs/ai.md#ai-attack-assessment.
    ai_attack_min_ratio: i32 = 300;
    /// Engine heuristic, off by default: the AI also builds land forts on threatened borders and
    /// infrastructure under its industry (`sim/ai_build.rs`). Measured benefit: none yet, see docs/ai.md#ai-inventory.
    ai_build_defences: bool = false;
    paradrop_air_superiority_ratio: f32 = 0.7;
    paradrop_plane_weight: f32 = 45.0;
    /// `NMilitary.PARACHUTE_COMPLETE_ORG`, `PARACHUTE_ORG_REGAIN_PENALTY_DURATION` (hours) and
    /// `_MULT`, `PARADROP_PENALTY` and `PARADROP_HOURS`: a dropped division's organisation,
    /// its regain penalty, and its combat penalty window.
    parachute_complete_org: f32 = 0.4;
    parachute_regain_hours: u32 = 120;
    parachute_regain_mult: f32 = -0.8;
    paradrop_penalty: f32 = -0.3;
    paradrop_hours: u32 = 48;
    supply_threshold_for_army_attrition: f32 = 0.35;
    supply_org_max_cap: f32 = 0.35;
    out_of_supply_morale: f32 = -0.2;
    supply_grace: u16 = 72;
    /// NMilitary: planning bonus gain and decay per day, and its ceiling.
    planning_gain: f32 = 0.02;
    planning_decay: f32 = 0.01;
    player_order_planning_decay: f32 = 0.03;
    planning_max: f32 = 0.3;
    // ── Combat ──────────────────────────────────────────────────────────────
    /// NMilitary enemy air superiority and the explicit divisional-AA curve.
    air_superiority_impact: f32 = -0.35;
    air_superiority_defense: f32 = 0.75;
    air_superiority_defense_steepness: f32 = 625.0;
    air_superiority_speed_impact: f32 = -0.3;
    /// % attack penalty per land fort level (0-based integer pct, e.g. 15 = −15%)
    land_fort_attack_penalty: i32 = 15;
    /// `LAND_COMBAT_FORT_DAMAGE_CHANCE`: percent per attacked hour (docs/land.md#fort-damage).
    land_combat_fort_damage_chance: f32 = 5.0;
    land_fort_max_penalty: i32 = 85;
    coastal_fort_attack_penalty: i32 = 15;
    coastal_fort_max_penalty: i32 = 85;
    cas_fort_mitigation: i32 = 8;
    cas_fort_max_mitigation: i32 = 50;
    org_regain_supplied: i32 = 25;
    org_regain_unsupplied: i32 = 5;
    advance_org_cost: i32 = 25;
    equipment_upgrade_chunk: u32 = 10;
    advance_min_org: i32 = 500;
    /// Attack factor during Mud (percentage, e.g. 80 → × 80/100)
    mud_attack_factor: i32 = 80;
    /// Engine rule (docs/land.md#river-crossing): `NMilitary.RIVER_*` palette
    /// ranges and the small/large river attack and speed penalties.
    river_small_start: u8 = 0;
    river_small_stop: u8 = 6;
    river_large_stop: u8 = 11;
    river_attack: [f32; 2] = [-0.3, -0.6];
    river_speed: [f32; 2] = [-0.25, -0.5];
    deep_snow_cas_factor: i32 = 60;
    deep_snow_org_regen_factor: i32 = 60;
    desert_org_regen_factor: i32 = 80;
    /// Attrition strength loss per march step in deep snow
    march_attrition_deep_snow: i32 = 4;
    march_attrition_mud: i32 = 3;
    march_attrition_monsoon: i32 = 2;
    // ── Land battles (NMilitary; see docs/land.md#land-combat) ─────────────────────
    /// Chance (0..100) that an attack the target absorbs misses (BASE_CHANCE_TO_AVOID_HIT).
    avoid_hit_chance: f32 = 90.0;
    /// Chance (0..100) that an attack beyond the target's defence misses (CHANCE_TO_AVOID_HIT_AT_NO_DEF).
    avoid_hit_chance_no_def: f32 = 60.0;
    /// Damage dice sizes: strength and organisation, and replacement dice when
    /// the attacker's armour outclasses the target's piercing.
    str_dice: f32 = 2.0;
    org_dice: f32 = 4.0;
    str_armor_dice: f32 = 2.0;
    org_armor_dice: f32 = 6.0;
    /// Damage per point rolled (LAND_COMBAT_STR/ORG_DAMAGE_MODIFIER).
    str_damage_modifier: f32 = 0.060;
    org_damage_modifier: f32 = 0.053;
    /// Legacy damage factors, used only when both native piercing arrays are absent.
    str_armor_deflection: f32 = 0.5;
    org_armor_deflection: f32 = 0.5;
    land_piercing: Option<LandPiercingRules> = None;
    /// Attack penalty per unit of frontage over the width, and its cap (both positive fractions).
    over_width_penalty: f32 = 1.0;
    over_width_penalty_max: f32 = 0.33;
    /// Engine rule (docs/land.md#land-fire-allocation), no native define: an
    /// attacker's score for a target it cannot pierce, the extra preference for
    /// a fully disorganised target, and the most of its attack one target takes.
    land_target_armor_penalty: f32 = 0.5;
    land_target_low_org_bonus: f32 = 0.5;
    land_target_focus_cap: f32 = 0.6;
    /// Divisions per side before stacking penalties, the extra allowed per
    /// additional attack direction, and the penalty per division beyond.
    stacking_start: u32 = 5;
    stacking_extra: u32 = 3;
    stacking_penalty: f32 = 0.02;
    // ── Fuel ────────────────────────────────────────────────────────────────
    fuel_armor_war: i32 = 100;
    fuel_armor_peace: i32 = 30;
    fuel_motorized_war: i32 = 50;
    fuel_motorized_peace: i32 = 15;
    fuel_deep_snow_factor: i32 = 130;
    fuel_desert_factor: i32 = 120;
    // ── Command power ────────────────────────────────────────────────────────
    /// `NCountry.BASE_COMMAND_POWER_GAIN` (0.4) a day, `BASE_MAX_COMMAND_POWER` (80) and
    /// `STARTING_COMMAND_POWER` (0), all stored ×100 like other pp values.
    command_power_daily: i32 = 40;
    command_power_cap: i32 = 80_00;
    command_power_start: i32 = 0;
    // ── Production ───────────────────────────────────────────────────────────
    equipment_per_factory_day: i64 = 60;
    /// Daily efficiency ramp (+N per day in 0-1000 scale, 10 = +1%)
    factory_efficiency_ramp: u16 = 10;
    /// Non-core-state efficiency cap (0-1000, 250 = 25%)
    non_core_efficiency_cap: u16 = 250;
    /// Efficiency reset when a factory is captured (0-1000, 100 = 10%)
    captured_factory_reset: u16 = 100;
    // ── Diplomacy / politics ─────────────────────────────────────────────────
    /// PP×100 cost to issue a tactical directive
    directive_cost_pp: i32 = 25_00;
    /// PP×100 cost to upgrade conscription law
    conscription_upgrade_cost_pp: i32 = 150_00;
    /// PP×100 cost per day while justifying war goal
    wargoal_daily_pp_cost: i32 = 20;
    /// World tension change per state conquered (×1000, 100 = 0.1)
    tension_per_state: i32 = 100;
    /// World tension daily decay (×1000, 5 = 0.005)
    tension_decay_daily: i32 = 5;
    truce_period_days: i32 = 180;
    /// NDiplomacy TRUCE_BREAK_COST_PP: political power to join a war against a truce partner,
    /// scaled by the truce's remaining share (docs/country.md#truce-nap-clocks).
    truce_break_cost_pp: f32 = 200.0;
    /// NDiplomacy JOINING_NAP_WAR_PENALTY: relative war support lost for joining a war on an
    /// unbreakable non-aggression partner.
    joining_nap_war_penalty: f32 = 0.2;
    /// Surrender level as a percentage of starting war strength (×1000)
    surrender_level: i32 = 1000;
    /// NMilitary: division designer base XP costs. The current editor uses
    /// aggregate battalion counts, so a new type stands for a new column.
    /// Module designer fallback operation costs, in hundredths of army XP.
    module_add_xp: i32 = 500;
    module_replace_xp: i32 = 600;
    module_convert_xp: i32 = 300;
    module_remove_xp: i32 = 100;
    division_group_cost_xp: i32 = 20;
    division_change_cost_xp: i32 = 5;
    division_support_cost_xp: i32 = 10;
    /// NMilitary: country army XP earned per manpower-equivalent combat loss.
    /// NMilitary national naval and air experience caps, in hundredths.
    branch_experience_caps: [i32; 2] = [50_000; 2];
    field_experience_scale: f32 = 0.0008;
    /// NMilitary: country army XP cap from combat in one day.
    field_experience_max_per_day: f32 = 1.2;
    /// NMilitary: country army XP cap from exercising field divisions.
    training_max_daily_country_exp: f32 = 0.08;
    /// NMilitary: minimum division strength required to exercise.
    training_min_strength: f32 = 0.1;
    /// NMilitary: organisation ceiling for divisions while exercising.
    training_org: f32 = 0.2;
    /// NMilitary: share of exercise XP an armoured or motorised division
    /// still earns while its country has no fuel (vanilla 0).
    out_of_fuel_training_xp_mult: f32 = 0.0;
    /// NMilitary: division limits for corps commanders and field marshals.
    /// Zero means unlimited; negative values block the corresponding command.
    corps_commander_divisions_cap: i32 = 24;
    field_marshal_divisions_cap: i32 = 24;
    /// NMilitary: number of armies a field marshal can lead in an army group.
    field_marshal_armies_cap: i32 = 5;
    /// NMilitary: share of a field marshal's regular skill bonus its armies receive.
    field_marshal_army_bonus_ratio: f32 = 0.5;
    // ── Occupation / resistance ────────────────────────────────────────────
    initial_state_resistance: f32 = 1.0;
    initial_state_compliance: f32 = 0.0;
    /// Occupation engine rules (docs/country.md#occupation-engine-rules), NResistance values:
    /// COMPLIANCE_FACTOR_ON_STATE_CONTROLLER_CHANGE, COMPLIANCE_DECAY_AT_MAX_COMPLIANCE,
    /// STATE_COMPLIANCE_DECAY_FOR_LOST_STATES, INITIAL_HISTORY_COMPLIANCE (percent) and
    /// NO_COMPLIANCE_GAIN_ENABLE_LIMIT.
    compliance_factor_on_controller_change: f32 = -0.5;
    compliance_decay_at_max: f32 = -0.083;
    compliance_decay_lost_states: f32 = 0.05;
    initial_history_compliance: f32 = 70.0;
    no_compliance_gain_enable_limit: f32 = 0.5;
    resistance_target_to_reenable: f32 = 10.0;
    /// Base compliance growth in percentage points per day (NResistance).
    compliance_growth_base: f32 = 0.075;
    compliance_growth_min: f32 = -100.0;
    compliance_growth_max: f32 = 100.0;
    /// Percentage growth modifiers for peace and an occupier's claim.
    compliance_growth_at_peace: f32 = 10.0;
    compliance_growth_has_claim: f32 = 5.0;
    resistance_target_base: f32 = 35.0;
    /// `(state VP threshold, resistance target percentage-point modifier)`.
    resistance_target_vp_thresholds: Vec<(f32, f32)> = vec![(0.0, 0.0), (5.0, 5.0), (20.0, 10.0), (50.0, 20.0)];
    resistance_target_has_claim: f32 = -5.0;
    resistance_target_per_stability_loss: f32 = 0.2;
    /// Native Lua numeric callback output: percentage-point values × 100000.
    resistance_target_per_compliance_raw: i64 = -50_000;
    resistance_target_min_non_compliance_raw: i64 = 1_000_000;
    resistance_target_at_peace: f32 = -10.0;
    resistance_target_capitulated: f32 = 10.0;
    resistance_target_pop_low: f32 = -20.0;
    resistance_target_pop_very_low: f32 = -50.0;
    resistance_pop_low_cutoff: i64 = 10_000;
    resistance_pop_very_low_cutoff: i64 = 1_000;
    resistance_growth_base: f32 = 0.2;
    resistance_growth_min: f32 = 0.01;
    resistance_growth_max: f32 = 100.0;
    resistance_decay_base: f32 = 0.1;
    resistance_decay_min: f32 = 0.01;
    resistance_decay_max: f32 = 100.0;
    resistance_decay_has_claim: f32 = 25.0;
    /// `(resistance percentage threshold, decay percentage modifier)`.
    resistance_decay_modifier_factors: Vec<(f32, f32)> = vec![(10.0, -50.0), (20.0, -25.0)];
    /// Share of the resistance difference that spreads to a weaker adjacent state.
    resistance_ratio_diff_to_spread: f32 = 0.5;
    /// NResistance: chance per day of an activity at full resistance, and the
    /// least chance a garrison lets one through.
    resistance_activity_chance_at_max: f32 = 0.312;
    /// NNavy: map pixels per kilometre of range (also used for aircraft).
    naval_range_to_ingame_distance: f32 = 0.12;
    /// NNavy 1.19: hourly reveal chance = average detection × multiplier / (base − visibility).
    submarine_base_stealth: f32 = 100.0;
    submarine_reveal_detection_mult: f32 = 0.065;
    /// NNavy submarine visibility clocks and torpedo-firing detection multiplier.
    submarine_hide_timeout: u32 = 8;
    submarine_revealed_timeout: u32 = 12;
    submarine_torpedo_reveal_mult: f32 = 1.1;
    /// NNavy activation hours measured from the start of the persistent battle.
    naval_carrier_activate_hours: u32 = 0;
    naval_capital_activate_hours: u32 = 6;
    naval_all_activate_hours: u32 = 8;
    /// NNavy BASE_GUN_COOLDOWNS: big guns, torpedoes, small guns, in hours.
    naval_gun_cooldowns: [f32; 3] = [1.0, 4.0, 1.0];
    /// Engagement inputs for the engine rule in docs/navy.md#naval-engagement.
    naval_aggression: NavalAggression = NavalAggression::default();
    /// NNavy hit, damage and critical rules: `COMBAT_BASE_HIT_CHANCE`, `COMBAT_MIN_HIT_CHANCE`,
    /// `COMBAT_DAMAGE_RANDOMNESS`, `COMBAT_DAMAGE_TO_STR_FACTOR`, `COMBAT_BASE_CRITICAL_CHANCE`,
    /// `COMBAT_CRITICAL_DAMAGE_MULT`, `COMBAT_TORPEDO_CRITICAL_CHANCE`, `_DAMAGE_MULT`, and the
    /// `NAVY_PIERCING_THRESHOLDS` with their damage and critical values.
    naval_base_hit: f32 = 0.1;
    naval_min_hit: f32 = 0.005;
    naval_damage_randomness: f32 = 0.5;
    naval_damage_to_str: f32 = 0.6;
    naval_crit_chance: f32 = 0.05;
    naval_crit_mult: f32 = 5.0;
    naval_torpedo_crit_chance: f32 = 0.1;
    naval_torpedo_crit_mult: f32 = 2.0;
    naval_piercing_thresholds: [f32; 6] = [2.0, 1.0, 0.75, 0.5, 0.1, 0.0];
    naval_piercing_damage: [f32; 6] = [1.0, 1.0, 0.7, 0.4, 0.3, 0.1];
    naval_piercing_critical: [f32; 6] = [2.0, 1.0, 0.75, 0.5, 0.1, 0.0];
    /// NMilitary: army leader experience per unit in combat and hour, its
    /// scale, and the stat points a level up gives.
    leader_xp_per_unit_in_combat: f32 = 0.1;
    /// NMilitary: division experience per exercise day and combat hour, the
    /// level exercise stops at, and what a division starts with after its
    /// deployment training.
    unit_experience_per_training_day: f32 = 0.0015;
    /// `NMilitary.TRAINING_EXPERIENCE_SCALE` (62) and `NCountry.ARMY_COUNT_DAILY_LERP_FOR_TRAINING_XP`
    /// (0.002) / `ARMY_COUNT_DAILY_DECREASE_FOR_TRAINING_XP` (0.1): exercise experience.
    training_experience_scale: f32 = 62.0;
    army_training_count_lerp: f32 = 0.002;
    army_training_count_decrease: f32 = 0.1;
    unit_experience_per_combat_hour: f32 = 0.0001;
    training_max_level: u8 = 2;
    min_division_deployment_training: f32 = 0.2;
    leader_experience_scale: f32 = 1.0;
    commander_level_up_stat_count: u8 = 3;
    resistance_activity_min_garrison_penetrate: f32 = 0.02;
    /// Garrison casualty rates per resistance attack pressure (NResistance).
    garrison_manpower_lost_by_attack: f32 = 0.016;
    garrison_equipment_lost_by_attack: f32 = 0.02;
    /// Hardness cap applied when reducing garrison attack losses.
    maximum_garrison_hardness_when_attacked: f32 = 0.90;
    // ── Naval ─────────────────────────────────────────────────────────────────
    /// Divisor for converting fire power into hits
    naval_hit_divisor: i32 = 25;
    // ── Air ───────────────────────────────────────────────────────────────────
    wing_size: i32 = 100;
    /// NAir's absolute maximum; distinct from a unit's platform size.
    air_wing_max_size: u32 = 1000;
    air_zone_px: f32 = 500.0;
    /// Factor on mission efficiency for wings flying without enough fuel (`NAir`).
    mission_efficiency_at_lack_of_fuel: f32 = 0.25;
    /// Air-only static modifiers; loaded from common/modifiers, not save state.
    air_rain_efficiency: f32 = 0.7;
    air_blizzard_efficiency: f32 = 0.7;
    air_attack_night_factor: f32 = 0.5;
    air_bombing_night_factor: f32 = 0.5;
    /// NAir.CAS_NIGHT_ATTACK_FACTOR, applied to hourly ground support.
    air_cas_night_factor: f32 = 0.1;
    /// `NAir.EFFICIENCY_REGION_CHANGE_PENALTY_FACTOR`: fraction of mission
    /// efficiency lost when a wing changes region (0.9: it restarts at 10%).
    efficiency_region_change_penalty: f32 = 0.9;
    /// `NAir.EFFICIENCY_REGION_CHANGE_DAILY_GAIN_*`: efficiency (a 0..1
    /// fraction of full) regained per day after a region change, applied
    /// hourly in the game: default, fighter, CAS, strategic bomber.
    efficiency_gain_default: f32 = 1.0;
    efficiency_gain_fighter: f32 = 0.888;
    efficiency_gain_cas: f32 = 0.888;
    efficiency_gain_naval_bomber: f32 = 0.192;
    efficiency_gain_tactical_bomber: f32 = 0.192;
    efficiency_gain_strategic_bomber: f32 = 0.072;
    /// `NAir.COMBAT_DAMAGE_STATS_MULTILPIER` (the key is misspelt in the game):
    /// damage points per point of `air_attack` and plane, per combat.
    air_damage_stats_mult: f32 = 0.2;
    /// `NAir.COMBAT_BETTER_AGILITY_DAMAGE_REDUCTION` and `BIGGEST_AGILITY_FACTOR_DIFF`.
    air_better_agility_damage_reduction: f32 = 0.45;
    air_biggest_agility_diff: f32 = 4.0;
    /// `NAir.COMBAT_BETTER_SPEED_DAMAGE_INCREASE` and `BIGGEST_SPEED_FACTOR_DIFF`.
    air_better_speed_damage_increase: f32 = 0.65;
    air_biggest_speed_diff: f32 = 3.5;
    /// `NAir.COMBAT_MULTIPLANE_CAP`: cap on attackers per detected enemy plane, as a ratio.
    air_multiplane_cap: f32 = 3.0;
    /// `NAir.COMBAT_DAMAGE_SCALE`: overall multiplier on air-combat plane losses.
    air_damage_scale: f32 = 1.0;
    air_combat_final_damage_scale: f32 = 0.015;
    air_combat_final_damage_planes: f32 = 50.0;
    air_combat_final_damage_planes_factor: f32 = 0.1;
    /// `NAir.HOURS_DELAY_AFTER_EACH_COMBAT`: a wing is ready again after twice
    /// this (round trip), which sets the combats a day.
    air_hours_delay_after_combat: f32 = 4.0;
    air_port_strikes_delay_multiplier: f32 = 2.0;
    /// `NAir.ESCORT_FACTOR`: how many strike planes one escort plane covers
    /// (the engine's reading of the key).
    air_escort_factor: f32 = 2.0;
    air_escort_speed_factor: f32 = 1.0;
    air_escort_agility_factor: f32 = 1.0;
    air_escort_attack_factor: f32 = 1.0;
    /// Damage points that destroy a plane per point of `air_defence`: 100, the wiki's "planes
    /// destroyed = damage · 0.01 / air defense" (not a define in the game files).
    air_plane_hp_per_defence: f32 = 100.0;
    /// `NAir.TOP_SPEED_DAMAGE_BONUS_FACTOR`: the absolute speed bonus of a faster attacker.
    air_top_speed_damage_bonus: f32 = 0.025;
    /// `NAir.AIR_WING_MAX_STATS_SPEED`: speed cap for the absolute damage bonus (km/h).
    air_wing_max_stats_speed: f32 = 800.0;
    /// `NAir.AIR_WING_MAX_STATS_BOMBING`: maximum bombing stat of an aircraft batch.
    air_wing_max_stats_bombing: f32 = 100.0;
    /// NBuildings radar circles in map pixels, interpolated over levels 1..15.
    radar_range_base: f32 = 20.0;
    radar_range_min: f32 = 20.0;
    radar_range_max: f32 = 200.0;
    air_aa_superiority_mult: f32 = 5.0;
    /// NAir air detection chance and detected share of a formation.
    air_detect_occupation: f32 = 0.1;
    air_detect_radar: f32 = 0.5;
    air_detect_aircrafts: f32 = 0.8;
    air_detect_effective_count: u32 = 3000;
    air_detect_night: f32 = -0.2;
    air_detect_no_search: f32 = -0.5;
    air_detect_efficiency_base: f32 = 0.1;
    air_detect_efficiency_radar: f32 = 0.7;
    air_detect_efficiency_random: f32 = 0.1;
    /// Static weather modifiers, mapped to the existing coarse conditions.
    air_rain_detection: f32 = -0.2;
    air_blizzard_detection: f32 = -0.3;
    /// `air_accidents` of the heavy-rain and blizzard static modifiers.
    air_rain_accidents: f32 = 0.3;
    air_blizzard_accidents: f32 = 0.3;
    /// Light rain (mud) and sandstorm (desert heat), engine rule
    /// docs/air.md#air-weather.
    air_light_rain: AirWeatherEffect = AirWeatherEffect { efficiency: 0.9, detection: -0.1, accidents: 0.1, targetting: 1.0 };
    air_sandstorm: AirWeatherEffect = AirWeatherEffect { efficiency: 0.5, detection: -0.9, accidents: 0.6, targetting: 0.0 };
    naval_rain_weather: NavalWeatherModifiers = NavalWeatherModifiers { hit_chance: -0.2, speed: -0.1, detection: -0.2 };
    naval_blizzard_weather: NavalWeatherModifiers = NavalWeatherModifiers { hit_chance: -0.1, speed: -0.1, detection: -0.3 };
    air_aa_bombing_damage_factor: f32 = -0.12;
    air_aa_plane_damage_factor: f32 = 0.8;
    air_aa_plane_damage_chance: f32 = 0.1;
    /// NAir train damage per logistics-strike attack point. Physical mission
    /// payload supplies this value; data-less fixtures retain a plane proxy.
    air_logistics_train_damage_factor: f32 = 0.040;
    /// NAir: train damage falls as local supply-node disruption rises.
    air_logistics_train_damage_disruption_mitigation: f32 = 6.0;
    air_logistics_train_damage_disruption_smoothing: f32 = 5.0;
    /// NAir: additional linear reduction to train damage at high disruption.
    air_logistics_disruption_min_damage_factor: f32 = 0.1;
    air_logistics_max_disruption_damage_to_consider: f32 = 15.0;
    /// NAir disruption inflicted independently of train losses.
    air_logistics_direct_disruption_damage_factor: f32 = 0.01;
    /// NAir fraction of logistics-strike train damage that spills into railways.
    air_logistics_railway_damage_spill_factor: f32 = 0.006;
    sea_zone_px: f32 = 700.0;
    /// Daily recovery applied to accumulated supply-node disruption (NSupply).
    supply_disruption_daily_recovery: f32 = 1.5;    }
    initialization_order {
        local_manpower_accessible_non_core_factor, max_non_core_manpower_factor,
        event_process_offset, autonomy_level_change_sanctuary, autonomy_level_change_pp_cost_base, autonomy_level_change_pp_annex, autonomy_level_change_pp_free, max_score_diff_to_change_autonomy, resource_sent_autonomy_daily_base, resource_sent_autonomy_daily_factor,
        master_build_autonomy_factor, autonomous_total_score, agency_creation_days, agency_upgrade_days, agency_creation_factories, nap_expiry_months, nap_unbreakable_months, nap_force_balance_rule_months,
        nap_break_force_balance, operative_recruitment_days, crypto_base_strength, crypto_strength_per_level, crypto_active_days, operative_capture_days, collab_surrender_reduction, collab_compliance,
        armor_vs_average, pen_vs_average, supply_capital, supply_hub, supply_rail, railway_base_flow, railway_flow_per_level, railway_flow_penalty_per_damaged,
        max_railway_level, railway_min_flow, railway_conversion_cooldown, railway_conversion_cooldown_core, railway_conversion_cooldown_civilwar, default_starting_train_ratio, supply_points_per_train, num_railways_train_factor,
        min_train_supply_factor, min_train_requirement, capital_supply_base, capital_supply_civilian_factories, capital_supply_military_factories, capital_supply_dockyards, capital_initial_supply_flow, capital_starting_penalty_per_province,
        capital_added_penalty_per_province, node_initial_supply_flow, node_starting_penalty_per_province, node_added_penalty_per_province, node_flow_bonus_per_rail_level, supply_hub_full_motorization_bonus, supply_hub_full_motorization_truck_cost, supply_hub_motorization_marginal_effect_decay,
        reinforce_rail_days, reinforce_truck_days, reinforce_naval_days, reinforce_max_days, reinforce_delivery_min, naval_base_initial_supply_flow, naval_base_starting_penalty_per_province, naval_base_added_penalty_per_province,
        naval_base_flow, naval_flow_per_level, supply_flow_drop_reduction_at_max_infra, supply_flow_penalty_crossing_rivers, infra_to_supply, vp_to_supply_base, vp_to_supply_bonus_conversion, supply_base_mult,
        army_supply_ratio_speed_gain_per_hour, army_max_supply_ratio_gain_per_hour, combat_supply_lack_attacker_attack, combat_supply_lack_attacker_defend, combat_supply_lack_defender_attack, combat_supply_lack_defender_defend, out_of_supply_attrition, attrition_equipment_loss_chance,
        reliability_org_regain, reliability_org_moving, reliability_weather, base_mobilization_speed, truck_natural_attrition, truck_natural_attrition_factor, acclimatization_speed_gain, acclimatization_in_combat_speed_factor, acclimatization_loss_speed_factor, hourly_org_movement_impact, experience_loss_factor, experience_combat_factor, unit_exp_levels, base_capture_equipment_ratio,
        reinforce_chance, speed_reinforcement_bonus, army_initiative_reinforce_factor, dig_in_factor, training_attrition, winter_attrition_level, air_supply_scale, air_invasion_prepare_days, air_invasion_plan_cap,
        air_invasion_division_cap, amphibious_landing_penalty, amphibious_invade_speed, amphibious_invade_cost, amphibious_invade_attack_low, amphibious_invade_attack_high, amphibious_invade_defend_low, amphibious_invade_defend_high,
        naval_invasion_prepare_days, naval_invasion_plan_cap, naval_invasion_division_cap, convoys_per_lend_lease_point, lend_lease_delivery_days, lend_lease_stockpile_fraction, license_base_cost, border_war_victory,
        market_delivery_days, market_ic_to_cic, market_max_factories, market_low_price, market_high_price, market_subsidy_speed, base_civ_factory_speed, market_accept_same_ideology,
        market_accept_nap, market_accept_competing_factions, market_accept_embargo, embargo_cost, port_strike_targetting, port_strike_damage_to_str, port_strike_planes_ratio, ship_to_fleet_anti_air,
        ship_anti_air_pow, ship_anti_air_mult, ship_anti_air_max_reduction, ship_anti_air_to_amount, ship_anti_air_chance, ship_anti_air_targeting, naval_air_target_sub, naval_air_target_screen,
        naval_air_target_capital, naval_air_target_carrier, naval_air_target_strength, naval_air_target_low_aa, air_training_country_xp, air_training_wing_xp, air_training_accidents, air_wing_xp_max,
        air_wing_xp_killed, air_wing_xp_friendly_reduction, air_wing_xp_combat, air_wing_xp_ground, air_wing_xp_recon, air_recon, air_wing_experience_min, air_wing_experience_max,
        air_wing_training_max, air_wing_xp_levels, navy_training_country_xp, navy_training_manpower_xp, navy_training_manpower_ratio_xp, navy_training_ship_ratio_xp, navy_training_max_daily, navy_ship_experience,
        carrier_battle, supply_routing, prison_preferred_vp, missile_launcher_capacity, missile_launcher_slots, division_same_battalion_xp_drop, division_changed_battalion_xp_drop, improve_relation_cost,
        improve_relation_same_cost, improve_relation_diff_cost, leased_ic_max, leased_ic_opinion, leased_ic_decay, opinion_demo_wt, market_accept_opinion, license_accept_opinion,
        license_accept_puppet, license_accept_tech_year, license_accept_tech_base, license_accept_same_faction, diplomatic_good_bad_threshold, hub_truck_capture_share, ai_market_every, ai_market_civ_ratio,
        ai_market_sale_ratio, ai_market_chunk_cic, ai_market_deliveries, border_war_attrition, border_war_empty_days, border_war_rejoin_hours, ace_earn_chance_base, ace_earn_chance_planes,
        ace_death_chance_base, ace_death_chance_planes, ace_death_by_other_ace, ace_wing_size, ace_wing_size_max_bonus, air_accident_chance_base, air_accident_balance, air_accident_reliability,
        air_accident_effect, carrier_accident_mult, carrier_size_increment, submarine_carrier_size_increment, carrier_sortie_efficiency, carrier_transfer_reinforce_hours, ll_to_overlord_autonomy_base, ll_to_overlord_autonomy_factor,
        ll_to_puppet_autonomy_base, ll_to_puppet_autonomy_factor, ai_lend_lease_production_fraction, ai_lend_lease_min_monthly, ai_lend_lease_min_to_ask, ai_lend_lease_months_to_cancel, ai_lend_lease_same_ideology, ai_lend_lease_same_ideology_civil_war, ai_production_surplus_factor, ai_wanted_planes_per_division, ai_research_ahead_factor, ai_research_max_ahead, ai_research_years_behind_factor, ai_research_length_factor, ai_research_base_days, ai_research_bonus_factor, ai_research_truncation,
        license_cost_per_year, license_base_speed, license_speed_per_year, license_speed_max_years, license_speed_not_faction, license_upgrade_xp_factor, license_speed_no_license, license_research_bonus,
        license_min_active_days, mio_enable_task_capacity, opinion_min, opinion_max, trust_min, trust_max, conversion_speed_bonus, land_conversion_ic_factor,
        land_conversion_resource_min, mio_initial_task_capacity, mio_policy_attach_cost, mio_policy_cooldown, amphibious_landing_penalty_decrease, naval_invasion_planning_gain, naval_invasion_planning_malus, air_supply_expiration_hours,
        air_supply_priority_factor, air_mission_command_power_costs, air_mission_fuel_costs, air_fuel_cost_mult, air_paradrop_experience_scale, transport_plane_fuel, attache_mastery_transfer, mastery_target_manpower,
        mastery_training_factor, mastery_max_monthly, mastery_min_daily, mastery_bank_rate, mastery_bank_max, mastery_hq_per_skill, naval_mission_mastery_factors, aircraft_thrust_weight_agility_factor,
        aircraft_single_naval_armament_category, lend_lease_field_experience_scale, lend_lease_air_experience_scale, air_field_experience_scale, air_field_experience_factor, air_field_experience_max_per_day, air_interception_distance_scale, air_interception_damage_scale,
        air_disruption_factor, air_disruption_factor_carrier, air_disruption_speed_factor, air_disruption_agility_factor, air_disruption_attack_factor, air_disruption_detection_factor, air_disruption_defence_defence_factor, air_disruption_defence_speed_factor,
        air_disruption_defence_attack_factor, parachute_failed_equipment_div, parachute_failed_manpower_div, parachute_failed_strength_div, parachute_disrupted_equipment_div, parachute_disrupted_manpower_div, parachute_disrupted_strength_div, parachute_penalty_randomness,
        parachute_disrupted_aa_penalty, supply_convoy_factor, energy_per_coal, base_country_energy, base_energy_cost, energy_scaling_cost, energy_trade_export_scale, relation_trade_factor,
        faction_kick_truce_days, faction_kick_min_membership_days, faction_reinvite_days, faction_theaters, spymaster, mastery_sharing_monthly, mastery_sharing_per_commander, consumer_goods_min_factories, consumer_goods_min_fraction,
        bombing, naval_search, army_hq, naval_condition, naval_position, naval_mines, naval_shore, decision_runtime,
        energy_cost_cap, factory_speed, powered_factory_speed, naval_line_max, naval_capital_line_max, naval_refit_base_cost, naval_upgrade_base_xp, naval_upgrade_ramp_xp,
        naval_refit_cancel_max, naval_refit_resource_min, naval_refit_damage_progress, production_resource_lack_penalty, naval_repair_ratio, naval_repair_strength, naval_repair_return_strength, naval_repair_return_fraction,
        naval_repair_dying_strength, naval_repair_split_size, naval_ally_repair_wait_hours, max_tech_sharing_bonus, gie_max_legitimacy, gie_liberated_daily_legitimacy, gie_legitimacy_per_contribution, gie_legitimacy_per_war_week,
        gie_stockpile_transfer_max, gie_stockpile_transfer_min_legitimacy, gie_escaping_divisions_ratio, gie_capitulated_manpower_kept, gie_transfer_manpower_kept, gie_manpower_core_gain, gie_manpower_non_core_gain, gie_manpower_max_factor,
        gie_manpower_penalty_start, gie_manpower_penalty_max, gie_troop_recruitment_legitimacy, gie_host_civ_max, gie_host_mil_max, gie_convoys_on_creation, gie_escaping_xp_boost, gie_escaping_equipment_ratio,
        gie_attack_vs_occupier, gie_defense_vs_occupier, gie_attack_on_core, gie_defense_on_core, gie_warscore_legitimacy, gie_escape_transfer_days, gie_air_recruitment_legitimacy, gie_exile_air_start_experience,
        gie_exile_troops_deploy_training_max_level, gie_army_leader_levels, gie_army_leader_start_level, attache_pp_cost, attache_cp_cost, attache_xp_share, sp_empty_reward_weight, sp_reward_weight,
        sp_min_supply_factor, sp_supply_for_full_speed, sp_min_resource_factor, sp_completion_xp, sp_injured_factor, sp_recruit_trait_chance, sp_basic_research_xp, sp_recruit_cost,
        sp_level_thresholds, sp_level_speed, sp_capture_loss, sp_capture_gain, sp_capture_breakthrough, sp_capture_diminishing, sp_basic_research_tech_bonus, sp_basic_research_diminishing,
        sp_supportive_limit, sp_supportive_fraction, sp_supportive_progress, sp_supportive_sharing, sp_breakthrough_tech_gain, sp_breakthrough_skill_gain, sp_breakthrough_reactor_gain, nuclear_production_scale,
        nuke_delay_hours, nuclear_damage_range, nuclear_war_support, raid_target_cooldown_days, raid_unit_speed_multiplier, raid_naval_commando_distance, raid_risk_success, raid_risk_disaster,
        raid_report_lifetime, attache_to_subject, attache_to_overlord, attache_accept_base, attache_accept_opinion_threshold, attache_accept_opinion_penalty, mio_funds_for_size_up, mio_size_up_level_factor,
        mio_size_up_level_pow, mio_traits_per_size_up, mio_funds_per_ic, mio_max_funds_per_day, mio_design_team_research_bonus, mio_design_team_pp_per_day, mio_manufacturer_pp_per_day, mio_funds_per_research_cost,
        mio_design_team_change_xp_cost, mio_variant_funds, resistance_target_exile_min, resistance_target_exile_max, compliance_decay_exile_legitimacy, paradrop_min_planes, paradrop_air_superiority_ratio, ai_attack_min_ratio,
        ai_build_defences, paradrop_plane_weight, parachute_complete_org, parachute_regain_hours, parachute_regain_mult, paradrop_penalty, paradrop_hours, special_forces_cap_base,
        special_forces_cap_min, supply_threshold_for_army_attrition, supply_org_max_cap, out_of_supply_morale, supply_grace, planning_gain, planning_decay, player_order_planning_decay,
        planning_max, land_fort_attack_penalty, land_combat_fort_damage_chance, air_superiority_impact, air_superiority_defense, air_superiority_defense_steepness, air_superiority_speed_impact, land_fort_max_penalty,
        coastal_fort_attack_penalty, coastal_fort_max_penalty, cas_fort_mitigation, cas_fort_max_mitigation, org_regain_supplied, org_regain_unsupplied, advance_org_cost, equipment_upgrade_chunk,
        advance_min_org, mud_attack_factor, river_small_start, river_small_stop, river_large_stop, river_attack, river_speed, deep_snow_cas_factor,
        deep_snow_org_regen_factor, desert_org_regen_factor, march_attrition_deep_snow, march_attrition_mud, march_attrition_monsoon, avoid_hit_chance, avoid_hit_chance_no_def, str_dice,
        org_dice, str_armor_dice, org_armor_dice, str_damage_modifier, org_damage_modifier, str_armor_deflection, org_armor_deflection, land_piercing,
        over_width_penalty, over_width_penalty_max, land_target_armor_penalty, land_target_low_org_bonus, land_target_focus_cap, stacking_start, stacking_extra, stacking_penalty,
        fuel_armor_war, fuel_armor_peace, fuel_motorized_war, fuel_motorized_peace, fuel_deep_snow_factor, fuel_desert_factor, command_power_daily, command_power_cap,
        command_power_start, equipment_per_factory_day, factory_efficiency_ramp, non_core_efficiency_cap, captured_factory_reset, directive_cost_pp, conscription_upgrade_cost_pp, wargoal_daily_pp_cost,
        tension_per_state, tension_decay_daily, truce_period_days, truce_break_cost_pp, joining_nap_war_penalty, surrender_level, module_add_xp, module_replace_xp,
        module_convert_xp, module_remove_xp, division_group_cost_xp, division_change_cost_xp, division_support_cost_xp, branch_experience_caps, field_experience_scale, field_experience_max_per_day,
        training_max_daily_country_exp, training_min_strength, training_org, out_of_fuel_training_xp_mult, corps_commander_divisions_cap, field_marshal_divisions_cap, field_marshal_armies_cap, field_marshal_army_bonus_ratio,
        initial_state_resistance, initial_state_compliance, compliance_factor_on_controller_change, compliance_decay_at_max, compliance_decay_lost_states, initial_history_compliance, no_compliance_gain_enable_limit, resistance_target_to_reenable,
        compliance_growth_base, compliance_growth_min, compliance_growth_max, compliance_growth_at_peace, compliance_growth_has_claim, resistance_target_base, resistance_target_vp_thresholds, resistance_target_has_claim,
        resistance_target_per_stability_loss, resistance_target_per_compliance_raw, resistance_target_min_non_compliance_raw, resistance_target_at_peace, resistance_target_capitulated, resistance_target_pop_low, resistance_target_pop_very_low, resistance_pop_low_cutoff,
        resistance_pop_very_low_cutoff, resistance_growth_base, resistance_growth_min, resistance_growth_max, resistance_decay_base, resistance_decay_min, resistance_decay_max, resistance_decay_has_claim,
        resistance_decay_modifier_factors, resistance_ratio_diff_to_spread, resistance_activity_chance_at_max, naval_range_to_ingame_distance, submarine_base_stealth, submarine_reveal_detection_mult, submarine_hide_timeout, submarine_revealed_timeout,
        submarine_torpedo_reveal_mult, naval_carrier_activate_hours, naval_capital_activate_hours, naval_all_activate_hours, naval_gun_cooldowns, naval_aggression, naval_base_hit, naval_min_hit,
        naval_damage_randomness, naval_damage_to_str, naval_crit_chance, naval_crit_mult, naval_torpedo_crit_chance, naval_torpedo_crit_mult, naval_piercing_thresholds, naval_piercing_damage,
        naval_piercing_critical, leader_xp_per_unit_in_combat, unit_experience_per_training_day, training_experience_scale, army_training_count_lerp, army_training_count_decrease, unit_experience_per_combat_hour, training_max_level,
        min_division_deployment_training, leader_experience_scale, commander_level_up_stat_count, resistance_activity_min_garrison_penetrate, garrison_manpower_lost_by_attack, garrison_equipment_lost_by_attack, maximum_garrison_hardness_when_attacked, naval_hit_divisor,
        wing_size, air_wing_max_size, air_zone_px, mission_efficiency_at_lack_of_fuel, air_rain_efficiency, air_blizzard_efficiency, air_attack_night_factor, air_bombing_night_factor,
        air_cas_night_factor, efficiency_region_change_penalty, efficiency_gain_default, efficiency_gain_fighter, efficiency_gain_cas, efficiency_gain_naval_bomber, efficiency_gain_tactical_bomber, efficiency_gain_strategic_bomber,
        air_damage_stats_mult, air_better_agility_damage_reduction, air_biggest_agility_diff, air_better_speed_damage_increase, air_biggest_speed_diff, air_multiplane_cap, air_damage_scale, air_combat_final_damage_scale,
        air_combat_final_damage_planes, air_combat_final_damage_planes_factor, air_hours_delay_after_combat, air_port_strikes_delay_multiplier, air_escort_factor, air_escort_speed_factor, air_escort_agility_factor, air_escort_attack_factor,
        air_plane_hp_per_defence, air_top_speed_damage_bonus, air_wing_max_stats_speed, air_wing_max_stats_bombing, radar_range_base, radar_range_min, radar_range_max, air_aa_superiority_mult,
        air_detect_occupation, air_detect_radar, air_detect_aircrafts, air_detect_effective_count, air_detect_night, air_detect_no_search, air_detect_efficiency_base, air_detect_efficiency_radar,
        air_detect_efficiency_random, air_rain_detection, air_blizzard_detection, air_rain_accidents, air_blizzard_accidents, air_light_rain, air_sandstorm, naval_rain_weather,
        naval_blizzard_weather, air_aa_bombing_damage_factor, air_aa_plane_damage_factor, air_aa_plane_damage_chance, air_logistics_train_damage_factor, air_logistics_train_damage_disruption_mitigation, air_logistics_train_damage_disruption_smoothing, air_logistics_disruption_min_damage_factor,
        air_logistics_max_disruption_damage_to_consider, air_logistics_direct_disruption_damage_factor, air_logistics_railway_damage_spill_factor, sea_zone_px, supply_disruption_daily_recovery,
    }
}
