//! Ordered key/field/conversion tables for scalar define assignments.
//! Keep tables in their original sections and between the same coupled rules:
//! later canonical sections and aliases must retain their existing precedence.
use super::*;
use aoww_types::cast;
use aoww_types::slice::Pairs;

macro_rules! table_value {
    ($map:ident, $key:literal, get_f) => {
        get_f($map, $key)
    };
    ($map:ident, $key:literal, get_i) => {
        get_i($map, $key)
    };
    ($map:ident, $key:literal, pct_to_i) => {
        pct_to_i($map, $key)
    };
    ($map:ident, $key:literal, pct1000) => {
        pct1000($map, $key)
    };
    ($map:ident, $key:literal, get_pairs) => {
        get_pairs($map, $key)
    };
    ($map:ident, $key:literal, get_mission_costs) => {
        get_mission_costs($map, $key)
    };
    ($map:ident, $key:literal, raw) => {
        $map.get($key)
    };
    ($map:ident, $key:literal, $local:ident) => {
        $local($key)
    };
}

macro_rules! load_values {
    ($target:ident, $map:ident;
     $($key:literal => $field:ident: $reader:ident $(.$method:ident($argument:expr))*
       => |$value:ident| $convert:expr; )*) => {
        $(if let Some($value) = table_value!($map, $key, $reader)$(.$method($argument))* {
            $target.$field = $convert;
        })*
    };
}

mod air_economy;
use air_economy::*;

pub(super) fn from_sections(sections: &Sections) -> Result<Defines, DefinesError> {
    // Loaded absence is Unknown; the synthetic default is not a native fallback.
    let mut d = Defines {
        decision_runtime: decision_runtime::from_sections(sections),
        local_manpower_accessible_non_core_factor: None,
        max_non_core_manpower_factor: None,
        ..Default::default()
    };
    navy_experience::load_sections(sections, &mut d.navy_ship_experience)?;
    carrier_battle::load_sections(sections, &mut d.carrier_battle)?;
    supply_routing::load_sections(sections, &mut d.supply_routing)?;
    naval_search::load_sections(sections, &mut d.naval_search)?;
    army_hq::load_sections(sections, &mut d.army_hq)?;
    naval_condition::load_sections(sections, &mut d.naval_condition)?;
    naval_position::load_sections(sections, &mut d.naval_position)?;
    naval_mines::load_sections(sections, &mut d.naval_mines)?;
    naval_shore::load_sections(sections, &mut d.naval_shore)?;
    bombing::load_sections(sections, &mut d.bombing)?;
    faction_theaters::load_sections(sections, &mut d.faction_theaters)?;
    d.spymaster = intelligence_coordination::from_sections(sections)?;
    load_scalar_section_pairs(sections, &mut d)?;
    load_diplomacy_faction_kick_defines(sections, &mut d)?;
    load_military_prison_and_xp_drop_defines(sections, &mut d)?;
    load_legacy_autonomy_and_railwaygun_defines(sections, &mut d);
    load_ai_defines(sections, &mut d);
    load_diplomacy_defines(sections, &mut d);
    load_country_defines(sections, &mut d)?;
    load_project_defines(sections, &mut d)?;
    load_nuclear_and_raid_defines(sections, &mut d)?;
    load_doctrine_and_resistance_exile_defines(sections, &mut d);
    load_operatives_defines(sections, &mut d);
    load_country_collab_and_cp_defines(sections, &mut d);
    load_military_defines(sections, &mut d)?;
    load_supply_defines(sections, &mut d);
    load_mio_and_tech_defines(sections, &mut d);
    load_air_recon_defines(sections, &mut d)?;
    load_air_defines(sections, &mut d)?;
    load_buildings_defines(sections, &mut d);
    load_navy_defines(sections, &mut d)?;
    load_market_defines(sections, &mut d);
    load_production_defines(sections, &mut d)?;
    load_economy_and_late_diplomacy_defines(sections, &mut d);
    load_resistance_and_compliance_defines(sections, &mut d)?;
    Ok(d)
}

fn load_scalar_section_pairs(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    for (section, key, target) in [
        ("NCOUNTRY", "BASE_MOBILIZATION_SPEED", &mut d.base_mobilization_speed),
        ("NSUPPLY", "TRUCK_ATTRITION", &mut d.truck_natural_attrition),
        ("NSUPPLY", "TRUCK_ATTRITION_FACTOR", &mut d.truck_natural_attrition_factor),
    ] {
        if let Some(raw) = sections.get(section).and_then(|m| m.get(key)) {
            *target = Some(
                raw.parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid {section}.{key}")))?,
            );
        }
    }
    if let Some(m) = sections.get("NFACTIONS") {
        for (key, field) in [
            ("DOCTRINE_SHARING_BASE_MASTERY_GAIN_MONTHLY", &mut d.mastery_sharing_monthly),
            ("DOCTRINE_SHARING_MONTHLY_MASTERY_GAIN_PER_COMMANDER", &mut d.mastery_sharing_per_commander),
        ] {
            if let Some(raw) = m.get(key) {
                *field = raw
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NFactions.{key}")))?;
            }
        }
    }
    if let Some(raw) = sections.get("NTRADE").and_then(|m| m.get("RELATION_TRADE_FACTOR")) {
        d.relation_trade_factor = raw
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| DefinesError::from_args(format_args!("invalid NTrade.RELATION_TRADE_FACTOR")))?;
    }
    Ok(())
}

fn load_diplomacy_faction_kick_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NDIPLOMACY") {
        for (key, field) in [
            ("TRUCE_PERIOD_AFTER_KICKING_FROM_FACTION", &mut d.faction_kick_truce_days),
            ("NUM_DAYS_TO_ENABLE_KICKING_NEW_MEMBERS_OF_FACTION", &mut d.faction_kick_min_membership_days),
            ("NUM_DAYS_TO_ENABLE_REINVITE_KICKED_NATIONS", &mut d.faction_reinvite_days),
        ] {
            if let Some(raw) = m.get(key) {
                *field = raw.parse::<u32>().map_err(|_| DefinesError::from_args(format_args!("invalid NDiplomacy.{key}")))?;
            }
        }
    }
    Ok(())
}

fn load_military_prison_and_xp_drop_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NMILITARY") {
        load_values! { d, m;
            "PREFERRED_PRISON_VP" => prison_preferred_vp: raw => |raw| raw.parse::<u32>().need("invalid NMilitary.PREFERRED_PRISON_VP")?;
        }
        for (key, field) in [
            ("BATALION_NOT_CHANGED_EXPERIENCE_DROP", &mut d.division_same_battalion_xp_drop),
            ("BATALION_CHANGED_EXPERIENCE_DROP", &mut d.division_changed_battalion_xp_drop),
        ] {
            if let Some(raw) = m.get(key) {
                *field = raw
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NMilitary.{key}")))?;
            }
        }
    }
    Ok(())
}

fn load_legacy_autonomy_and_railwaygun_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NDEFINES") {
        load_values! { d, m;
            "AUTONOMY_LEVEL_CHANGE_SANCTUARY" => autonomy_level_change_sanctuary: get_i => |v| cast::to_u16(v.clamp(0, u16::MAX as i64));
            "AUTONOMY_LEVEL_CHANGE_PP_COST_BASE" => autonomy_level_change_pp_cost_base: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "AUTONOMY_LEVEL_CHANGE_PP_ANNEX" => autonomy_level_change_pp_annex: get_i => |v| cast::to_i32(v.clamp(0, i32::MAX as i64));
            "AUTONOMY_LEVEL_CHANGE_PP_FREE" => autonomy_level_change_pp_free: get_i => |v| cast::to_i32(v.clamp(0, i32::MAX as i64));
            "MAX_SCORE_DIFF_TO_CHANGE_AUTONOMY" => max_score_diff_to_change_autonomy: get_f => |v| cast::f64_to_f32(v.max(0.0));
        }
    }
    // In the installed game these autonomy values are nested under
    // NDefines.NDiplomacy. Keep direct NDefines values above for older data
    // packs and synthetic tests, while letting the canonical section win.
    if let Some(m) = sections.get("NRAILWAYGUN")
        && let Some(v) = get_f(m, "BASE_CAPTURE_CHANCE").filter(|v| v.is_finite())
    {
        d.hub_truck_capture_share = cast::f64_to_f32(v).clamp(0.0, 1.0);
    }
}

