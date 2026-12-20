use super::*;

pub(super) fn load_air_recon_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NMILITARY")
        && let Some(raw) = m.get("SPOTTING_QUALITY_NAVAL_RECON_DROP_HOURS")
    {
        let hours: u32 = raw.parse().need("integer naval reconnaissance drop hours")?;
        ensure!(hours > 0, "naval reconnaissance drop hours must be positive");
        d.air_recon.naval_spot_drop_hours = hours;
    }
    if let Some(m) = sections.get("NNAVY") {
        if let Some(raw) = m.get("AIR_SPOTTER_NORMALIZED_AIRWING_SIZE") {
            let n: f64 = raw.parse().need("numeric naval aircraft normalization")?;
            ensure!(n.is_finite() && n > 0.0, "invalid naval aircraft normalization");
            d.air_recon.naval_normalized_airwing_size = n;
        }
        if let Some(raw) = m.get("AIR_MISSION_SPOTTING_FACTORS") {
            let v: Vec<f64> =
                raw.split(',').map(str::parse).collect::<Result<_, _>>().need("numeric naval air mission spotting factors")?;
            ensure!(v.len() >= 16 && v.iter().all(|n| n.is_finite() && *n >= 0.0), "invalid naval air mission spotting factors");
            if let Some(&[land, sea]) = v.get(14..16) {
                d.air_recon.naval_mission_spotting = [land, sea];
            }
        }
    }
    if let Some(m) = sections.get("NINTEL") {
        let r = &mut d.air_recon;
        for (key, field) in [
            ("DYNAMIC_INTEL_SOURCE_AIR_RECON_FLAT_DECAY", &mut r.flat_decay),
            ("DYNAMIC_INTEL_SOURCE_AIR_RECON_MULT_DECAY", &mut r.mult_decay),
            ("DYNAMIC_INTEL_SOURCE_AIR_RECON_AGGREGAT_LOG_FACTOR", &mut r.log_factor),
            ("DYNAMIC_INTEL_SOURCE_AIR_RECON_AGGREGAT_DIVISOR", &mut r.divisor),
            ("RECON_PLANE_INTEL_BASE", &mut r.intel_base),
            ("LAND_SPOT_DECAY", &mut r.land_spot_decay),
            ("NAVAL_SPOT_DECAY", &mut r.naval_spot_decay),
        ] {
            if let Some(raw) = m.get(key) {
                let value: f64 = raw.parse().need("numeric reconnaissance define")?;
                ensure!(value.is_finite() && value >= 0.0, "invalid reconnaissance define {key}");
                *field = value;
            }
        }
        for (key, field) in [
            ("DYNAMIC_INTEL_SOURCE_AIR_RECON_MAXIMUMS", &mut r.maximums),
            ("DYNAMIC_INTEL_SOURCE_AIR_RECON_ABSOLUTE_MAXIMUMS", &mut r.absolute_maximums),
            ("RECON_PLANE_LAND_DISTRIBUTION", &mut r.land_distribution),
            ("RECON_PLANE_SEA_DISTRIBUTION", &mut r.sea_distribution),
        ] {
            if let Some(raw) = m.get(key) {
                let values: Vec<f64> =
                    raw.split(',').map(str::parse).collect::<Result<_, _>>().need("numeric reconnaissance distribution")?;
                ensure!(values.len() == 4 && values.iter().all(|v| v.is_finite() && *v >= 0.0), "invalid reconnaissance array {key}");
                field.copy_from_slice(&values);
            }
        }
        ensure!(
            r.divisor > 0.0
                && r.mult_decay <= 1.0
                && r.land_spot_decay <= 1.0
                && r.naval_spot_decay <= 1.0
                && r.maximums.iter().zip(r.absolute_maximums).all(|(m, a)| *m <= a && a <= 100.0),
            "invalid reconnaissance limits"
        );
    }
    Ok(())
}