fn load_ai_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NAI") {
        load_values! { d, m;
            "DIPLOMATIC_ACTION_GOOD_BAD_RATIO_THRESHOLD" => diplomatic_good_bad_threshold: get_f.filter(|v| v.is_finite() && v.abs() <= i32::MAX as f64) => |v| cast::f64_to_i32(v.trunc());
            "EQUIPMENT_MARKET_UPDATE_FREQUENCY_DAYS" => ai_market_every: get_f => |v| cast::f64_to_u32(v.max(1.0));
            "EQUIPMENT_MARKET_MAX_CIVS_FOR_PURCHASES_RATIO" => ai_market_civ_ratio: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "EQUIPMENT_MARKET_BASE_MARKET_RATIO" => ai_market_sale_ratio: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "EQUIPMENT_MARKET_DEFAULT_CIC_CHUNK_FOR_SALE" => ai_market_chunk_cic: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "EQUIPMENT_MARKET_NR_DELIVERIES_SOFT_MAX" => ai_market_deliveries: get_f => |v| cast::f64_to_u32(v.max(1.0));
            "LENDLEASE_FRACTION_OF_STOCKPILE" => lend_lease_stockpile_fraction: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "LENDLEASE_FRACTION_OF_PRODUCTION" => ai_lend_lease_production_fraction: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "MINIMUM_MONTHLY_LEND_LEASE_EQUIPMENT" => ai_lend_lease_min_monthly: get_f => |v| cast::f64_to_i64(v.max(0.0));
            "MINIMUM_EQUIPMENT_TO_ASK_LEND_LEASE" => ai_lend_lease_min_to_ask: get_f => |v| cast::f64_to_i64(v);
            "DIPLOMACY_LEND_LEASE_MONTHS_TO_CANCEL" => ai_lend_lease_months_to_cancel: get_f => |v| cast::f64_to_u32(v.max(0.0));
            "PROPOSE_LEND_LEASE_AIDESIRE_SAME_IDEOLOGY" => ai_lend_lease_same_ideology: get_f => |v| cast::f64_to_i32(v);
            "PROPOSE_LEND_LEASE_AIDESIRE_SAME_IDEOLOGY_CIVIL_WAR" => ai_lend_lease_same_ideology_civil_war: get_f => |v| cast::f64_to_i32(v);
            "PRODUCTION_EQUIPMENT_SURPLUS_FACTOR" => ai_production_surplus_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "WANTED_LAND_PLANES_PER_DIVISION" => ai_wanted_planes_per_division: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "RESEARCH_AHEAD_OF_TIME_FACTOR" => ai_research_ahead_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "MAX_AHEAD_RESEARCH_PENALTY" => ai_research_max_ahead: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "RESEARCH_YEARS_BEHIND_FACTOR" => ai_research_years_behind_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "RESEARCH_LENGTH_FACTOR" => ai_research_length_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "RESEARCH_BASE_DAYS" => ai_research_base_days: get_f => |v| cast::f64_to_f32(v).max(1.0);
            "RESEARCH_BONUS_FACTOR" => ai_research_bonus_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "RESEARCH_WEIGHT_TRUNCATION_THRESHOLD" => ai_research_truncation: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "DIPLOMACY_ACCEPT_ATTACHE_BASE" => attache_accept_base: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v);
            "DIPLOMACY_ACCEPT_ATTACHE_OPINION_TRASHHOLD" => attache_accept_opinion_threshold: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v);
            "DIPLOMACY_ACCEPT_ATTACHE_OPINION_PENALTY" => attache_accept_opinion_penalty: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v);
        }
    }
}

fn load_diplomacy_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NDIPLOMACY") {
        let bound = |key| {
            get_f(m, key)
                .filter(|v| v.is_finite() && v.fract() == 0.0 && *v >= i32::MIN as f64 && *v <= i32::MAX as f64)
                .map(cast::f64_to_i32)
        };
        let min = bound("MIN_OPINION_VALUE").unwrap_or(d.opinion_min);
        let max = bound("MAX_OPINION_VALUE").unwrap_or(d.opinion_max);
        if min <= max {
            d.opinion_min = min;
            d.opinion_max = max;
        }
        // Preserve the full i32 define input. The native template constructor
        // consumes its signed low16, independently of final opinion caps.
        load_values! { d, m;
            "MIN_TRUST_VALUE" => trust_min: bound => |v| v;
            "MAX_TRUST_VALUE" => trust_max: bound => |v| v;
            "MIN_LICENSE_ACTIVE_DAYS" => license_min_active_days: get_i => |v| cast::to_u32(v.clamp(0, u32::MAX as i64));
            "EQUIPMENT_PURCHASE_ACCEPTANCE_SAME_IDEOLOGY" => market_accept_same_ideology: get_f => |v| cast::f64_to_f32(v);
            "EQUIPMENT_PURCHASE_ACCEPTANCE_NON_AGGRESSION_PACT" => market_accept_nap: get_f => |v| cast::f64_to_f32(v);
            "EQUIPMENT_PURCHASE_ACCEPTANCE_COMPETING_FACTIONS" => market_accept_competing_factions: get_f => |v| cast::f64_to_f32(v);
            "EQUIPMENT_PURCHASE_ACCEPTANCE_EMBARGO" => market_accept_embargo: get_f => |v| cast::f64_to_f32(v);
            "EMBARGO_COST" => embargo_cost: get_f => |v| cast::f64_to_f32(v).max(0.0);
        }
        for (key, slot) in [
            ("BASE_IMPROVE_RELATION_COST", &mut d.improve_relation_cost),
            ("BASE_IMPROVE_RELATION_SAME_IDEOLOGY_GROUP_MAINTAIN_COST", &mut d.improve_relation_same_cost),
            ("BASE_IMPROVE_RELATION_DIFFERENT_IDEOLOGY_GROUP_MAINTAIN_COST", &mut d.improve_relation_diff_cost),
            ("MAX_REMEMBERED_LEASED_IC", &mut d.leased_ic_max),
            ("MAX_OPINION_FOR_LEASED_IC", &mut d.leased_ic_opinion),
            ("MONTHLY_LEASED_IC_DECAY", &mut d.leased_ic_decay),
        ] {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0) {
                *slot = cast::f64_to_f32(v);
            }
        }
        for (key, slot) in [
            ("OPINION_FOR_DEMO_FROM_WT_GENERATION", &mut d.opinion_demo_wt),
            ("EQUIPMENT_PURCHASE_ACCEPTANCE_OPINION", &mut d.market_accept_opinion),
            ("LICENSE_ACCEPTANCE_OPINION_FACTOR", &mut d.license_accept_opinion),
        ] {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite()) {
                *slot = cast::f64_to_f32(v);
            }
        }
        for (key, slot) in [
            ("LICENSE_ACCEPTANCE_PUPPET_BASE", &mut d.license_accept_puppet),
            ("LICENSE_ACCEPTANCE_TECH_DIFFERENCE", &mut d.license_accept_tech_year),
            ("LICENSE_ACCEPTANCE_TECH_DIFFERENCE_BASE", &mut d.license_accept_tech_base),
            ("LICENSE_ACCEPTANCE_SAME_FACTION", &mut d.license_accept_same_faction),
        ] {
            // Converts the source double toward zero
            // before its dword store. Preserve ordinary i32-range values from
            // the source token; passing through f32 first would lose points.
            // Out-of-range/nonfinite native coercion remains unsupported.
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && v.trunc() >= i32::MIN as f64 && v.trunc() <= i32::MAX as f64) {
                *slot = cast::f64_to_i32(v);
            }
        }
        load_values! { d, m;
            "LL_TO_OVERLORD_AUTONOMY_DAILY_BASE" => ll_to_overlord_autonomy_base: get_f => |v| cast::f64_to_f32(v);
            "LL_TO_OVERLORD_AUTONOMY_DAILY_FACTOR" => ll_to_overlord_autonomy_factor: get_f => |v| cast::f64_to_f32(v);
            "LL_TO_PUPPET_AUTONOMY_DAILY_BASE" => ll_to_puppet_autonomy_base: get_f => |v| cast::f64_to_f32(v);
            "LL_TO_PUPPET_AUTONOMY_DAILY_FACTOR" => ll_to_puppet_autonomy_factor: get_f => |v| cast::f64_to_f32(v);
            "BASE_SEND_ATTACHE_COST" => attache_pp_cost: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v).max(0.0);
            "BASE_SEND_ATTACHE_CP_COST" => attache_cp_cost: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v).max(0.0);
            "ATTACHE_TO_SUBJECT_EFFECT" => attache_to_subject: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v);
            "ATTACHE_TO_OVERLORD_EFFECT" => attache_to_overlord: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v);
            "NAP_EXPIRY_MONTHS" => nap_expiry_months: get_i => |v| cast::to_u32(v.clamp(1, 1200));
            "NAP_UNBREAKABLE_MONTHS" => nap_unbreakable_months: get_i => |v| cast::to_u32(v.clamp(0, 1200));
            "NAP_FORCE_BALANCE_RULE_MONTHS" => nap_force_balance_rule_months: get_i => |v| cast::to_u32(v.clamp(1, 1200));
        }
        for (slot, key) in d.nap_break_force_balance.iter_mut().zip([
            "NAP_BREAK_FORCE_BALANCE_1",
            "NAP_BREAK_FORCE_BALANCE_2",
            "NAP_BREAK_FORCE_BALANCE_3",
        ]) {
            if let Some(v) = get_f(m, key) {
                *slot = cast::f64_to_f32(v).max(0.0);
            }
        }
        load_values! { d, m;
            "AUTONOMY_LEVEL_CHANGE_SANCTUARY" => autonomy_level_change_sanctuary: get_i => |v| cast::to_u16(v.clamp(0, u16::MAX as i64));
            "AUTONOMY_LEVEL_CHANGE_PP_COST_BASE" => autonomy_level_change_pp_cost_base: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "AUTONOMY_LEVEL_CHANGE_PP_ANNEX" => autonomy_level_change_pp_annex: get_i => |v| cast::to_i32(v.clamp(0, i32::MAX as i64));
            "AUTONOMY_LEVEL_CHANGE_PP_FREE" => autonomy_level_change_pp_free: get_i => |v| cast::to_i32(v.clamp(0, i32::MAX as i64));
            "MAX_SCORE_DIFF_TO_CHANGE_AUTONOMY" => max_score_diff_to_change_autonomy: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "RESOURCE_SENT_AUTONOMY_DAILY_BASE" => resource_sent_autonomy_daily_base: get_f => |v| cast::f64_to_f32(v);
            "RESOURCE_SENT_AUTONOMY_DAILY_FACTOR" => resource_sent_autonomy_daily_factor: get_f => |v| cast::f64_to_f32(v);
            "MASTER_BUILD_AUTONOMY_FACTOR" => master_build_autonomy_factor: get_f => |v| cast::f64_to_f32(v);
            "AUTONOMOUS_TOTAL_SCORE" => autonomous_total_score: get_i => |v| cast::to_i32(v.clamp(1, i32::MAX as i64));
        }
    }
}

fn load_country_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NCOUNTRY") {
        for (key, slot) in [
            ("LOCAL_MANPOWER_ACCESSIBLE_NON_CORE_FACTOR", &mut d.local_manpower_accessible_non_core_factor),
            ("MAX_NON_CORE_MANPOWER_FACTOR", &mut d.max_non_core_manpower_factor),
        ] {
            if let Some(raw) = m.get(key) {
                *slot = Some(
                    raw.parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                        .ok_or_else(|| DefinesError::from_args(format_args!("invalid NCountry.{key}: {raw}")))?,
                );
            }
        }
        load_values! { d, m;
            "REINFORCEMENT_DELIVERY_SPEED_MIN" => reinforce_delivery_min: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "ARMY_COUNT_DAILY_LERP_FOR_TRAINING_XP" => army_training_count_lerp: get_f.filter(|v| v.is_finite() && *v >= 0.0) => |v| cast::f64_to_f32(v);
            "ARMY_COUNT_DAILY_DECREASE_FOR_TRAINING_XP" => army_training_count_decrease: get_f.filter(|v| v.is_finite() && *v >= 0.0) => |v| cast::f64_to_f32(v);
            "EVENT_PROCESS_OFFSET" => event_process_offset: get_i => |v| cast::wrap_i64_to_u32(v.max(1));
            "GIE_MAX_LEGITIMACY" => gie_max_legitimacy: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v).max(0.0);
            "GIE_LIBERATED_NATION_DAILY_LEGITIMACY_CHANGE" => gie_liberated_daily_legitimacy: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v);
        }
        let f = |key: &str| get_f(m, key).filter(|v| v.is_finite()).map(cast::f64_to_f32);
        load_values! { d, m;
            "GIE_CAPITULATION_LEGITIMACY_WARSCORE_FACTOR" => gie_legitimacy_per_contribution: f => |v| v.max(0.0);
            "GIE_CAPITULATION_LEGITIMACY_WARLENGTH_FACTOR" => gie_legitimacy_per_war_week: f => |v| v.max(0.0);
            "GIE_CAPITULATE_MAX_STOCKPILE_TRANSFER" => gie_stockpile_transfer_max: f => |v| v.clamp(0.0, 1.0);
            "GIE_CAPITULATE_MIN_LEGIT_FOR_TRANSFER" => gie_stockpile_transfer_min_legitimacy: f => |v| v.max(0.0);
            "GIE_ESCAPING_DIVISIONS_AMOUNT_RATIO" => gie_escaping_divisions_ratio: f => |v| v.clamp(0.0, 1.0);
            "COUNTRY_MANPOWER_CAPITULATED_FREE_POOL_FACTOR" => gie_capitulated_manpower_kept: f => |v| v.clamp(0.0, 1.0);
            "GIE_EXILE_TRANSFER_ON_LEADER_CAPITULATION_MANPOWER_FACTOR" => gie_transfer_manpower_kept: f => |v| v.clamp(0.0, 1.0);
            "GIE_VETERAN_MANPOWER_CORE_GAIN_FACTOR" => gie_manpower_core_gain: f => |v| v.max(0.0);
            "GIE_VETERAN_MANPOWER_NON_CORE_GAIN_FACTOR" => gie_manpower_non_core_gain: f => |v| v.max(0.0);
            "GIE_MANPOWER_TOTAL_MAX_FACTOR" => gie_manpower_max_factor: f => |v| v.max(0.0);
            "GIE_MANPOWER_RATO_OF_MAX_START_PENALTY" => gie_manpower_penalty_start: f => |v| v.clamp(0.0, 1.0);
            "GIE_MANPOWER_GAIN_PENALTY_MAX" => gie_manpower_penalty_max: f => |v| v.clamp(0.0, 1.0);
            "GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY" => gie_troop_recruitment_legitimacy: f => |v| v.max(0.0);
            "GIE_HOST_CIC_FROM_LEGITIMACY_MAX" => gie_host_civ_max: f => |v| v.max(0.0);
            "GIE_HOST_MIC_FROM_LEGITIMACY_MAX" => gie_host_mil_max: f => |v| v.max(0.0);
            "GIE_CONVOY_ON_CREATION" => gie_convoys_on_creation: get_i => |v| cast::to_i32(v.clamp(0, i32::MAX as i64));
            "GIE_ESCAPING_DIVISIONS_XP_BOOST" => gie_escaping_xp_boost: f => |v| v.clamp(0.0, 1.0);
            "GIE_ESCAPING_DIVISIONS_EQUIPMENT_RATIO" => gie_escaping_equipment_ratio: f => |v| v.clamp(0.0, 1.0);
            "GIE_DIVISION_ATTACK_BONUS_AGAINST_OCCUPIER" => gie_attack_vs_occupier: f => |v| v.max(-1.0);
            "GIE_DIVISION_DEFENSE_BONUS_AGAINST_OCCUPIER" => gie_defense_vs_occupier: f => |v| v.max(-1.0);
            "GIE_DIVISION_ATTACK_BONUS_ON_CORE" => gie_attack_on_core: f => |v| v.max(-1.0);
            "GIE_DIVISION_DEFENSE_BONUS_ON_CORE" => gie_defense_on_core: f => |v| v.max(-1.0);
            "GIE_WARSCORE_GAIN_LEGITIMACY_FACTOR" => gie_warscore_legitimacy: f => |v| v.max(0.0);
            "GIE_ESCAPING_DIVISIONS_TRANSFER_DAYS" => gie_escape_transfer_days: get_i => |v| cast::to_u32(v.clamp(0, 3650));
            "GIE_EXILE_AIR_RECRUITMENT_LEGITIMACY" => gie_air_recruitment_legitimacy: f => |v| v.max(0.0);
        }
        for (key, slot) in [
            ("GIE_EXILE_AIR_START_EXPERIENCE", &mut d.gie_exile_air_start_experience),
            ("GIE_EXILE_TROOPS_DEPLOY_TRAINING_MAX_LEVEL", &mut d.gie_exile_troops_deploy_training_max_level),
        ] {
            if let Some(raw) = m.get(key) {
                *slot = raw
                    .parse::<u8>()
                    .ok()
                    .filter(|&v| v <= 4)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NCountry.{key}: {raw}")))?;
            }
        }
        if let Some(levels) = m
            .get("GIE_EXILE_ARMY_LEADER_LEGITIMACY_LEVELS")
            .and_then(|s| s.split(',').map(|x| x.trim().parse::<f32>()).collect::<Result<Vec<_>, _>>().ok())
            && levels.len() <= 8
            && levels.iter().all(|v| v.is_finite() && *v >= 0.0)
        {
            d.gie_army_leader_levels = levels;
        }
        load_values! { d, m;
            "GIE_EXILE_ARMY_LEADER_START_LEVEL" => gie_army_leader_start_level: get_i => |v| cast::to_u8(v.clamp(1, 9));
            "ATTACHE_XP_SHARE" => attache_xp_share: f => |v| v.clamp(0.0, 10.0);
        }
    }
    Ok(())
}