pub(super) fn load_air_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NAIR") {
        for (key, field) in
            [("MISSILE_LAUNCHER_CAPACITY", &mut d.missile_launcher_capacity), ("MISSILE_LAUNCHER_SLOTS", &mut d.missile_launcher_slots)]
        {
            if let Some(raw) = m.get(key) {
                let value: u32 = raw.parse().need("positive integer missile launcher define")?;
                ensure!(value > 0, "invalid missile launcher define {key}");
                *field = value;
            }
        }
        for (key, field) in [
            ("RECON_LAND_SPOT_CHANCE", &mut d.air_recon.land_spot_chance),
            ("NAVAL_RECON_DETECTION_BALANCE_FACTOR", &mut d.air_recon.naval_detection_balance),
        ] {
            if let Some(raw) = m.get(key) {
                let value: f64 = raw.parse().need("numeric reconnaissance detection")?;
                ensure!(value.is_finite() && (0.0..=1.0).contains(&value), "invalid reconnaissance detection {key}");
                *field = value;
            }
        }
        for (key, field) in [
            ("AIR_WING_XP_MAX", &mut d.air_wing_xp_max),
            ("AIR_WING_XP_TRAINING_MAX", &mut d.air_wing_training_max),
            ("AIR_WING_XP_LOSS_WHEN_KILLED", &mut d.air_wing_xp_killed),
            ("AIR_WING_XP_LOSS_REDUCTION_OVER_FRIENDLY_TERRITORY_FACTOR", &mut d.air_wing_xp_friendly_reduction),
            ("AIR_WING_XP_AIR_VS_AIR_COMBAT_GAIN", &mut d.air_wing_xp_combat),
            ("AIR_WING_XP_GROUND_MISSION_COMPLETED_GAIN", &mut d.air_wing_xp_ground),
            ("AIR_WING_XP_RECON_MISSION_COMPLETED_GAIN", &mut d.air_wing_xp_recon),
        ] {
            if let Some(value) = m.get(key) {
                let v: f32 = value.parse().need("numeric air-wing XP limit")?;
                ensure!(v.is_finite() && v >= 0.0 && (key != "AIR_WING_XP_MAX" || v > 0.0), "invalid air-wing XP limit {key}");
                *field = v;
            }
        }
        if let Some(raw) = m.get("AIR_WING_XP_LEVELS") {
            let values: Vec<f32> = raw.split(',').map(str::parse).collect::<Result<_, _>>().need("numeric air-wing XP levels")?;
            ensure!(values.len() == 4, "air-wing XP levels must have four entries");
            ensure!(values.iter().all(|v| v.is_finite() && *v >= 0.0) && values.pairs().all(|v| v[0] < v[1]), "invalid air-wing XP levels");
            d.air_wing_xp_levels.copy_from_slice(&values);
        }
        ensure!(
            d.air_wing_training_max <= d.air_wing_xp_max && d.air_wing_xp_levels[3] <= d.air_wing_xp_max,
            "air-wing XP thresholds exceed maximum"
        );
        ensure!(d.air_wing_xp_friendly_reduction <= 1.0, "air-wing friendly XP loss reduction exceeds one");
        for (key, slot) in [
            ("NAVAL_STRIKE_TARGETTING_TO_AMOUNT", &mut d.port_strike_targetting),
            ("NAVAL_STRIKE_DAMAGE_TO_STR", &mut d.port_strike_damage_to_str),
            ("NAVAL_STRIKE_BASE_STR_TO_PLANES_RATIO", &mut d.port_strike_planes_ratio),
            ("AIR_WING_COUNTRY_XP_FROM_TRAINING_FACTOR", &mut d.air_training_country_xp),
            ("AIR_WING_XP_TRAINING_MISSION_GAIN_DAILY", &mut d.air_training_wing_xp),
            ("AIR_WING_XP_TRAINING_MISSION_ACCIDENT_FACTOR", &mut d.air_training_accidents),
        ] {
            if let Some(value) = m.get(key) {
                let v: f32 = value.parse().need("numeric air mission coefficient")?;
                ensure!(v.is_finite() && v >= 0.0, "invalid air mission coefficient {key}");
                *slot = v;
            }
        }
        if let Some(v) = get_f(m, "THRUST_WEIGHT_AGILITY_FACTOR").filter(|v| v.is_finite() && *v >= 0.0) {
            d.aircraft_thrust_weight_agility_factor = v;
        }
        if let Some(v) = m.get("USE_SINGLE_NAVAL_ARMAMENT_CATEGORY").and_then(|s| match s.trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }) {
            d.aircraft_single_naval_armament_category = v;
        }
        for (key, field) in [
            ("DETECT_CHANCE_FROM_OCCUPATION", &mut d.air_detect_occupation),
            ("DETECT_CHANCE_FROM_RADARS", &mut d.air_detect_radar),
            ("DETECT_CHANCE_FROM_AIRCRAFTS", &mut d.air_detect_aircrafts),
            ("DETECT_EFFICIENCY_BASE", &mut d.air_detect_efficiency_base),
            ("DETECT_EFFICIENCY_FROM_RADAR", &mut d.air_detect_efficiency_radar),
            ("DETECT_EFFICIENCY_RANDOM_FACTOR", &mut d.air_detect_efficiency_random),
            ("ANTI_AIR_PLANE_DAMAGE_FACTOR", &mut d.air_aa_plane_damage_factor),
            ("ANTI_AIR_PLANE_DAMAGE_CHANCE", &mut d.air_aa_plane_damage_chance),
        ] {
            if let Some(v) = get_f(m, key).map(cast::f64_to_f32).filter(|v| v.is_finite() && *v >= 0.0) {
                *field = v;
            }
        }
        load_values! { d, m;
            "DETECT_CHANCE_FROM_AIRCRAFTS_EFFECTIVE_COUNT" => air_detect_effective_count: get_i.filter(|v| *v > 0 && *v <= u32::MAX as i64) => |v| cast::to_u32(v);
            "DETECT_CHANCE_FROM_NIGHT" => air_detect_night: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite() && *v <= 0.0) => |v| v;
            "NO_SEARCH_MISSION_DETECT_FACTOR" => air_detect_no_search: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite() && (-1.0..=0.0).contains(v)) => |v| v;
            "AA_INDUSTRY_AIR_DAMAGE_FACTOR" => air_aa_bombing_damage_factor: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite() && *v <= 0.0) => |v| v;
            "MISSION_COMMAND_POWER_COSTS" => air_mission_command_power_costs: get_mission_costs => |v| v;
            "MISSION_FUEL_COSTS" => air_mission_fuel_costs: get_mission_costs => |v| v;
        }
        let transport_value = |key: &str| get_f(m, key).map(cast::f64_to_f32).filter(|v| v.is_finite() && *v >= 0.0);
        load_values! { d, m;
            "FUEL_COST_MULT" => air_fuel_cost_mult: transport_value => |v| v;
            "PARADROP_EXPERIENCE_SCALE" => air_paradrop_experience_scale: transport_value => |v| v;
            "SUPPLY_PRIO_FACTOR" => air_supply_priority_factor: transport_value => |v| v;
            "LEND_LEASED_EQUIPMENT_EXPERIENCE_GAIN" => lend_lease_air_experience_scale: get_f.filter(|v| v.is_finite() && *v >= 0.0 && *v <= f32::MAX as f64) => |v| cast::f64_to_f32(v);
            "FIELD_EXPERIENCE_SCALE" => air_field_experience_scale: get_f.filter(|v| v.is_finite() && *v >= 0.0 && *v <= f32::MAX as f64) => |v| cast::f64_to_f32(v);
            "FIELD_EXPERIENCE_FACTOR" => air_field_experience_factor: get_f.filter(|v| v.is_finite() && *v >= 0.0 && *v <= f32::MAX as f64) => |v| cast::f64_to_f32(v);
            "FIELD_EXPERIENCE_MAX_PER_DAY" => air_field_experience_max_per_day: get_f.filter(|v|v.is_finite()&&*v>=0.0&&*v<=f32::MAX as f64) => |v| cast::f64_to_f32(v);
        }
        let nonnegative = |key: &str| get_f(m, key).map(cast::f64_to_f32).filter(|v| v.is_finite()).map(|v| v.max(0.0));
        load_values! { d, m;
            "INTERCEPTION_DISTANCE_SCALE" => air_interception_distance_scale: nonnegative.filter(|v| *v >= 1e-6) => |v| v;
            "INTERCEPTION_DAMAGE_SCALE" => air_interception_damage_scale: nonnegative => |v| v;
            "DISRUPTION_FACTOR" => air_disruption_factor: nonnegative => |v| v;
        }
        for (key, field) in [
            ("DISRUPTION_FACTOR_CARRIER", &mut d.air_disruption_factor_carrier),
            ("DISRUPTION_SPEED_FACTOR", &mut d.air_disruption_speed_factor),
            ("DISRUPTION_AGILITY_FACTOR", &mut d.air_disruption_agility_factor),
            ("DISRUPTION_ATTACK_FACTOR", &mut d.air_disruption_attack_factor),
            ("DISRUPTION_DETECTION_FACTOR", &mut d.air_disruption_detection_factor),
            ("DISRUPTION_DEFENCE_DEFENCE_FACTOR", &mut d.air_disruption_defence_defence_factor),
            ("DISRUPTION_DEFENCE_SPEED_FACTOR", &mut d.air_disruption_defence_speed_factor),
            ("DISRUPTION_DEFENCE_ATTACK_FACTOR", &mut d.air_disruption_defence_attack_factor),
            ("ESCORT_SPEED_FACTOR", &mut d.air_escort_speed_factor),
            ("ESCORT_AGILITY_FACTOR", &mut d.air_escort_agility_factor),
            ("ESCORT_ATTACK_FACTOR", &mut d.air_escort_attack_factor),
        ] {
            if let Some(value) = nonnegative(key) {
                *field = value;
            }
        }
        for (key, field) in [
            ("AIR_COMBAT_FINAL_DAMAGE_SCALE", &mut d.air_combat_final_damage_scale),
            ("AIR_COMBAT_FINAL_DAMAGE_PLANES", &mut d.air_combat_final_damage_planes),
            ("AIR_COMBAT_FINAL_DAMAGE_PLANES_FACTOR", &mut d.air_combat_final_damage_planes_factor),
        ] {
            if let Some(raw) = m.get(key) {
                *field = raw
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .ok_or_else(|| DefinesError::from_args(format_args!("invalid NAir.{key}")))?;
            }
        }
        let accident = |key: &str| get_f(m, key).map(cast::f64_to_f32).filter(|v| v.is_finite()).map(|v| v.max(0.0));
        load_values! { d, m;
            "ACCIDENT_CHANCE_BASE" => air_accident_chance_base: accident => |v| v;
            "ACCIDENT_CHANCE_BALANCE_MULT" => air_accident_balance: accident => |v| v;
            "ACCIDENT_CHANCE_RELIABILITY_MULT" => air_accident_reliability: accident => |v| v;
            "ACCIDENT_EFFECT_MULT" => air_accident_effect: accident => |v| v;
        }
        if let Some(raw) = m.get("ACCIDENT_CHANCE_CARRIER_MULT") {
            d.carrier_accident_mult = raw
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid NAir.ACCIDENT_CHANCE_CARRIER_MULT")))?;
        }
        for (key, target) in [
            ("CARRIER_SIZE_STAT_INCREMENT", &mut d.carrier_size_increment),
            ("SUBMARINE_CARRIER_SIZE_STAT_INCREMENT", &mut d.submarine_carrier_size_increment),
        ] {
            if let Some(raw) = m.get(key) {
                *target = raw.parse::<i32>().map(|v| v.max(1)).map_err(|_| DefinesError::from_args(format_args!("invalid NAir.{key}")))?;
            }
        }
        if let Some(raw) = m.get("REINFORCEMENT_DISABLING_DURATION_IN_LAND_CARRIER_TRANSFER") {
            d.carrier_transfer_reinforce_hours =
                raw.parse::<u32>().map_err(|_| DefinesError::from_args(format_args!("invalid NAir carrier transfer duration")))?;
        }
        load_values! { d, m;
            "ACE_EARN_CHANCE_BASE" => ace_earn_chance_base: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "ACE_EARN_CHANCE_PLANES_MULT" => ace_earn_chance_planes: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "ACE_DEATH_CHANCE_BASE" => ace_death_chance_base: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "ACE_DEATH_CHANCE_PLANES_MULT" => ace_death_chance_planes: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "ACE_DEATH_BY_OTHER_ACE_CHANCE" => ace_death_by_other_ace: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "ACE_WING_SIZE" => ace_wing_size: get_f => |v| cast::f64_to_f32(v).max(1.0);
        }
        if let Some(raw) = m.get("AIR_WING_MAX_SIZE") {
            d.air_wing_max_size = cast::f64_to_u32(
                raw.parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.0 && v.fract() == 0.0 && *v <= u32::MAX as f64)
                    .need("invalid NAir AIR_WING_MAX_SIZE")?,
            );
        }
        load_values! { d, m;
            "ACE_WING_SIZE_MAX_BONUS" => ace_wing_size_max_bonus: get_f => |v| cast::f64_to_f32(v).max(0.0);
        }
        let f = |key: &str| get_f(m, key).map(cast::f64_to_f32);
        load_values! { d, m;
            "MISSION_EFFICIENCY_MULT_AT_LACK_OF_FUEL" => mission_efficiency_at_lack_of_fuel: f => |v| v;
            "CAS_NIGHT_ATTACK_FACTOR" => air_cas_night_factor: f => |v| v.clamp(0.0, 1.0);
            "AIR_INVASION_PREPARE_DAYS" => air_invasion_prepare_days: f => |v| cast::f64_to_u32(f64::from(v.max(0.0)));
            "AIR_INVASION_PLAN_CAP" => air_invasion_plan_cap: f => |v| cast::f64_to_u32(f64::from(v.max(0.0)));
            "BASE_AIR_INVASION_DIVISION_CAP" => air_invasion_division_cap: f => |v| cast::f64_to_u32(f64::from(v.max(0.0)));
            "MIN_PLANE_COUNT_PARADROP" => paradrop_min_planes: f => |v| cast::f64_to_u32(f64::from(v.max(1.0)));
            "PARADROP_AIR_SUPERIORITY_RATIO" => paradrop_air_superiority_ratio: f => |v| v.clamp(0.0, 1.0);
            "BASE_UNIT_WEIGHT_IN_TRANSPORT_PLANES" => paradrop_plane_weight: f => |v| v.max(1.0);
            "EFFICIENCY_REGION_CHANGE_PENALTY_FACTOR" => efficiency_region_change_penalty: f => |v| v.clamp(0.0, 1.0);
        }
        // A type without its own key falls back to the DEFAULT gain, in the file's order.
        if let Some(v) = f("EFFICIENCY_REGION_CHANGE_DAILY_GAIN_DEFAULT") {
            d.efficiency_gain_default = v.max(0.0);
            d.efficiency_gain_fighter = d.efficiency_gain_default;
            d.efficiency_gain_cas = d.efficiency_gain_default;
            d.efficiency_gain_naval_bomber = d.efficiency_gain_default;
            d.efficiency_gain_tactical_bomber = d.efficiency_gain_default;
            d.efficiency_gain_strategic_bomber = d.efficiency_gain_default;
        }
        load_values! { d, m;
            "EFFICIENCY_REGION_CHANGE_DAILY_GAIN_FIGHTER" => efficiency_gain_fighter: f => |v| v.max(0.0);
            "EFFICIENCY_REGION_CHANGE_DAILY_GAIN_CAS" => efficiency_gain_cas: f => |v| v.max(0.0);
        }
        for (key, target) in [
            ("EFFICIENCY_REGION_CHANGE_DAILY_GAIN_NAVAL_BOMBER", &mut d.efficiency_gain_naval_bomber),
            ("EFFICIENCY_REGION_CHANGE_DAILY_GAIN_TACTICAL_BOMBER", &mut d.efficiency_gain_tactical_bomber),
        ] {
            if let Some(raw) = m.get(key) {
                let value: f32 = raw.parse().need("numeric aircraft region recovery gain")?;
                ensure!(value.is_finite() && value >= 0.0, "invalid aircraft region recovery gain {key}");
                *target = value;
            }
        }
        load_values! { d, m;
            "EFFICIENCY_REGION_CHANGE_DAILY_GAIN_STRATEGIC_BOMBER" => efficiency_gain_strategic_bomber: f => |v| v.max(0.0);
            "COMBAT_DAMAGE_STATS_MULTILPIER" => air_damage_stats_mult: f => |v| v.max(0.0);
            "COMBAT_BETTER_AGILITY_DAMAGE_REDUCTION" => air_better_agility_damage_reduction: f => |v| v.max(0.0);
            "BIGGEST_AGILITY_FACTOR_DIFF" => air_biggest_agility_diff: f => |v| v.max(1.0);
            "COMBAT_BETTER_SPEED_DAMAGE_INCREASE" => air_better_speed_damage_increase: f => |v| v.max(0.0);
            "BIGGEST_SPEED_FACTOR_DIFF" => air_biggest_speed_diff: f => |v| v.max(1.0);
            "TOP_SPEED_DAMAGE_BONUS_FACTOR" => air_top_speed_damage_bonus: f => |v| v.max(0.0);
            "AIR_WING_MAX_STATS_SPEED" => air_wing_max_stats_speed: f.filter(|v| v.is_finite() && *v >= 0.0) => |v| v;
            "AIR_WING_MAX_STATS_BOMBING" => air_wing_max_stats_bombing: f.filter(|v| v.is_finite() && *v >= 0.0) => |v| v * aoww_types::cast::f64_to_f32(crate::defines::AIR_STRIKE_STAT_FACTOR);
            "COMBAT_MULTIPLANE_CAP" => air_multiplane_cap: f => |v| v.max(0.0);
            "COMBAT_DAMAGE_SCALE" => air_damage_scale: f => |v| v.max(0.0);
            "HOURS_DELAY_AFTER_EACH_COMBAT" => air_hours_delay_after_combat: f => |v| v.max(1.0);
            "PORT_STRIKES_DELAY_MULTIPLIER" => air_port_strikes_delay_multiplier: f.filter(|v|v.is_finite()&&*v>=1.0) => |v| v;
            "ESCORT_FACTOR" => air_escort_factor: f => |v| v.max(0.0);
            "AIR_WING_ATTACK_LOGISTICS_TRAIN_DAMAGE_FACTOR" => air_logistics_train_damage_factor: f => |v| v.max(0.0);
            "AIR_WING_ATTACK_LOGISTICS_TRAIN_DAMAGE_DISRUPTION_MITIGATION" => air_logistics_train_damage_disruption_mitigation: f => |v| v.max(0.0);
            "AIR_WING_ATTACK_LOGISTICS_TRAIN_DAMAGE_DISRUPTION_SMOOTHING" => air_logistics_train_damage_disruption_smoothing: f => |v| v.max(0.0);
            "AIR_WING_ATTACK_LOGISTICS_DISRUPTION_MIN_DAMAGE_FACTOR" => air_logistics_disruption_min_damage_factor: f => |v| v.clamp(0.0, 1.0);
            "AIR_WING_ATTACK_LOGISTICS_MAX_DISRUPTION_DAMAGE_TO_CONSIDER" => air_logistics_max_disruption_damage_to_consider: f => |v| v.max(0.0);
            "AIR_WING_ATTACK_LOGISTICS_DIRECT_DISRUPTION_DAMAGE_FACTOR" => air_logistics_direct_disruption_damage_factor: f => |v| v.max(0.0);
            "AIR_WING_ATTACK_LOGISTICS_RAILWAY_DAMAGE_SPILL_FACTOR" => air_logistics_railway_damage_spill_factor: f => |v| v.max(0.0);
        }
    }
    Ok(())
}

pub(super) fn load_buildings_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NBUILDINGS") {
        for (key, field) in [
            ("RADAR_RANGE_BASE", &mut d.radar_range_base),
            ("RADAR_RANGE_MIN", &mut d.radar_range_min),
            ("RADAR_RANGE_MAX", &mut d.radar_range_max),
            ("ANTI_AIR_SUPERIORITY_MULT", &mut d.air_aa_superiority_mult),
        ] {
            if let Some(v) = get_f(m, key).map(cast::f64_to_f32).filter(|v| v.is_finite() && *v >= 0.0) {
                *field = v;
            }
        }
        load_values! { d, m;
            "NAVALBASE_REPAIR_MULT" => naval_repair_strength: get_f => |v| cast::f64_to_f32(v).max(0.0);
        }
    }
}

pub(super) fn load_navy_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NNAVY") {
        for (key, slot) in [
            ("SHIP_TO_FLEET_ANTI_AIR_RATIO", &mut d.ship_to_fleet_anti_air),
            ("ANTI_AIR_POW_ON_INCOMING_AIR_DAMAGE", &mut d.ship_anti_air_pow),
            ("ANTI_AIR_MULT_ON_INCOMING_AIR_DAMAGE", &mut d.ship_anti_air_mult),
            ("MAX_ANTI_AIR_REDUCTION_EFFECT_ON_INCOMING_AIR_DAMAGE", &mut d.ship_anti_air_max_reduction),
            ("ANTI_AIR_ATTACK_TO_AMOUNT", &mut d.ship_anti_air_to_amount),
            ("ANTI_AIR_TARGETTING_TO_CHANCE", &mut d.ship_anti_air_chance),
            ("ANTI_AIR_TARGETING", &mut d.ship_anti_air_targeting),
            ("NAVAL_COMBAT_AIR_SUB_TARGET_SCALE", &mut d.naval_air_target_sub),
            ("NAVAL_COMBAT_AIR_SCREEN_TARGET_SCALE", &mut d.naval_air_target_screen),
            ("NAVAL_COMBAT_AIR_CAPITAL_TARGET_SCALE", &mut d.naval_air_target_capital),
            ("NAVAL_COMBAT_AIR_CARRIER_TARGET_SCALE", &mut d.naval_air_target_carrier),
            ("NAVAL_COMBAT_AIR_STRENGTH_TARGET_SCORE", &mut d.naval_air_target_strength),
            ("NAVAL_COMBAT_AIR_LOW_AA_TARGET_SCORE", &mut d.naval_air_target_low_aa),
            ("TRAINING_DAILY_COUNTRY_EXP_FACTOR", &mut d.navy_training_country_xp),
            ("TRAINING_DAILY_COUNTRY_EXP_MANPOWER_FACTOR", &mut d.navy_training_manpower_xp),
            ("TRAINING_DAILY_COUNTRY_EXP_MANPOWER_RATIO_FACTOR", &mut d.navy_training_manpower_ratio_xp),
            ("TRAINING_DAILY_COUNTRY_EXP_SHIP_RATIO_FACTOR", &mut d.navy_training_ship_ratio_xp),
            ("TRAINING_MAX_DAILY_COUNTRY_EXP", &mut d.navy_training_max_daily),
        ] {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0) {
                *slot = cast::f64_to_f32(v);
            }
        }
        if let Some(raw) = m.get("BASE_CARRIER_SORTIE_EFFICIENCY") {
            d.carrier_sortie_efficiency = raw
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
                .ok_or_else(|| DefinesError::from_args(format_args!("invalid NNavy.BASE_CARRIER_SORTIE_EFFICIENCY")))?;
        }
        let return_slots = d.naval_repair_return_strength.iter_mut().zip(d.naval_repair_return_fraction.iter_mut());
        for ((strength, fraction), level) in return_slots.zip(["LOW", "MEDIUM", "HIGH"]) {
            if let Some(v) = get_f(m, &format!("REPAIR_AND_RETURN_PRIO_{level}")).filter(|v| v.is_finite() && (0.0..=1.0).contains(v)) {
                *strength = cast::f64_to_f32(v);
            }
            if let Some(v) =
                get_f(m, &format!("REPAIR_AND_RETURN_AMOUNT_SHIPS_{level}")).filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
            {
                *fraction = cast::f64_to_f32(v);
            }
        }
        load_values! { d, m;
            "REPAIR_AND_RETURN_UNIT_DYING_STR" => naval_repair_dying_strength: get_f.filter(|v|v.is_finite()&&(0.0..=1.0).contains(v)) => |v| cast::f64_to_f32(v);
        }
        for (key, field) in [
            ("REPAIR_SPLIT_TASKFORCE_SIZE", &mut d.naval_repair_split_size),
            ("MAX_NUM_HOURS_TO_WAIT_AT_ALLY_DOCKYARDS_FOR_REPAIRS", &mut d.naval_ally_repair_wait_hours),
        ] {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0 && *v <= u32::MAX as f64 && v.fract() == 0.0) {
                *field = cast::f64_to_u32(v);
            }
        }
        for (key, slot) in [
            ("COMBAT_BASE_HIT_CHANCE", &mut d.naval_base_hit),
            ("COMBAT_MIN_HIT_CHANCE", &mut d.naval_min_hit),
            ("COMBAT_DAMAGE_RANDOMNESS", &mut d.naval_damage_randomness),
            ("COMBAT_DAMAGE_TO_STR_FACTOR", &mut d.naval_damage_to_str),
            ("COMBAT_BASE_CRITICAL_CHANCE", &mut d.naval_crit_chance),
            ("COMBAT_CRITICAL_DAMAGE_MULT", &mut d.naval_crit_mult),
            ("COMBAT_TORPEDO_CRITICAL_CHANCE", &mut d.naval_torpedo_crit_chance),
            ("COMBAT_TORPEDO_CRITICAL_DAMAGE_MULT", &mut d.naval_torpedo_crit_mult),
        ] {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0) {
                *slot = cast::f64_to_f32(v);
            }
        }
        for (key, slot) in [
            ("NAVY_PIERCING_THRESHOLDS", &mut d.naval_piercing_thresholds),
            ("NAVY_PIERCING_THRESHOLD_DAMAGE_VALUES", &mut d.naval_piercing_damage),
            ("NAVY_PIERCING_THRESHOLD_CRITICAL_VALUES", &mut d.naval_piercing_critical),
        ] {
            if let Some(values) = m.get(key).and_then(|s| s.split(',').map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().ok())
                && let Ok(values) = <[f32; 6]>::try_from(values)
                && values.iter().all(|v| v.is_finite() && *v >= 0.0)
            {
                *slot = values;
            }
        }
        d.naval_aggression.load(m);
        if let Some(values) =
            m.get("BASE_GUN_COOLDOWNS").and_then(|s| s.split(',').map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().ok())
            && let Ok(values) = <[f32; 3]>::try_from(values)
            && values.iter().all(|v| v.is_finite() && *v > 0.0)
        {
            d.naval_gun_cooldowns = values;
        }
        load_values! { d, m;
            "AMPHIBIOUS_INVADE_LANDING_PENALTY_DECREASE" => amphibious_landing_penalty_decrease: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite() && *v >= 0.0) => |v| v;
            "INITIAL_ALLOWED_DOCKYARD_RATIO_FOR_REPAIRS" => naval_repair_ratio: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "SUBMARINE_BASE_STEALTH_VALUE" => submarine_base_stealth: get_f.filter(|v|v.is_finite()) => |v| cast::f64_to_f32(v).max(0.0);
            "SUBMARINE_REVEAL_DETECTION_MULTIPLIER" => submarine_reveal_detection_mult: get_f.filter(|v|v.is_finite()) => |v| cast::f64_to_f32(v).max(0.0);
        }
        for (key, field) in [
            ("SUBMARINE_HIDE_TIMEOUT", &mut d.submarine_hide_timeout),
            ("SUBMARINE_REVEALED_TIMEOUT", &mut d.submarine_revealed_timeout),
            ("CARRIER_ONLY_COMBAT_ACTIVATE_TIME", &mut d.naval_carrier_activate_hours),
            ("CAPITAL_ONLY_COMBAT_ACTIVATE_TIME", &mut d.naval_capital_activate_hours),
            ("ALL_SHIPS_ACTIVATE_TIME", &mut d.naval_all_activate_hours),
        ] {
            if let Some(v) = get_f(m, key).filter(|v| v.is_finite() && *v >= 0.0) {
                *field = cast::f64_to_u32(v.min(u32::MAX as f64));
            }
        }
        load_values! { d, m;
            "SUBMARINE_REVEAL_TORPEDO_FIRING_DETECTION_MULTIPLIER" => submarine_torpedo_reveal_mult: get_f.filter(|v|v.is_finite() && *v >= 0.0) => |v| cast::f64_to_f32(v);
            "AMPHIBIOUS_LANDING_PENALTY" => amphibious_landing_penalty: get_f => |v| cast::f64_to_f32(v).clamp(-1.0, 0.0);
            "AMPHIBIOUS_INVADE_SPEED_BASE" => amphibious_invade_speed: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "AMPHIBIOUS_INVADE_MOVEMENT_COST" => amphibious_invade_cost: get_f => |v| cast::f64_to_f32(v).max(0.01);
            "AMPHIBIOUS_INVADE_ATTACK_LOW" => amphibious_invade_attack_low: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "AMPHIBIOUS_INVADE_ATTACK_HIGH" => amphibious_invade_attack_high: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "AMPHIBIOUS_INVADE_DEFEND_LOW" => amphibious_invade_defend_low: get_f.filter(|v| v.is_finite() && *v >= 0.0 && *v <= f32::MAX as f64) => |v| cast::f64_to_f32(v);
            "AMPHIBIOUS_INVADE_DEFEND_HIGH" => amphibious_invade_defend_high: get_f.filter(|v| v.is_finite() && *v >= 0.0 && *v <= f32::MAX as f64) => |v| cast::f64_to_f32(v);
            "NAVAL_INVASION_PREPARE_DAYS" => naval_invasion_prepare_days: get_f => |v| cast::f64_to_u32(v.max(0.0));
            "NAVAL_INVASION_PLAN_CAP" => naval_invasion_plan_cap: get_f => |v| cast::f64_to_u32(v.max(0.0));
            "BASE_NAVAL_INVASION_DIVISION_CAP" => naval_invasion_division_cap: get_f => |v| cast::f64_to_u32(v.max(0.0));
        }
    }
    Ok(())
}