fn load_project_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NPROJECT") {
        let f = |k: &str| get_f(m, k).filter(|v| v.is_finite()).map(cast::f64_to_f32);
        let list = |k: &str| {
            m.get(k)
                .and_then(|s| s.split(',').map(|x| x.trim().parse::<f32>()).collect::<Result<Vec<_>, _>>().ok())
                .filter(|v| !v.is_empty() && v.iter().all(|x| x.is_finite()))
        };
        load_values! { d, m;
            "DEFAULT_EMPTY_REWARD_WEIGHT" => sp_empty_reward_weight: f => |v| v.max(0.0);
            "ITERATION_REWARD_DEFAULT_WEIGHT" => sp_reward_weight: f => |v| v.max(0.0);
            "MINIMUM_PROJECT_SPEED_FACTOR_FROM_SUPPLY" => sp_min_supply_factor: f => |v| v.clamp(0.0, 1.0);
            "NEEDED_SUPPLY_FOR_FULL_SPEED_PROJECT" => sp_supply_for_full_speed: f => |v| v.max(0.0);
            "MINIMUM_PROJECT_SPEED_FACTOR_FROM_RESOURCE_SHORTAGE" => sp_min_resource_factor: f => |v| v.clamp(0.0, 1.0);
            "DEFAULT_PROJECT_COMPLETION_SCIENTIST_EXPERIENCE_GAIN" => sp_completion_xp: f => |v| v.max(0.0);
            "SCIENTIST_INJURED_FACTOR" => sp_injured_factor: f => |v| v.clamp(0.0, 1.0);
            "RECRUIT_SCIENTIST_ONE_TRAIT_CHANCE" => sp_recruit_trait_chance: f => |v| v.clamp(0.0, 1.0);
            "SCIENTIST_BASIC_RESEARCH_DAILY_XP_GAIN" => sp_basic_research_xp: f => |v| v.max(0.0);
            "RECRUIT_SCIENTIST_COST" => sp_recruit_cost: list => |v| v;
            "SCIENTIST_SKILL_LEVEL_THRESHOLDS" => sp_level_thresholds: list => |v| v;
            "SCIENTIST_SKILL_LEVEL_SPEED_MODIFIER" => sp_level_speed: list => |v| v;
            "PROJECT_LOSS_FACTOR_ON_CAPTURE" => sp_capture_loss: f => |v| v.clamp(0.0, 1.0);
            "PROJECT_CAPTURE_GAIN_RATIO" => sp_capture_gain: f => |v| v.clamp(0.0, 1.0);
            "PROJECT_CAPTURE_BREAKTHROUGH_PROGRESS" => sp_capture_breakthrough: f => |v| v.max(0.0);
            "PROJECT_CAPTURE_DIMINISHING_RETURN" => sp_capture_diminishing: f => |v| v.clamp(0.0, 1.0);
            "BASIC_RESEARCH_TECHNOLOGY_BONUS_FACTOR" => sp_basic_research_tech_bonus: f => |v| v.max(0.0);
            "BASIC_RESEARCH_TECHNOLOGY_BONUS_DIMINISHING_RETURN_FACTOR" => sp_basic_research_diminishing: f => |v| v.clamp(0.0, 1.0);
        }
        if let Some(raw) = m.get("AMOUNT_OF_SUPPORTIVE_SCIENTISTS") {
            d.sp_supportive_limit = cast::f64_to_u32(
                raw.parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0 && v.fract() == 0.0 && *v <= u32::MAX as f64)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NProject.AMOUNT_OF_SUPPORTIVE_SCIENTISTS")))?,
            );
        }
        for (key, target) in [
            ("SUPPORTIVE_SCIENTISTS_FRACTION", &mut d.sp_supportive_fraction),
            ("SUPPORTIVE_SCIENITST_PROGRESS_BONUS", &mut d.sp_supportive_progress),
            ("SUPPORTIVE_SCIENTISTS_SHARING_BONUS", &mut d.sp_supportive_sharing),
        ] {
            if let Some(raw) = m.get(key) {
                *target = raw
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NProject.{key}")))?;
            }
        }
        load_values! { d, m;
            "BREAKTHROUGH_DAILY_TECHNOLOGY_GAIN" => sp_breakthrough_tech_gain: f => |v| v.max(0.0);
            "BREAKTHROUGH_DAILY_SCIENTIST_SKILL_GAIN" => sp_breakthrough_skill_gain: f => |v| v.max(0.0);
        }
        if let Some(value) = m.get("BREAKTHROUGH_DAILY_NUCLEAR_REACTOR_GAIN") {
            d.sp_breakthrough_reactor_gain =
                value.parse::<f32>().ok().filter(|v| v.is_finite() && *v >= 0.0).need("invalid BREAKTHROUGH_DAILY_NUCLEAR_REACTOR_GAIN")?;
        }
        // Levels run 0..=thresholds; each needs a speed modifier.
        if d.sp_level_speed.len() != d.sp_level_thresholds.len() + 1 {
            d.sp_level_speed.resize(d.sp_level_thresholds.len() + 1, 0.0);
        }
    }
    Ok(())
}