pub(super) fn load_market_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NMARKET") {
        load_values! { d, m;
            "PURCHASE_CONTRACT_DELIVERY_TOTAL_DAYS" => market_delivery_days: get_f => |v| cast::f64_to_u32(v.max(1.0));
            "IC_TO_CIC_FACTOR" => market_ic_to_cic: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "MAX_CIV_FACTORIES_PER_CONTRACT" => market_max_factories: get_f => |v| cast::f64_to_u32(v.max(1.0));
            "LOW_PRICE_LEVEL_FACTOR" => market_low_price: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "HIGH_PRICE_LEVEL_FACTOR" => market_high_price: get_f => |v| cast::f64_to_f32(v).max(1.0);
            "PURCHASE_CONTRACT_SUBSIDY_BONUS_SPEED_FACTOR" => market_subsidy_speed: get_f => |v| cast::f64_to_f32(v).max(0.0);
        }
    }
}

pub(super) fn load_production_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NPRODUCTION") {
        if let Some(raw) = m.get("CONVERSION_SPEED_BONUS") {
            let v: f32 = raw.parse().need("invalid NProduction.CONVERSION_SPEED_BONUS")?;
            ensure!(v.is_finite(), "invalid NProduction.CONVERSION_SPEED_BONUS");
            d.conversion_speed_bonus = v;
        }
        for (key, field, maximum) in [
            ("BASE_LAND_EQUIPMENT_CONVERSION_IC_COST_FACTOR", &mut d.land_conversion_ic_factor, f64::MAX),
            ("MIN_LAND_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR", &mut d.land_conversion_resource_min, 1.0),
        ] {
            if let Some(raw) = m.get(key) {
                let v: f64 = raw.parse().map_err(|_| DefinesError::from_args(format_args!("invalid NProduction.{key}")))?;
                ensure!(v.is_finite() && (0.0..=maximum).contains(&v), "invalid NProduction.{key}");
                *field = v;
            }
        }
        load_values! { d, m;
            "BASE_FACTORY_SPEED" => base_civ_factory_speed: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "DEFAULT_MAX_NAV_FACTORIES_PER_LINE" => naval_line_max: get_f => |v| cast::f64_to_u32(v.max(0.0));
            "CAPITAL_SHIP_MAX_NAV_FACTORIES_PER_LINE" => naval_capital_line_max: get_f => |v| cast::f64_to_u32(v.max(0.0));
            "BASE_NAVAL_EQUIPMENT_CONVERSION_IC_COST_FACTOR" => naval_refit_base_cost: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "SHIP_REFIT_MAX_PROGRESS_TO_CANCEL" => naval_refit_cancel_max: get_f => |v| cast::f64_to_f32(v).clamp(0.0, 1.0);
            "MIN_NAVAL_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR" => naval_refit_resource_min: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite() && (0.0..=1.0).contains(v)) => |v| v;
            "SHIP_REFIT_DAMAGE_TO_PROGRESS_FACTOR" => naval_refit_damage_progress: get_f.map(cast::f64_to_f32).filter(|v| v.is_finite() && *v >= 0.0) => |v| v;
            "PRODUCTION_RESOURCE_LACK_PENALTY" => production_resource_lack_penalty: get_f => |v| cast::f64_to_f32(v).min(0.0);
        }
        let base = get_f(m, "EQUIPMENT_BASE_LEND_LEASE_WEIGHT").unwrap_or(1.0);
        load_values! { d, m;
            "EQUIPMENT_LEND_LEASE_WEIGHT_FACTOR" => convoys_per_lend_lease_point: get_f => |factor| cast::f64_to_f32((base * factor).max(0.0));
            "LEND_LEASE_DELIVERY_TOTAL_DAYS" => lend_lease_delivery_days: get_f => |v| cast::f64_to_u32(v.max(1.0));
            "BASE_LICENSE_IC_COST" => license_base_cost: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "LICENSE_IC_COST_YEAR_INCREASE" => license_cost_per_year: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "LICENSE_EQUIPMENT_BASE_SPEED" => license_base_speed: get_f => |v| cast::f64_to_f32(v);
            "LICENSE_EQUIPMENT_TECH_SPEED_PER_YEAR" => license_speed_per_year: get_f => |v| cast::f64_to_f32(v);
            "LICENSE_EQUIPMENT_TECH_SPEED_MAX_YEARS" => license_speed_max_years: get_f => |v| cast::f64_to_u32(v.max(0.0));
            "LICENSE_EQUIPMENT_SPEED_NOT_FACTION" => license_speed_not_faction: get_f => |v| cast::f64_to_f32(v);
            "LICENSE_EQUIPMENT_UPGRADE_XP_FACTOR" => license_upgrade_xp_factor: get_f.filter(|v| v.is_finite() && *v >= 0.0) => |v| v;
            "LICENSE_EQUIPMENT_SPEED_NO_LICENSE" => license_speed_no_license: get_f.filter(|v| v.is_finite()) => |v| cast::f64_to_f32(v);
            "RESOURCE_TO_ENERGY_COEFFICIENT" => energy_per_coal: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "BASE_COUNTRY_ENERGY_PRODUCTION" => base_country_energy: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "BASE_ENERGY_COST" => base_energy_cost: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "ENERGY_SCALING_COST_BY_FACTORY_COUNT" => energy_scaling_cost: get_f => |v| cast::f64_to_f32(v).max(0.0);
            "ENERGY_SCALE_PER_TRADE_FACTORY_EXPORT" => energy_trade_export_scale: get_f.filter(|v|v.is_finite()&&*v>=0.0) => |v| cast::f64_to_f32(v);
            "MINIMUM_NUMBER_OF_FACTORIES_TAKEN_BY_CONSUMER_GOODS_VALUE" => consumer_goods_min_factories: get_i => |v| v.max(0);
            "MINIMUM_NUMBER_OF_FACTORIES_TAKEN_BY_CONSUMER_GOODS_PERCENT" => consumer_goods_min_fraction: get_f.filter(|v|v.is_finite()&&*v>=0.0&&*v<=1.0) => |v| v;
            "ENERGY_COST_CAP" => energy_cost_cap: get_f => |v| cast::f64_to_f32(v).max(0.0);
        }
        let speed_slots = d.factory_speed.iter_mut().zip(d.powered_factory_speed.iter_mut());
        for ((base, powered), suffix) in speed_slots.zip(["", "_MIL", "_NAV"]) {
            if let Some(v) = get_f(m, &format!("BASE_FACTORY_SPEED{suffix}")) {
                *base = cast::f64_to_f32(v).max(0.0);
            }
            if let Some(v) = get_f(m, &format!("POWERED_FACTORY_SPEED{suffix}")) {
                *powered = cast::f64_to_f32(v).max(0.0);
            }
        }
    }
    Ok(())
}