fn load_nuclear_and_raid_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NMilitary")
        && let Some(value) = m.get("NUKE_DELAY_HOURS")
    {
        d.nuke_delay_hours = value.parse::<u32>().map_err(|_| DefinesError::from_args(format_args!("invalid NUKE_DELAY_HOURS")))?;
    }
    if let Some(m) = sections.get("NCountry") {
        for (row, prefix) in d.nuclear_war_support.iter_mut().zip(["NUCLEAR_BOMB", "THERMONUCLEAR_BOMB"]) {
            for (j, (slot, suffix)) in row.iter_mut().zip(["INFRA", "VP"]).enumerate() {
                let key = format!("{prefix}_DROP_WAR_SUPPORT_EFFECT_MAX_{suffix}");
                if let Some(value) = m.get(&key) {
                    *slot = value
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && *v > 0.0 && (j != 0 || *v <= 1.0))
                        .ok_or_else(|| DefinesError::from_args(format_args!("invalid {key}")))?;
                }
            }
        }
    }
    if let Some(m) = sections.get("NRAID") {
        for (row, prefix) in d.nuclear_damage_range.iter_mut().zip(["NUCLEAR_BOMB", "THERMONUCLEAR_BOMB"]) {
            for (slot, bound) in row.iter_mut().zip(["MIN", "MAX"]) {
                let key = format!("{prefix}_{bound}_DAMAGE_PERCENT");
                if let Some(value) = m.get(&key) {
                    *slot = value
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                        .ok_or_else(|| DefinesError::from_args(format_args!("invalid {key}")))?;
                }
            }
            let [min, max] = *row;
            ensure!(min <= max, "invalid nuclear damage range");
        }
        for (slot, key) in
            d.nuclear_production_scale.iter_mut().zip(["NUCLEAR_BOMB_PRODUCTION_SCALE", "THERMONUCLEAR_BOMB_PRODUCTION_SCALE"])
        {
            if let Some(value) = m.get(key) {
                *slot = value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid {key}")))?;
            }
        }
        load_values! { d, m;
            "RAID_DEFAULT_TARGET_COOLDOWN_DAYS" => raid_target_cooldown_days: get_i => |v| aoww_types::cast::to_u32(v.max(0));
            "RAID_OUTCOME_REPORT_DAYS_TO_LIVE" => raid_report_lifetime: get_i => |v| aoww_types::cast::to_u32(v.max(0));
        }
        for (key, field, positive) in [
            ("RAID_UNIT_SPEED_MULTIPLIER", &mut d.raid_unit_speed_multiplier, true),
            ("BASE_NAVAL_COMMANDO_RAID_DISTANCE", &mut d.raid_naval_commando_distance, false),
        ] {
            if let Some(value) = m.get(key) {
                *field = value
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && if positive { *v > 0.0 } else { *v >= 0.0 })
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid {key}")))?;
            }
        }
        for (setting, (success, disaster)) in
            ["LOW", "MEDIUM", "HIGH"].iter().zip(d.raid_risk_success.iter_mut().zip(d.raid_risk_disaster.iter_mut()))
        {
            for (key, value) in [("SUCCESS", success), ("DISASTER", disaster)] {
                if let Some(v) = get_f(m, &format!("RAID_{setting}_RISK_SETTING_{key}_MODIFIER")).filter(|v| v.is_finite()) {
                    *value = cast::f64_to_f32(v);
                }
            }
        }
    }
    Ok(())
}

fn load_doctrine_and_resistance_exile_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NDOCTRINES") {
        let f = |k: &str| get_f(m, k).filter(|v| v.is_finite() && *v >= 0.0 && *v <= f32::MAX as f64).map(cast::f64_to_f32);
        load_values! { d, m;
            "MILITARY_ATTACHE_MASTERY_TRANSFER_FACTOR" => attache_mastery_transfer: f => |v| v;
            "BASE_MASTERY_GAIN_TARGET_MANPOWER" => mastery_target_manpower: f.filter(|v| *v > 0.0) => |v| v;
            "TRAINING_MASTERY_GAIN_FACTOR" => mastery_training_factor: f => |v| v;
            "MAX_MONTHLY_MASTERY_GAIN" => mastery_max_monthly: f => |v| v;
        }
        for (key, field) in [
            ("MIN_MASTERY_GAIN_PER_DAY", &mut d.mastery_min_daily),
            ("MASTERY_BANK_CONVERSION_RATE", &mut d.mastery_bank_rate),
            ("MASTERY_BANK_MAX", &mut d.mastery_bank_max),
            ("THEATER_COMMANDER_UNITS_MASTERY_GAIN_FACTOR_PER_SKILL", &mut d.mastery_hq_per_skill),
        ] {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0) {
                *field = v;
            }
        }
        if let Some(values) = m
            .get("NAVAL_MISSION_MASTERY_GAIN_FACTORS")
            .and_then(|s| s.split(',').map(|x| x.trim().parse::<f64>()).collect::<Result<Vec<_>, _>>().ok())
            && (10..=256).contains(&values.len())
            && values.iter().all(|v| v.is_finite() && *v >= 0.0)
        {
            d.naval_mission_mastery_factors = values;
        }
    }
    if let Some(m) = sections.get("NRESISTANCE") {
        let f = |key: &str| get_f(m, key).filter(|v| v.is_finite()).map(cast::f64_to_f32);
        load_values! { d, m;
            "RESISTANCE_TARGET_MODIFIER_OCCUPIED_IS_EXILE_MIN" => resistance_target_exile_min: f => |v| v;
            "RESISTANCE_TARGET_MODIFIER_OCCUPIED_IS_EXILE_MAX" => resistance_target_exile_max: f => |v| v;
            "COMPLIANCE_DECAY_PER_EXILE_LEGITIMACY" => compliance_decay_exile_legitimacy: f => |v| v;
        }
    }
}

fn load_operatives_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NOPERATIVES") {
        load_values! { d, m;
            "CRYPTO_BASE_CRYPTO_LEVEL" => crypto_base_strength: get_i => |v| cast::to_u32(v.clamp(1, u32::MAX as i64));
            "CRYPTO_CRYPTO_LEVEL_PER_CRYPTO_UPGRADE" => crypto_strength_per_level: get_i => |v| cast::to_u32(v.clamp(0, u32::MAX as i64));
            "CRYPTO_CRYPTO_ACTIVE_BONUS_DURATION" => crypto_active_days: get_i => |v| cast::to_u16(v.clamp(1, u16::MAX as i64));
        }
        if let Some(v) = get_i(m, "AGENCY_CREATION_DAYS") {
            d.agency_creation_days = cast::to_u16(v.clamp(1, u16::MAX as i64));
        }
        if let Some(v) = get_i(m, "AGENCY_UPGRADE_DAYS") {
            d.agency_upgrade_days = cast::to_u16(v.clamp(1, u16::MAX as i64));
        }
        if let Some(v) = get_i(m, "AGENCY_CREATION_FACTORIES") {
            d.agency_creation_factories = cast::to_i32(v.clamp(0, i32::MAX as i64));
        }
        if let Some(v) = get_i(m, "AGENCY_OPERATIVE_RECRUITMENT_TIME") {
            d.operative_recruitment_days = cast::to_u16(v.clamp(1, u16::MAX as i64));
        }
        // Written as a product in the file (`9*30`).
        if let Some(v) = m
            .get("OPERATIVE_CAPTURE_DURATION_IN_DAYS")
            .and_then(|s| s.split('*').map(|x| x.trim().parse::<i64>().ok()).product::<Option<i64>>())
        {
            d.operative_capture_days = cast::to_u16(v.clamp(1, u16::MAX as i64));
        }
    }
}

fn load_country_collab_and_cp_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NCOUNTRY") {
        load_values! { d, m;
            "SURRENDER_LIMIT_REDUCTION_PER_COLLABORATION" => collab_surrender_reduction: get_f => |v| cast::f64_to_f32(v);
            "COMPLIANCE_PER_COLLABORATION" => collab_compliance: get_f => |v| cast::f64_to_f32(v);
            "AIR_SUPPLY_CONVERSION_SCALE" => air_supply_scale: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "AIR_SUPPLY_DROP_EXPIRATION_HOURS" => air_supply_expiration_hours: get_f.filter(|v| v.is_finite() && *v >= 1.0 && *v <= u32::MAX as f64) => |v| cast::f64_to_u32(v);
            "BASE_COMMAND_POWER_GAIN" => command_power_daily: get_f => |v| cast::f64_to_i32((v * 100.0).round().max(0.0));
            "BASE_MAX_COMMAND_POWER" => command_power_cap: get_f => |v| cast::f64_to_i32((v * 100.0).round().max(0.0));
            "STARTING_COMMAND_POWER" => command_power_start: get_f => |v| cast::f64_to_i32((v * 100.0).round().max(0.0));
        }
    }
}