pub(super) fn load_economy_and_late_diplomacy_defines(sections: &Sections, d: &mut Defines) {
    if let Some(m) = sections.get("NECONOMY") {
        if let Some(v) = get_i(m, "FACTORY_OUTPUT_FACTOR") {
            d.equipment_per_factory_day = v;
        }
        if let Some(v) = pct_to_i(m, "PROVINCE_EFFICIENCY_RAMP") {
            d.factory_efficiency_ramp = cast::to_u16(v.clamp(1, 100));
        }
    }
    if let Some(m) = sections.get("NDIPLOMACY") {
        if let Some(v) = pct1000(m, "BASE_GENERATE_WARGOAL_DAILY_PP") {
            d.wargoal_daily_pp_cost = v;
        }
        if let Some(v) = pct1000(m, "TENSION_STATE_VALUE") {
            d.tension_per_state = v;
        }
        if let Some(v) = pct1000(m, "TENSION_DECAY_DAILY") {
            d.tension_decay_daily = v;
        }
        load_values! { d, m;
            "BASE_TRUCE_PERIOD" => truce_period_days: get_i => |v| cast::wrap_i64_to_i32(v);
            "TRUCE_BREAK_COST_PP" => truce_break_cost_pp: get_f.filter(|v| v.is_finite() && *v >= 0.0) => |v| cast::f64_to_f32(v);
            "JOINING_NAP_WAR_PENALTY" => joining_nap_war_penalty: get_f.filter(|v| v.is_finite() && (0.0..=1.0).contains(v)) => |v| cast::f64_to_f32(v);
            "BASE_SURRENDER_LEVEL" => surrender_level: pct1000 => |v| v;
        }
    }
}