fn load_military_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NMILITARY") {
        let index = |key| get_f(m, key).filter(|v| v.is_finite() && (0.0..254.0).contains(v)).map(cast::f64_to_u8);
        load_values! { d, m;
            "RIVER_SMALL_START_INDEX" => river_small_start: index => |v| v;
            "RIVER_SMALL_STOP_INDEX" => river_small_stop: index => |v| v;
            "RIVER_LARGE_STOP_INDEX" => river_large_stop: index => |v| v;
        }
        let factor = |key| get_f(m, key).filter(|v| v.is_finite()).map(cast::f64_to_f32);
        if let Some(v) = factor("RIVER_CROSSING_PENALTY") {
            d.river_attack[0] = v;
        }
        if let Some(v) = factor("RIVER_CROSSING_PENALTY_LARGE") {
            d.river_attack[1] = v;
        }
        if let Some(v) = factor("RIVER_CROSSING_SPEED_PENALTY") {
            d.river_speed[0] = v;
        }
        if let Some(v) = factor("RIVER_CROSSING_SPEED_PENALTY_LARGE") {
            d.river_speed[1] = v;
        }
        for (key, field) in
            [("NAVAL_EQUIPMENT_BASE_COST", &mut d.naval_upgrade_base_xp), ("NAVAL_EQUIPMENT_RAMP_COST", &mut d.naval_upgrade_ramp_xp)]
        {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0 && *v <= i32::MAX as f64 / 100.0) {
                *field = cast::f64_to_i32((v * 100.0).round());
            }
        }
        load_values! { d, m;
            "NAVAL_INVASION_PLANNING_BONUS_GAIN" => naval_invasion_planning_gain: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite() && *v >= 0.0) => |v| v;
            "NAVAL_INVASION_PLANNING_BONUS_MALUS" => naval_invasion_planning_malus: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite()) => |v| v;
            "BORDER_WAR_VICTORY" => border_war_victory: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "BORDER_WAR_ATTRITION_FACTOR" => border_war_attrition: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "BORDER_WAR_WIN_DAYS_AGAINST_EMPTY_OPPONENTS" => border_war_empty_days: get_f => |v| cast::f64_to_u32(v.max(0.0));
            "HOURS_REQ_REJOIN_BORDER_WAR_FOR_INJURED_UNITS" => border_war_rejoin_hours: get_f => |v| cast::f64_to_i32(v);
            "SUPPLY_CONVOY_FACTOR" => supply_convoy_factor: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "RELIABILITY_ORG_REGAIN" => reliability_org_regain: get_f => |v| cast::f64_to_f32(v);
            "RELIABILITY_ORG_MOVING" => reliability_org_moving: get_f => |v| cast::f64_to_f32(v);
            "RELIABILITY_WEATHER" => reliability_weather: get_f => |v| cast::f64_to_f32(v);
            "ACCLIMATIZATION_SPEED_GAIN" => acclimatization_speed_gain: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "ACCLIMATIZATION_IN_COMBAT_SPEED_FACTOR" => acclimatization_in_combat_speed_factor: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "ACCLIMATIZATION_LOSS_SPEED_FACTOR" => acclimatization_loss_speed_factor: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "HOURLY_ORG_MOVEMENT_IMPACT" => hourly_org_movement_impact: get_f => |v| cast::f64_to_f32(v).min(0.0);
            "ARMOR_VS_AVERAGE" => armor_vs_average: get_f => |v| cast::f64_to_f32(v);
            "EXPERIENCE_LOSS_FACTOR" => experience_loss_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "EXPERIENCE_COMBAT_FACTOR" => experience_combat_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "BASE_CAPTURE_EQUIPMENT_RATIO" => base_capture_equipment_ratio: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "REINFORCE_CHANCE" => reinforce_chance: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "SPEED_REINFORCEMENT_BONUS" => speed_reinforcement_bonus: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "ARMY_INITIATIVE_REINFORCE_FACTOR" => army_initiative_reinforce_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "DIG_IN_FACTOR" => dig_in_factor: get_f => |v| cast::f64_to_f32(v).max(0.0);
        }
        if let Some(values) = m.get("UNIT_EXP_LEVELS").and_then(|s| s.split(',').map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().ok())
            && values.len() == 4
            && values.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v))
            && values.pairs().all(|p| p[0] < p[1])
        {
            d.unit_exp_levels.copy_from_slice(&values);
        }
        load_values! { d, m;
            "PEN_VS_AVERAGE" => pen_vs_average: get_f => |v| cast::f64_to_f32(v);
        }
        for (key, value) in [
            ("EQUIPMENT_MODULE_ADD_XP_COST", &mut d.module_add_xp),
            ("EQUIPMENT_MODULE_REPLACE_XP_COST", &mut d.module_replace_xp),
            ("EQUIPMENT_MODULE_CONVERT_XP_COST", &mut d.module_convert_xp),
            ("EQUIPMENT_MODULE_REMOVE_XP_COST", &mut d.module_remove_xp),
        ] {
            if let Some(v) = get_f(m, key) {
                *value = cast::f64_to_i32((v.max(0.0) * 100.0).round().min(i32::MAX as f64));
            }
        }
        load_values! { d, m;
            "BASE_DIVISION_BRIGADE_GROUP_COST" => division_group_cost_xp: get_i => |v| cast::to_i32(v.clamp(0, i32::MAX as i64));
            "BASE_DIVISION_BRIGADE_CHANGE_COST" => division_change_cost_xp: get_i => |v| cast::to_i32(v.clamp(0, i32::MAX as i64));
            "BASE_DIVISION_SUPPORT_SLOT_COST" => division_support_cost_xp: get_i => |v| cast::to_i32(v.clamp(0, i32::MAX as i64));
            "FIELD_EXPERIENCE_SCALE" => field_experience_scale: get_f => |v| cast::f64_to_f32(v.max(0.0));
        }
        let f = |key: &str| get_f(m, key).map(cast::f64_to_f32).filter(|v| v.is_finite()).map(|v| v.max(0.0));
        load_values! { d, m;
            "LEND_LEASE_FIELD_EXPERIENCE_SCALE" => lend_lease_field_experience_scale: f => |v| v;
            "PARACHUTE_FAILED_EQUIPMENT_DIV" => parachute_failed_equipment_div: f.filter(|v| *v >= 1e-6) => |v| v;
            "PARACHUTE_FAILED_MANPOWER_DIV" => parachute_failed_manpower_div: f.filter(|v| *v >= 1e-6) => |v| v;
            "PARACHUTE_FAILED_STRENGTH_DIV" => parachute_failed_strength_div: f.filter(|v| *v >= 1e-6) => |v| v;
            "PARACHUTE_DISRUPTED_EQUIPMENT_DIV" => parachute_disrupted_equipment_div: f.filter(|v| *v >= 1e-6) => |v| v;
            "PARACHUTE_DISRUPTED_MANPOWER_DIV" => parachute_disrupted_manpower_div: f.filter(|v| *v >= 1e-6) => |v| v;
            "PARACHUTE_DISRUPTED_STRENGTH_DIV" => parachute_disrupted_strength_div: f.filter(|v| *v >= 1e-6) => |v| v;
            "PARACHUTE_PENALTY_RANDOMNESS" => parachute_penalty_randomness: f => |v| v;
            "PARACHUTE_DISRUPTED_AA_PENALTY" => parachute_disrupted_aa_penalty: f => |v| v;
            "FIELD_EXPERIENCE_MAX_PER_DAY" => field_experience_max_per_day: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "TRAINING_MAX_DAILY_COUNTRY_EXP" => training_max_daily_country_exp: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "TRAINING_MIN_STRENGTH" => training_min_strength: get_f => |v| cast::f64_to_f32(v.clamp(0.0, 1.0));
            "TRAINING_ORG" => training_org: get_f => |v| cast::f64_to_f32(v.clamp(0.0, 1.0));
            "OUT_OF_FUEL_TRAINING_XP_GAIN_MULT" => out_of_fuel_training_xp_mult: get_f => |v| cast::f64_to_f32(v.clamp(0.0, 1.0));
            "CORPS_COMMANDER_DIVISIONS_CAP" => corps_commander_divisions_cap: get_i => |v| cast::to_i32(v.clamp(i32::MIN as i64, i32::MAX as i64));
            "FIELD_MARSHAL_DIVISIONS_CAP" => field_marshal_divisions_cap: get_i => |v| cast::to_i32(v.clamp(i32::MIN as i64, i32::MAX as i64));
            "FIELD_MARSHAL_ARMIES_CAP" => field_marshal_armies_cap: get_i => |v| cast::to_i32(v.clamp(i32::MIN as i64, i32::MAX as i64));
            "FIELD_MARSHAL_ARMY_BONUS_RATIO" => field_marshal_army_bonus_ratio: get_f => |v| cast::f64_to_f32(v.max(0.0));
        }
        // Supply
        load_values! { d, m;
            "SUPPLY_NODE_STRENGTH" => supply_capital: get_i => |v| cast::wrap_i64_to_i32(v);
            "SUPPLY_HUB_STRENGTH" => supply_hub: get_i => |v| cast::wrap_i64_to_i32(v);
            "SUPPLY_RAIL_STRENGTH" => supply_rail: get_i => |v| cast::wrap_i64_to_i32(v);
        }
        // Combat
        load_values! { d, m;
            "LAND_FORT_ATTACK" => land_fort_attack_penalty: pct_to_i => |v| -v;
            "LAND_COMBAT_FORT_DAMAGE_CHANCE" => land_combat_fort_damage_chance: get_f => |v| cast::f64_to_f32(v.clamp(0.0, 100.0));
            "COASTAL_FORT_ATTACK" => coastal_fort_attack_penalty: pct_to_i => |v| -v;
        }
        // Land battles.
        let f = |key: &str| get_f(m, key).map(cast::f64_to_f32);
        load_values! { d, m;
            "ENEMY_AIR_SUPERIORITY_IMPACT" => air_superiority_impact: f => |v| v * crate::defines::AIR_INFLUENCE_FACTOR;
            "ENEMY_AIR_SUPERIORITY_DEFENSE" => air_superiority_defense: f => |v| v;
            "ENEMY_AIR_SUPERIORITY_DEFENSE_STEEPNESS" => air_superiority_defense_steepness: f => |v| v;
            "ENEMY_AIR_SUPERIORITY_SPEED_IMPACT" => air_superiority_speed_impact: f => |v| v * crate::defines::AIR_INFLUENCE_FACTOR;
            "BASE_CHANCE_TO_AVOID_HIT" => avoid_hit_chance: f => |v| v;
            "CHANCE_TO_AVOID_HIT_AT_NO_DEF" => avoid_hit_chance_no_def: f => |v| v;
            "LAND_COMBAT_STR_DICE_SIZE" => str_dice: f => |v| v;
            "LAND_COMBAT_ORG_DICE_SIZE" => org_dice: f => |v| v;
            "LAND_COMBAT_STR_ARMOR_ON_SOFT_DICE_SIZE" => str_armor_dice: f => |v| v;
            "LAND_COMBAT_ORG_ARMOR_ON_SOFT_DICE_SIZE" => org_armor_dice: f => |v| v;
            "LAND_COMBAT_STR_DAMAGE_MODIFIER" => str_damage_modifier: f => |v| v;
            "LAND_COMBAT_ORG_DAMAGE_MODIFIER" => org_damage_modifier: f => |v| v;
            "LAND_COMBAT_STR_ARMOR_DEFLECTION_FACTOR" => str_armor_deflection: f => |v| v;
            "LAND_COMBAT_ORG_ARMOR_DEFLECTION_FACTOR" => org_armor_deflection: f => |v| v;
        }
        d.land_piercing = LandPiercingRules::from_section(m)?;
        load_values! { d, m;
            "COMBAT_OVER_WIDTH_PENALTY" => over_width_penalty: f => |v| v.abs();
            "COMBAT_OVER_WIDTH_PENALTY_MAX" => over_width_penalty_max: f => |v| v.abs();
            "COMBAT_STACKING_START" => stacking_start: get_i => |v| aoww_types::cast::to_u32(v.max(0));
            "COMBAT_STACKING_EXTRA" => stacking_extra: get_i => |v| aoww_types::cast::to_u32(v.max(0));
            "COMBAT_STACKING_PENALTY" => stacking_penalty: f => |v| v.abs();
            "COMBAT_SUPPLY_LACK_ATTACKER_ATTACK" => combat_supply_lack_attacker_attack: f => |v| v;
            "COMBAT_SUPPLY_LACK_ATTACKER_DEFEND" => combat_supply_lack_attacker_defend: f => |v| v;
            "COMBAT_SUPPLY_LACK_DEFENDER_ATTACK" => combat_supply_lack_defender_attack: f => |v| v;
            "COMBAT_SUPPLY_LACK_DEFENDER_DEFEND" => combat_supply_lack_defender_defend: f => |v| v;
            "OUT_OF_SUPPLY_ATTRITION" => out_of_supply_attrition: f => |v| v;
            "EQUIPMENT_UPGRADE_CHUNK_MAX_SIZE" => equipment_upgrade_chunk: get_i => |v| cast::to_u32(v.max(0).min(u32::MAX as i64));
            "ATTRITION_EQUIPMENT_LOSS_CHANCE" => attrition_equipment_loss_chance: f => |v| v;
            "TRAINING_ATTRITION" => training_attrition: f => |v| v.max(0.0);
            "SPECIAL_FORCES_CAP_BASE" => special_forces_cap_base: f => |v| v.max(0.0);
            "SPECIAL_FORCES_CAP_MIN" => special_forces_cap_min: f => |v| v.max(0.0);
            "PARACHUTE_COMPLETE_ORG" => parachute_complete_org: f => |v| v.clamp(0.0, 1.0);
            "PARACHUTE_ORG_REGAIN_PENALTY_DURATION" => parachute_regain_hours: f => |v| cast::f64_to_u32(f64::from(v.max(0.0)));
            "PARACHUTE_ORG_REGAIN_PENALTY_MULT" => parachute_regain_mult: f => |v| v.clamp(-1.0, 0.0);
            "PARADROP_PENALTY" => paradrop_penalty: f => |v| v.clamp(-1.0, 0.0);
            "PARADROP_HOURS" => paradrop_hours: f => |v| cast::f64_to_u32(f64::from(v.max(0.0)));
            "SUPPLY_ORG_MAX_CAP" => supply_org_max_cap: f => |v| v;
            "OUT_OF_SUPPLY_MORALE" => out_of_supply_morale: f => |v| v;
            "SUPPLY_GRACE" => supply_grace: get_i => |v| cast::wrap_i64_to_u16(v);
            "PLANNING_GAIN" => planning_gain: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "PLANNING_DECAY" => planning_decay: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "PLAYER_ORDER_PLANNING_DECAY" => player_order_planning_decay: get_f => |v| cast::f64_to_f32(v.max(0.0));
            "PLANNING_MAX" => planning_max: get_f => |v| cast::f64_to_f32(v.max(0.0));
        }
        // Not read: REINFORCE_CHANCE is a daily probability and
        // ORG_REGAIN a different scale from `reinforce_per_day` /
        // `org_regain_supplied`.
        // Fuel
        if let Some(v) = get_f(m, "TANK_FUEL_CONSUMPTION_MULT") {
            d.fuel_armor_war = cast::f64_to_i32(v * 100.0);
        }
    }
    Ok(())
}