pub(super) fn load_resistance_and_compliance_defines(sections: &Sections, d: &mut Defines) -> Result<(), DefinesError> {
    if let Some(m) = sections.get("NRESISTANCE") {
        let f = |key: &str| get_f(m, key).map(cast::f64_to_f32);
        let i = |key: &str| get_i(m, key);
        load_values! { d, m;
            "INITIAL_STATE_RESISTANCE" => initial_state_resistance: f => |v| v;
            "INITIAL_STATE_COMPLIANCE" => initial_state_compliance: f => |v| v;
            "COMPLIANCE_FACTOR_ON_STATE_CONTROLLER_CHANGE" => compliance_factor_on_controller_change: f.filter(|v| (-1.0..=0.0).contains(v)) => |v| v;
            "COMPLIANCE_DECAY_AT_MAX_COMPLIANCE" => compliance_decay_at_max: f.filter(|v| v.is_finite()) => |v| v;
            "STATE_COMPLIANCE_DECAY_FOR_LOST_STATES" => compliance_decay_lost_states: f.filter(|v| v.is_finite() && *v >= 0.0) => |v| v;
            "INITIAL_HISTORY_COMPLIANCE" => initial_history_compliance: f.filter(|v| (0.0..=100.0).contains(v)) => |v| v;
            "NO_COMPLIANCE_GAIN_ENABLE_LIMIT" => no_compliance_gain_enable_limit: f.filter(|v| (0.0..=1.0).contains(v)) => |v| v;
            "RESISTANCE_TARGET_TO_REENABLE_RESISTANCE" => resistance_target_to_reenable: f => |v| v;
            "RESISTANCE_TARGET_BASE" => resistance_target_base: f => |v| v;
            "RESISTANCE_TARGET_MODIFIER_STATE_VP" => resistance_target_vp_thresholds: get_pairs => |v| v;
            "RESISTANCE_TARGET_MODIFIER_HAS_CLAIM" => resistance_target_has_claim: f => |v| v;
            "RESISTANCE_TARGET_MODIFIER_PER_STABILITY_LOSS" => resistance_target_per_stability_loss: f => |v| v;
        }
        d.resistance_target_per_compliance_raw =
            resistance_target::read_raw(m, "RESISTANCE_TARGET_MODIFIER_PER_COMPLIANCE", d.resistance_target_per_compliance_raw)?;
        d.resistance_target_min_non_compliance_raw =
            resistance_target::read_raw(m, "RESISTANCE_TARGET_MIN_CAP_FOR_NON_COMPLIANCE", d.resistance_target_min_non_compliance_raw)?;
        load_values! { d, m;
            "RESISTANCE_TARGET_MODIFIER_IS_AT_PEACE" => resistance_target_at_peace: f => |v| v;
            "RESISTANCE_TARGET_MODIFIER_OCCUPIED_CAPITULATED" => resistance_target_capitulated: f => |v| v;
            "RESISTANCE_TARGET_MODIFIER_POP_LOW" => resistance_target_pop_low: f => |v| v;
            "RESISTANCE_TARGET_MODIFIER_POP_VERY_LOW" => resistance_target_pop_very_low: f => |v| v;
            "RESISTANCE_POP_LOW_CUTOFF" => resistance_pop_low_cutoff: i => |v| v;
            "RESISTANCE_POP_VERY_LOW_CUTOFF" => resistance_pop_very_low_cutoff: i => |v| v;
            "RESISTANCE_GROWTH_BASE" => resistance_growth_base: f => |v| v;
            "RESISTANCE_GROWTH_MIN" => resistance_growth_min: f => |v| v;
            "RESISTANCE_GROWTH_MAX" => resistance_growth_max: f => |v| v;
            "RESISTANCE_DECAY_BASE" => resistance_decay_base: f => |v| v;
            "RESISTANCE_DECAY_MIN" => resistance_decay_min: f => |v| v;
            "RESISTANCE_DECAY_MAX" => resistance_decay_max: f => |v| v;
            "RESISTANCE_DECAY_MODIFIER_HAS_CLAIM" => resistance_decay_has_claim: f => |v| v;
            "RESISTANCE_DECAY_MODIFIER_FACTORS" => resistance_decay_modifier_factors: get_pairs => |v| v;
            "RESISTANCE_RATIO_DIFF_TO_SPREAD" => resistance_ratio_diff_to_spread: f => |v| v;
        }
        for (slot, key) in d.branch_experience_caps.iter_mut().zip(["MAX_NAVY_EXPERIENCE", "MAX_AIR_EXPERIENCE"]) {
            if let Some(v) = f(key).filter(|v| v.is_finite()) {
                *slot = cast::f64_to_i32((v.max(0.0) as f64 * 100.0).round().min(i32::MAX as f64));
            }
        }
        load_values! { d, m;
            "ARMY_LEADER_XP_GAIN_PER_UNIT_IN_COMBAT" => leader_xp_per_unit_in_combat: f => |v| v.max(0.0);
            "UNIT_EXPERIENCE_PER_TRAINING_DAY" => unit_experience_per_training_day: f => |v| v.max(0.0);
            "TRAINING_EXPERIENCE_SCALE" => training_experience_scale: f => |v| v.max(0.0);
            "UNIT_EXPERIENCE_PER_COMBAT_HOUR" => unit_experience_per_combat_hour: f => |v| v.max(0.0);
            "TRAINING_MAX_LEVEL" => training_max_level: f => |v| cast::f64_to_u8(f64::from(v.clamp(0.0, 4.0)));
            "MIN_DIVISION_DEPLOYMENT_TRAINING" => min_division_deployment_training: f => |v| v.clamp(0.0, 1.0);
            "LEADER_EXPERIENCE_SCALE" => leader_experience_scale: f => |v| v.max(0.0);
            "COMMANDER_LEVEL_UP_STAT_COUNT" => commander_level_up_stat_count: f => |v| cast::f64_to_u8(f64::from(v.clamp(0.0, 8.0)));
            "NAVAL_RANGE_TO_INGAME_DISTANCE" => naval_range_to_ingame_distance: f => |v| v.max(0.0);
            "RESISTANCE_ACTIVITY_CHANCE_AT_MAX_RESISTANCE" => resistance_activity_chance_at_max: f => |v| v.clamp(0.0, 1.0);
            "RESISTANCE_ACTIVITY_MIN_GARRISON_PENETRATE_CHANCE" => resistance_activity_min_garrison_penetrate: f => |v| v.clamp(0.0, 1.0);
            "GARRISON_MANPOWER_LOST_BY_ATTACK" => garrison_manpower_lost_by_attack: f => |v| v;
            "GARRISON_EQUIPMENT_LOST_BY_ATTACK" => garrison_equipment_lost_by_attack: f => |v| v;
            "MAXIMUM_GARRISON_HARDNESS_WHEN_ATTACKED" => maximum_garrison_hardness_when_attacked: f => |v| v;
            "COMPLIANCE_GROWTH_BASE" => compliance_growth_base: f => |v| v;
            "COMPLIANCE_GROWTH_MIN" => compliance_growth_min: f => |v| v;
            "COMPLIANCE_GROWTH_MAX" => compliance_growth_max: f => |v| v;
            "COMPLIANCE_GROWTH_IS_AT_PEACE" => compliance_growth_at_peace: f => |v| v;
            "COMPLIANCE_GROWTH_HAS_CLAIM" => compliance_growth_has_claim: f => |v| v;
        }
    }
    Ok(())
}