fn load_supply_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NSUPPLY") {
        let days = |key| get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0).map(cast::f64_to_f32);
        load_values! { d, m;
            "RAILWAY_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED" => reinforce_rail_days: days => |v| v;
            "TRUCK_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED" => reinforce_truck_days: days => |v| v;
            "NAVAL_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED" => reinforce_naval_days: days => |v| v;
            "SUPPLY_PATH_MAX_DISTANCE" => reinforce_max_days: days.filter(|v| *v > 0.0) => |v| v;
        }
        let f = |key: &str| get_f(m, key).map(cast::f64_to_f32);
        load_values! { d, m;
            "RAILWAY_BASE_FLOW" => railway_base_flow: f => |v| v;
            "RAILWAY_FLOW_PER_LEVEL" => railway_flow_per_level: f => |v| v;
            "RAILWAY_FLOW_PENALTY_PER_DAMAGED" => railway_flow_penalty_per_damaged: f => |v| v.max(0.0);
            "MAX_RAILWAY_LEVEL" => max_railway_level: get_i => |v| cast::to_u8(v.clamp(1, 255));
            "RAILWAY_MIN_FLOW" => railway_min_flow: f => |v| v;
            "RAILWAY_CONVERSION_COOLDOWN" => railway_conversion_cooldown: get_i => |v| cast::to_u16(v.clamp(0, u16::MAX as i64));
            "RAILWAY_CONVERSION_COOLDOWN_CORE" => railway_conversion_cooldown_core: get_i => |v| cast::to_u16(v.clamp(0, u16::MAX as i64));
            "RAILWAY_CONVERSION_COOLDOWN_CIVILWAR" => railway_conversion_cooldown_civilwar: get_i => |v| cast::to_u16(v.clamp(0, u16::MAX as i64));
            "DEFAULT_STARTING_TRAIN_RATIO" => default_starting_train_ratio: f => |v| v.max(0.0);
            "SUPPLY_POINTS_PER_TRAIN" => supply_points_per_train: f => |v| v.max(0.01);
            "NUM_RAILWAYS_TRAIN_FACTOR" => num_railways_train_factor: f => |v| v.max(0.0);
            "MIN_TRAIN_SUPPLY_FACTOR" => min_train_supply_factor: f => |v| v.clamp(0.0, 1.0);
            "MIN_TRAIN_REQUIREMENT" => min_train_requirement: f => |v| v.max(0.0);
            "SUPPLY_DISRUPTION_DAILY_RECOVERY" => supply_disruption_daily_recovery: f => |v| v.max(0.0);
            "CAPITAL_SUPPLY_BASE" => capital_supply_base: f => |v| v;
            "CAPITAL_SUPPLY_CIVILIAN_FACTORIES" => capital_supply_civilian_factories: f => |v| v;
            "CAPITAL_SUPPLY_MILITARY_FACTORIES" => capital_supply_military_factories: f => |v| v;
            "CAPITAL_SUPPLY_DOCKYARDS" => capital_supply_dockyards: f => |v| v;
            "CAPITAL_INITIAL_SUPPLY_FLOW" => capital_initial_supply_flow: f => |v| v;
            "CAPITAL_STARTING_PENALTY_PER_PROVINCE" => capital_starting_penalty_per_province: f => |v| v;
            "CAPITAL_ADDED_PENALTY_PER_PROVINCE" => capital_added_penalty_per_province: f => |v| v;
            "NODE_INITIAL_SUPPLY_FLOW" => node_initial_supply_flow: f => |v| v;
            "NODE_STARTING_PENALTY_PER_PROVINCE" => node_starting_penalty_per_province: f => |v| v;
            "NODE_ADDED_PENALTY_PER_PROVINCE" => node_added_penalty_per_province: f => |v| v;
            "NODE_FLOW_BONUS_PER_RAIL_LEVEL" => node_flow_bonus_per_rail_level: f => |v| v;
            "SUPPLY_HUB_FULL_MOTORIZATION_BONUS" => supply_hub_full_motorization_bonus: f => |v| v.max(0.0);
            "SUPPLY_HUB_FULL_MOTORIZATION_TRUCK_COST" => supply_hub_full_motorization_truck_cost: f => |v| v.max(0.0);
            "SUPPLY_HUB_MOTORIZATION_MARGINAL_EFFECT_DECAY" => supply_hub_motorization_marginal_effect_decay: f => |v| v.max(0.0);
            "NAVAL_BASE_INITIAL_SUPPLY_FLOW" => naval_base_initial_supply_flow: f => |v| v;
            "NAVAL_BASE_STARTING_PENALTY_PER_PROVINCE" => naval_base_starting_penalty_per_province: f => |v| v;
            "NAVAL_BASE_ADDED_PENALTY_PER_PROVINCE" => naval_base_added_penalty_per_province: f => |v| v;
            "NAVAL_BASE_FLOW" => naval_base_flow: f => |v| v;
            "NAVAL_FLOW_PER_LEVEL" => naval_flow_per_level: f => |v| v;
            "SUPPLY_FLOW_DROP_REDUCTION_AT_MAX_INFRA" => supply_flow_drop_reduction_at_max_infra: f => |v| v;
            "SUPPLY_FLOW_PENALTY_CROSSING_RIVERS" => supply_flow_penalty_crossing_rivers: f => |v| v;
            "INFRA_TO_SUPPLY" => infra_to_supply: f => |v| v;
            "VP_TO_SUPPLY_BASE" => vp_to_supply_base: f => |v| v;
            "VP_TO_SUPPLY_BONUS_CONVERSION" => vp_to_supply_bonus_conversion: f => |v| v;
            "SUPPLY_BASE_MULT" => supply_base_mult: f => |v| v;
            "ARMY_SUPPLY_RATIO_SPEED_GAIN_PER_HOUR" => army_supply_ratio_speed_gain_per_hour: f => |v| v;
            "ARMY_MAX_SUPPLY_RATIO_GAIN_PER_HOUR" => army_max_supply_ratio_gain_per_hour: f => |v| v;
            "SUPPLY_THRESHOLD_FOR_ARMY_ATTRITION" => supply_threshold_for_army_attrition: f => |v| v;
        }
    }
}

fn load_mio_and_tech_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NINDUSTRIALORGANISATION") {
        load_values! { d, m;
            "ENABLE_TASK_CAPACITY" => mio_enable_task_capacity: raw.and_then(|v| v.parse::<bool>().ok()) => |v| v;
            "DEFAULT_INITIAL_TASK_CAPACITY" => mio_initial_task_capacity: get_f.filter(|v| v.is_finite() && *v >= 0.0 && *v <= i32::MAX as f64) => |v| cast::f64_to_i32(v);
            "DEFAULT_INITIAL_POLICY_ATTACH_COST" => mio_policy_attach_cost: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite() && *v >= 0.0) => |v| v;
            "DEFAULT_INITIAL_ATTACH_POLICY_COOLDOWN" => mio_policy_cooldown: get_f.filter(|v| v.is_finite() && *v >= 0.0 && *v <= u32::MAX as f64) => |v| cast::f64_to_u32(v);
        }
        let f = |k: &str| get_f(m, k).filter(|v| v.is_finite() && *v >= 0.0).map(cast::f64_to_f32);
        load_values! { d, m;
            "FUNDS_FOR_SIZE_UP" => mio_funds_for_size_up: f => |v| v.max(1.0);
            "FUNDS_FOR_SIZE_UP_LEVEL_FACTOR" => mio_size_up_level_factor: f => |v| v;
            "FUNDS_FOR_SIZE_UP_LEVEL_POW" => mio_size_up_level_pow: f => |v| v.min(10.0);
            "UNLOCKED_TRAITS_PER_SIZE_UP" => mio_traits_per_size_up: get_i => |v| cast::to_u16(v.clamp(0, 100));
            "FUNDS_FROM_MANUFACTURER_PER_IC_PER_DAY" => mio_funds_per_ic: f => |v| v;
            "MAX_FUNDS_FROM_MANUFACTURER_PER_DAY" => mio_max_funds_per_day: f => |v| v;
            "DESIGN_TEAM_RESEARCH_BONUS" => mio_design_team_research_bonus: f => |v| v;
            "ASSIGN_DESIGN_TEAM_PP_COST_PER_DAY" => mio_design_team_pp_per_day: f => |v| v;
            "ASSIGN_INDUSTRIAL_MANUFACTURER_PP_COST_PER_DAY" => mio_manufacturer_pp_per_day: f => |v| v;
            "FUNDS_FOR_RESEARCH_COMPLETION_PER_RESEARCH_COST" => mio_funds_per_research_cost: f => |v| v;
            "DESIGN_TEAM_CHANGE_XP_COST" => mio_design_team_change_xp_cost: f => |v| v;
            "FUNDS_FOR_CREATING_EQUIPMENT_VARIANT" => mio_variant_funds: f => |v| v;
        }
    }
    if let Some(m) = sections.get("NTECHNOLOGY") {
        load_values! { d, m;
            "MAX_TECH_SHARING_BONUS" => max_tech_sharing_bonus: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v).max(0.0);
            "LICENSE_PRODUCTION_TECH_BONUS" => license_research_bonus: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v).max(0.0);
        }
    }
}
