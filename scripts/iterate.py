"""Daily compile feedback and explicitly filtered local tests.

Default: dev checks aoww with gui, profile iterate and 16 Cargo jobs.
targeted requires explicit filters or a bounded synthetic suite.
plan/affected and --dry-run only print plans. Full acceptance is a separate,
explicit workflow; compile success is not test or release-acceptance evidence.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time
import uuid

import validation as v
import build_paths
import batch_report


PACKAGES = ["aoww-types", "aoww-save", "aoww-save-io", "aoww-script", "aoww-script-ops", "aoww-navy", "aoww-data", "aoww-audio", "aoww-assets", "aoww-profile", "aoww-mount", "aoww-rules", "aoww-economy", "aoww-diplomacy", "aoww-country", "aoww-intel", "aoww-logistics", "aoww-tactics", "aoww-air-combat", "aoww-operatives", "aoww-air-service", "aoww-world", "aoww-world-init", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"]
CHECK_MODES = ("dev", "core", "pdx", "navy")
PARALLEL_FRONTEND_THREADS = 16
MAX_REAL_DATA_TEST_THREADS = 4
NOT_RUN = ["full workspace tests", "data/source identity hashing",
           "Release/CLI/GUI/legacy acceptance", "long simulation/checksum runs"]

CACHE_SUITES = frozenset({"nav-cache", "rail-cache", "sea-supply", "air-cache"})
CORE_SUITE_TARGETS = {**dict.fromkeys(CACHE_SUITES, "cache_contracts"),
                      "commands": "world_runtime", "economy": "world_runtime",
                      "script": "core_runtime", "recruitment": "core_runtime"}
# Core's standalone test programs have one entry file per Cargo target.
# Restrict selectors to those names and verify Cargo's source path again at execution.
CORE_TEST_SOURCES = {
    path.stem: f"crates/core/tests/{path.name}"
    for path in (Path(__file__).resolve().parents[1] / "crates/core/tests").glob("*.rs")
    if re.fullmatch(r"[a-z][a-z0-9_]*", path.stem)
}
INTEGRATION_SOURCES = {"query_contracts": "tests/query_contracts/main.rs", **CORE_TEST_SOURCES}

# Explicit synthetic names: adding a long/data-dependent test to a module must
# not quietly enlarge a local suite. Suite selectors use exact discovery matches.
SUITES = {
    "ai-build": ("aoww-sim-ai", (
        "ai_build_strategy::tests::reservations_match_full_scan_across_countries_and_inherited_projects",
        "ai_build_strategy::tests::unmet_placeable_targets_precede_weighted_builds",
        "ai_build_strategy::tests::weighted_choices_keep_the_original_order_and_factory_fallback",
        "ai_build_strategy::tests::state_ids_and_province_ids_suppress_only_matching_orders",
        "ai_build_strategy::tests::repairs_do_not_block_builds_and_nonpositive_weights_are_skipped")),
    "air-cache": ("aoww-core", (
        "model_source_memo_tests::sortie_source_defers_inactive_countries_and_reuses_the_owner_row",
        "model_source_memo_tests::aircraft_source_memo_full_flags_none_errors_duplicate_ids_and_fresh_invocation",
        "model_source_memo_tests::aircraft_source_cache_accidents_1_8_full_header_reader_and_continuation",
        "model_source_memo_tests::aircraft_source_cache_tracks_world_clone_catalog_changes_and_empty_replacement",
        "model_source_memo_tests::aircraft_source_cache_survives_clones_and_unrelated_defines_but_not_catalog_copies",
        "model_source_memo_tests::aircraft_source_cache_step_day_1_8_full_header_reader_and_continuation",
        "model_source_memo_tests::hourly_representative_memo_matches_fresh_models_across_research_and_catalog_edits",
        "model_source_memo_tests::hourly_representative_design_memo_matches_fresh_designs_across_catalog_edits",
    )),
    "nav-cache": ("aoww-core", (
        "intel_visibility_tests::naval_intel_memo_matches_country_intel_navy_bit_for_bit",
        "naval_search_stats_cache_tests::cross_hour_stats_admiral_parent_traits_timer_and_ownership_stay_live",
        "naval_search_stats_cache_tests::cross_hour_stats_all_country_scalars_missing_rows_and_xp_refresh_same_day",
        "naval_search_stats_cache_tests::cross_hour_stats_catalog_equipment_bits_and_failed_fits_invalidate",
        "naval_search_stats_cache_tests::cross_hour_stats_clone_save_complete_load_and_direct_reader_are_cold",
        "naval_search_stats_cache_tests::cross_hour_stats_live_carrier_counts_and_recovery_are_never_cached",
        "naval_search_stats_cache_tests::cross_hour_stats_live_fuel_weather_and_zone_only_invalidate_final_layer",
        "naval_search_stats_cache_tests::cross_hour_stats_new_preferred_family_variant_and_exact_key_are_reselected",
        "naval_search_stats_cache_tests::cross_hour_stats_selected_recipe_tracks_player_history_native_dlc_and_strict",
        "naval_search_stats_cache_tests::cross_hour_stats_strict_slots_upgrades_parent_chain_and_class_are_projected",
        "naval_search_stats_cache_tests::cross_hour_stats_tick_cold_and_warm_contacts_match_across_diplomacy_change",
        "naval_search_stats_cache_tests::cross_hour_stats_warm_hits_and_live_health_never_write_world",
        "naval_search_stats_cache_tests::search_tick_fuel_accessor_preserves_combat_bits_and_component_branches",
    )),
    "sea-supply": ("aoww-core", (
        "sea_supply_fast_path_tests::sea_supply_fast_paths_empty_shipments_keep_edge_shape_with_other_busy_ledgers",
        "sea_supply_fast_path_tests::sea_supply_fast_paths_owned_ports_fund_in_order_and_skip_owners_without_voyages",
        "sea_supply_fast_path_tests::sea_supply_fast_paths_allied_shares_multiple_owners_and_sources_match_legacy",
        "sea_supply_fast_path_tests::sea_supply_fast_paths_rejected_and_zero_initial_voyages_keep_hull_order_and_memo",
        "sea_supply_fast_path_tests::sea_import_projection_scratch_same_port_owners_and_zero_roots_match_original",
        "sea_supply_fast_path_tests::sea_import_projection_scratch_paths_ties_damage_cooldown_and_land_gate_match_original",
        "sea_supply_fast_path_tests::sea_import_projection_scratch_empty_alliance_and_changed_invocations_match_original",
        "sea_supply_fast_path_tests::sea_import_projection_scratch_invalid_port_is_ignored",
        "sea_supply_fast_path_tests::repeated_export_rail_payments_match_the_legacy_solver_after_a_partial_change",
        "sea_supply_fast_path_tests::parallel_sea_funding_publishes_only_the_matching_ground_ledger")),
    "rail-cache": ("aoww-core", (
        "supply_rail_cache_tests::rail_exact_cache_restores_all_land_outputs_after_sea_projection_pollution",
        "supply_rail_cache_tests::rail_exact_cache_same_hour_inputs_and_rules_invalidate_without_date_gate",
        "supply_rail_cache_tests::rail_exact_cache_in_place_capital_neighbors_working_buildings_and_trucks",
        "supply_rail_cache_tests::rail_exact_cache_single_thread_oracle_matches_parallel_cold_solver",
        "supply_rail_cache_tests::rail_exact_cache_full_refresh_keeps_epoch_fairness_air_drop_and_live_demand",
        "supply_rail_cache_tests::rail_exact_cache_clone_save_load_and_direct_reader_have_no_persistent_cache",
        "supply_rail_cache_tests::rail_exact_cache_keeps_funded_sea_live_after_convoys_change_same_hour",
    )),
    "constants": ("aoww-data", (
        "numeric_constants::tests::numeric_constants_keep_last_valid_value_and_inner_precedence",
        "numeric_constants::tests::ignores_unmarked_keys_and_nested_values",
        "numeric_constants::tests::invalid_inner_constant_preserves_outer_value",
    )),
    "air-combat": ("aoww-air-combat", (
        'disruption_tests::allied_escorts_need_the_same_war_and_never_rewrite_losses',
        'disruption_tests::disruption_requires_detection_and_a_legal_enemy',
        'disruption_tests::excess_actual_escort_can_remove_all_disruption',
        'disruption_tests::one_capped_window_is_independent_of_country_input_order',
        'disruption_tests::resistance_uses_each_real_models_attributes',
        'tests::a_side_outside_the_shared_area_does_not_fight',
        'tests::air_combat_a_force_facing_two_enemies_splits_its_fire_by_their_size',
        'tests::air_combat_a_tiny_fight_does_not_force_a_loss_every_day',
        'tests::air_combat_bomber_losses_match_the_hand_computation_without_escort',
        'tests::air_combat_each_attribute_moves_losses_in_the_defined_direction',
        'tests::air_combat_equal_fighter_wings_lose_the_hand_computed_share',
        'tests::air_combat_escorts_reduce_bomber_losses_and_take_the_risk_themselves',
        'tests::air_combat_input_order_gives_no_first_mover_advantage',
        'tests::air_combat_interceptors_do_not_escort_and_fire_is_not_counted_twice',
        'tests::air_combat_only_enemies_with_fighters_in_the_fight_take_losses',
        'tests::air_combat_overwhelming_attackers_are_capped_and_losses_never_exceed_planes',
        'tests::air_combat_settle_groups_a_no_gun_group_deals_no_damage',
        'tests::air_combat_settle_groups_escorts_are_drawn_from_air_superiority_groups_in_order',
        'tests::air_combat_settle_groups_is_order_independent_and_clamped_to_the_groups',
        'tests::air_combat_settle_groups_keeps_each_models_attributes_instead_of_averaging',
        'tests::air_combat_settle_groups_with_one_group_per_role_matches_settle',
        'tests::air_combat_sortie_planes_scale_with_efficiency_and_round_down',
        'tests::air_combat_top_speed_bonus_uses_the_loaded_define_only_with_speed_advantage',
        'tests::proportional_split_uses_largest_remainder_and_never_exceeds_a_part',
        'tests::final_damage_boundary_expectations_keep_fractional_work',
        'tests::final_damage_caps_group_and_legacy_losses_before_stochastic_rounding',
        'tests::final_damage_daily_window_scales_expectation_once',
        'tests::final_damage_disruption_alone_never_creates_kills',
        'tests::final_damage_group_reordering_preserves_snapshot_and_losses',
    )),
    "tactics": ("aoww-tactics", (
        "land_tactics_catalog::tests::broken_references_and_unknown_phases_are_diagnostics",
        "land_tactics_catalog::tests::distinguishes_explicit_no_from_missing_phase",
        "land_tactics_catalog::tests::duplicate_ids_keep_the_first_entry",
        "land_tactics_catalog::tests::non_finite_and_missing_fields_mark_tactic_invalid",
        "land_tactics_catalog::tests::owner_scope_wrappers_parse",
        "land_tactics_catalog::tests::parses_phases_and_tactic_ids",
        "land_tactics_catalog::tests::parses_sides_active_and_counters",
        "land_tactics_catalog::tests::parses_trigger_operators_and_wrappers",
        "land_tactics_catalog::tests::parses_weight_steps_in_file_order",
        "land_tactics_catalog::tests::unknown_numeric_modifiers_are_kept_as_diagnostics",
        "land_tactics_catalog::tests::unknown_trigger_keys_are_recorded_not_dropped",
        "land_tactics_runtime::tests::assault_enters_close_combat_and_the_phase_pool_changes",
        "land_tactics_runtime::tests::close_combat_exit_returns_to_standard_phase",
        "land_tactics_runtime::tests::counter_bonus_weights_are_exact",
        "land_tactics_runtime::tests::counter_disables_only_the_countered_side",
        "land_tactics_runtime::tests::counterattack_weight_boosted_by_trait",
        "land_tactics_runtime::tests::countered_phase_change_is_disabled",
        "land_tactics_runtime::tests::empty_pool_picks_nothing_and_the_battle_continues",
        "land_tactics_runtime::tests::end_battle_clears_and_new_battles_do_not_inherit",
        "land_tactics_runtime::tests::exit_tactic_deterministically_returns_to_standard",
        "land_tactics_runtime::tests::first_pick_happens_at_battle_start_and_respects_the_schedule",
        "land_tactics_runtime::tests::inactive_tactics_need_unlocks_and_unknown_refuses",
        "land_tactics_runtime::tests::initiative_loser_picks_first_and_winner_gets_the_bonus",
        "land_tactics_runtime::tests::new_tactic_store_has_no_fabricated_history",
        "land_tactics_runtime::tests::phase_and_side_gating",
        "land_tactics_runtime::tests::preview_is_read_only_and_reasoned",
        "land_tactics_runtime::tests::restore_rejects_corrupt_references_wholesale",
        "land_tactics_runtime::tests::same_hour_never_re_picks",
        "land_tactics_runtime::tests::selection_ignores_adapter_input_order",
        "land_tactics_runtime::tests::selection_is_deterministic_and_seed_sensitive",
        "land_tactics_runtime::tests::skill_advantage_is_per_side_and_recon_shifts_it",
        "land_tactics_runtime::tests::snapshot_round_trip_preserves_state",
        "land_tactics_runtime::tests::state_resets_when_the_engagement_changes_sides",
        "land_tactics_runtime::tests::unknown_ids_are_rejected_in_pair_outcome",
        "land_tactics_runtime::tests::weight_add_then_factor_follows_file_order",
        "land_tactics_runtime::tests::zero_weight_tactics_are_excluded_with_reason",
    )),
    "commands": ("aoww-core", (
        "sim::command_result_tests::command_dispatch_propagates_domain_rejections",
        "sim::command_result_tests::rejected_commands_avoid_silent_no_ops_and_diagnostic_side_effects",
        "sim::tests::economy::front_line_spreads_divisions_along_the_border")),
    "queues": ("aoww-sim-economy", (
        "queues::tests::selection_rejects_empty_mixed_and_out_of_range_groups",
        "queues::tests::resize_requires_an_exact_run_boundary",
        "queues::tests::extending_a_run_does_not_duplicate_paid_resources",
        "queues::tests::conversion_reserves_only_matching_factories",
        "queues::tests::manual_takeover_preserves_progress_once")),
    "economy": ("aoww-core", (
        "sim::tests::economy::the_player_can_remove_a_production_line",
        "sim::tests::economy::lines_cannot_use_more_factories_than_exist",
        "sim::economy_wrappers::runtime_buildings::trade::tests_host::market_regression_tests::manual_contract_reserves_supply_before_ai_buyers",
        "sim::tests::economy::the_player_builds_factories")),
    "supply": ("aoww-rules", tuple("supply::tests::" + name for name in (
        "supply_distribution_combines_two_sources_in_one_province",
        "supply_distribution_shared_source_is_demand_proportional",
        "supply_distribution_branch_hubs_share_one_physical_bottleneck",
        "supply_distribution_blocked_or_unallied_path_delivers_zero"))),
    "script": ("aoww-core", tuple("script::condition_dispatch_tests::" + name for name in (
        "every_condition_helper_distinguishes_unknown_from_unhandled_and_stops_fallback",
        "condition_dispatch_preserves_three_valued_logic_and_short_circuit_order"))),
    "recruitment": ("aoww-core", (
        "sim::state_recruitment::tests::signature_rate_reuse_preserves_fractional_raw_bits_and_report_projection",
        "sim::state_recruitment::tests::signature_rate_reuse_keeps_none_zero_population_and_distinct_local_inputs",
        "sim::state_recruitment::tests::signature_rate_reuse_preserves_original_error_priority",
        "sim::state_recruitment::tests::signature_rate_reuse_tracks_actual_effect_source_changes_and_complete_header",
        "script::variables::world::recruitment_rate_reuse_witness::active_evaluation_recruitment_signature_matches_original_temp_effects_and_raw_rates",
        "script::variables::world::recruitment_rate_reuse_witness::rate_reuse_eligibility_keeps_cold_audit_and_all_active_frames_conservative",
        "script::variables::world::recruitment_rate_reuse_witness::audit_enabled_recruitment_signature_preserves_masked_unknown_query_counts",
    )),
}


def unit_test_package(path: str) -> str | None:
    """Recognize sibling Rust test files only when the parent declares a test-only mount."""
    match = re.fullmatch(r"crates/([\w-]+)/src/(?:\w+/)*(\w+_tests\.rs)", path)
    if not match:
        return None
    package = "aoww-" + match[1]
    file = Path(__file__).resolve().parents[1] / path
    if package not in PACKAGES or not file.is_file():
        return None
    name = re.escape(file.name)
    guard = r'^[ \t]*#\[cfg\((?:test|all\(test, feature = "real-data-tests"\))\)\]\s*'
    mount = rf'(?:#\[path = "{name}"\]\s*mod \w+;|(?:mod tests \{{\s*)?include!\("{name}"\);)'
    # Try the longest stem first. Multiple test modules can share a parent.
    stem = file.stem
    while "_" in stem:
        stem = stem.rsplit("_", 1)[0]
        parent = file.with_name(stem + ".rs")
        if parent.is_file() and re.search(guard + mount, parent.read_text(encoding="utf-8"), re.MULTILINE):
            return package
    # Crate-level tests can be mounted directly by lib.rs.
    root_module = file.with_name("lib.rs")
    if root_module.is_file() and re.search(guard + mount, root_module.read_text(encoding="utf-8"), re.MULTILINE):
        return package
    return None


def impacted(paths):
    """Suggest compilation scope without executing or choosing test suites."""
    selected = set()
    test_only = set()
    reasons = []
    for path in paths:
        path = path.replace("\\", "/")
        if path.startswith(("docs/", "wiki/")) or path.lower().endswith((".md", ".rst")):
            reasons.append([path, "documentation only; no compilation suggested"])
        elif path.startswith("crates/core/tests/") and path.endswith(".rs"):
            test_only.add("aoww-core")
            target = path.split("/")[3].removesuffix(".rs")
            reasons.append([path, f"Core integration tests only; check --features test-support --test {target}"])
        elif path.startswith("tests/query_contracts/"):
            test_only.add("aoww")
            reasons.append([path, "client integration tests only; use cargo query-tests"])
        elif (package := unit_test_package(path)) is not None:
            test_only.add(package)
            reasons.append([path, f"unit tests only; check {package} with --tests"])
        elif path.startswith("crates/types/"):
            selected.add("aoww-operatives")
            selected.update(["aoww-types", "aoww-save", "aoww-navy", "aoww-data", "aoww-economy", "aoww-diplomacy", "aoww-country", "aoww-intel", "aoww-logistics", "aoww-tactics", "aoww-air-service", "aoww-world", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "shared vocabulary and save/data/simulation/application consumers"])
        elif path.startswith("crates/save-io/"):
            selected.add("aoww-save-io")
            if path in {"crates/save-io/src/file_tests.rs", "crates/save-io/src/error_unit_tests.rs", "crates/save-io/src/trailer_tests.rs"}:
                reasons.append([path, "save I/O unit tests only"])
            else:
                selected.update(["aoww-core", "aoww"])
                reasons.append([path, "save I/O and its Core and application consumers"])
        elif path.startswith("crates/save/"):
            selected.update(["aoww-save", "aoww-navy", "aoww-economy", "aoww-diplomacy", "aoww-country", "aoww-intel", "aoww-logistics", "aoww-tactics", "aoww-air-service", "aoww-world", "aoww-sim-intel", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "save codec and the leaf/simulation/application crates that encode state"])
        elif path.startswith("crates/script-ops/"):
            selected.update(["aoww-script-ops", "aoww-core", "aoww"])
            reasons.append([path, "script operations and interpreter consumers"])
        elif path.startswith("crates/script/"):
            selected.update(["aoww-script", "aoww-script-ops", "aoww-navy", "aoww-data", "aoww-tactics", "aoww-operatives", "aoww-air-service", "aoww-world", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "parser and navy/data/simulation/application consumers"])
        elif path.startswith("crates/assets/"):
            selected.update(["aoww-assets", "aoww"])
            reasons.append([path, "asset loaders and desktop"])
        elif path.startswith("crates/profile/"):
            selected.update(["aoww-profile", "aoww-core", "aoww"])
            reasons.append([path, "runtime instrumentation and simulation consumers"])
        elif path.startswith("crates/audio/"):
            selected.update(["aoww-audio", "aoww"])
            reasons.append([path, "audio engine and desktop"])
        elif path.startswith("crates/mount/"):
            selected.update(["aoww-mount", "aoww-core", "aoww"])
            reasons.append([path, "content mounting and simulation consumers"])
        elif path.startswith("crates/data/"):
            selected.update(["aoww-data", "aoww-air-service", "aoww-world", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "data, aircraft-service tests and simulation/application consumers"])
        elif path.startswith("crates/navy/"):
            selected.update(["aoww-navy", "aoww-world", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "navy and simulation consumer"])
        elif path.startswith("crates/diplomacy/"):
            selected.update(["aoww-diplomacy", "aoww-world", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "diplomacy rules, subject and world-tension state, and simulation/application consumers"])
        elif path.startswith("crates/country/"):
            selected.update(["aoww-country", "aoww-sim-intel", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "per-country focus/decision/mission/research/politics/pool/doctrine/experience/tech-sharing state and simulation/application consumers"])
        elif path.startswith("crates/logistics/"):
            selected.update(["aoww-logistics", "aoww-economy", "aoww-intel", "aoww-world", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "logistics state (named equipment lots, equipment kinds), economy equipment designs, intelligence preparation bills, and simulation/application consumers"])
        elif path.startswith("crates/intel/"):
            selected.update(["aoww-intel", "aoww-logistics", "aoww-world", "aoww-sim-intel", "aoww-core", "aoww"])
            reasons.append([path, "intelligence rules and state, and simulation/application consumers"])
        elif path.startswith("crates/economy/"):
            selected.update(["aoww-economy", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-core", "aoww"])
            reasons.append([path, "economy rules and trade state, and simulation/application consumers"])
        elif path.startswith("crates/rules/"):
            selected.update(["aoww-rules", "aoww-sim-intel", "aoww-sim-naval-air", "aoww-sim-land", "aoww-core", "aoww"])
            reasons.append([path, "pure rules and simulation/application consumers"])
        elif path.startswith("crates/air-combat/"):
            selected.update(["aoww-air-combat", "aoww-world", "aoww-sim-naval-air", "aoww-core", "aoww"])
            reasons.append([path, "air combat leaf and simulation/application consumers"])
        elif path.startswith("crates/tactics/"):
            selected.update(["aoww-tactics", "aoww-world", "aoww-sim-naval-air", "aoww-sim-land", "aoww-core", "aoww"])
            reasons.append([path, "tactics leaf and simulation/application consumers"])
        elif path.startswith("crates/operatives/"):
            selected.update(["aoww-operatives", "aoww-sim-intel", "aoww-core", "aoww"])
            reasons.append([path, "operative recruitment leaf and simulation/application consumers"])
        elif path.startswith("crates/air-service/"):
            selected.update(["aoww-air-service", "aoww-sim-economy", "aoww-sim-naval-air", "aoww-sim-land", "aoww-core", "aoww"])
            reasons.append([path, "aircraft service leaf and simulation/application consumers"])
        elif path.startswith("crates/world/"):
            selected.update(["aoww-world", "aoww-sim-intel", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-naval-air", "aoww-sim-land", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "world state leaf and simulation/application consumers"])
        elif path.startswith("crates/sim-intel/"):
            selected.update(["aoww-sim-intel", "aoww-core", "aoww"])
            reasons.append([path, "intel simulation crate and core/application consumers"])
        elif path in {
            "crates/sim-economy/src/factory_capacity_tests.rs",
            "crates/sim-economy/src/production_line_tests.rs",
            "crates/sim-economy/src/queue_tests.rs",
        }:
            test_only.add("aoww-sim-economy")
            reasons.append([path, "economy unit tests only; run cargo economy-tests"])
        elif path.startswith("crates/sim-economy/"):
            selected.update(["aoww-sim-economy", "aoww-core", "aoww"])
            reasons.append([path, "economy simulation crate and core/application consumers"])
        elif path.startswith("crates/sim-politics/"):
            selected.update(["aoww-sim-politics", "aoww-core", "aoww"])
            reasons.append([path, "politics simulation crate and core/application consumers"])
        elif path.startswith("crates/sim-naval-air/"):
            selected.update(["aoww-sim-naval-air", "aoww-core", "aoww"])
            reasons.append([path, "naval/air simulation crate and core/application consumers"])
        elif path.startswith("crates/world-init/"):
            selected.update(["aoww-world-init", "aoww-core", "aoww"])
            reasons.append([path, "world initialization and core/application consumers"])
        elif path.startswith("crates/sim-personnel/"):
            selected.update(["aoww-sim-personnel", "aoww-core", "aoww"])
            reasons.append([path, "country and recruitment simulation"])
        elif path.startswith("crates/sim-land/"):
            selected.update(["aoww-sim-land", "aoww-core", "aoww"])
            reasons.append([path, "land simulation crate and core/application consumers"])
        elif path.startswith("crates/ai-api/"):
            selected.update(["aoww-ai-api", "aoww-sim-ai", "aoww-core", "aoww"])
            reasons.append([path, "shared planner interface and consumers"])
        elif path.startswith("crates/sim-ai/"):
            selected.update(["aoww-sim-ai", "aoww"])
            reasons.append([path, "desktop planner and application"])
        elif path.startswith("crates/commands/"):
            selected.update(["aoww-commands", "aoww-core", "aoww"])
            reasons.append([path, "command types and consumers"])
        elif path.startswith("crates/query-model/"):
            selected.update(["aoww-query-model", "aoww-query", "aoww"])
            reasons.append([path, "snapshot models and presentation consumers"])
        elif path.startswith("crates/query/"):
            selected.update(["aoww-query", "aoww"])
            reasons.append([path, "query and application"])
        elif path.startswith("crates/core/"):
            selected.update(["aoww-core", "aoww"])
            reasons.append([path, "core and application"])
        elif path.startswith("src/"):
            selected.add("aoww")
            reasons.append([path, "application"])
        else:
            selected.update(PACKAGES)
            reasons.append([path, "configuration or unknown input; review workspace compilation scope"])
    if "aoww-data" in selected:
        selected.update(["aoww-audio", "aoww-mount"])
    if "aoww-mount" in selected:
        selected.add("aoww-assets")
    if selected.intersection({"aoww-data", "aoww-save"}):
        selected.add("aoww-save-io")
    if selected.intersection({"aoww-country", "aoww-economy", "aoww-rules", "aoww-operatives", "aoww-air-service"}):
        selected.add("aoww-world")
    if "aoww-world" in selected:
        selected.update(["aoww-world-init", "aoww-sim-personnel", "aoww-ai-api", "aoww-sim-ai"])
    if selected.intersection({"aoww-world", "aoww-sim-intel", "aoww-sim-naval-air"}):
        selected.add("aoww-commands")
    if "aoww-world" in selected:
        selected.add("aoww-query-model")
    if selected.intersection({"aoww-query-model", "aoww-commands", "aoww-sim-economy", "aoww-sim-politics", "aoww-sim-land"}):
        selected.add("aoww-query")
    # Use the architecture graph to close gaps in hand-selected consumer lists.
    from check_architecture import LEAF_EDGES, DOWNSTREAM_EDGES
    edges = {**LEAF_EDGES, **DOWNSTREAM_EDGES}
    pending = set(selected)
    visited = set()
    while pending:
        dependency = pending.pop()
        visited.add(dependency)
        pending.update(pkg for pkg, deps in edges.items() if dependency in deps and pkg not in visited)
    selected.update(visited)
    # A test-only change does not add consumers to an unrelated production edit.
    selected.update(test_only)
    return {"packages": [p for p in PACKAGES if p in selected], "reasons": reasons,
            "plan_only": True, "commands": [], "not_run": NOT_RUN + ["compilation", "targeted tests"]}


def changed_paths(root, base):
    prefix = ["git", "-c", f"safe.directory={root.as_posix()}", "-C", str(root)]
    tracked = subprocess.check_output(prefix + ["diff", "--name-only", "-z", base], timeout=30).decode("utf-8")
    new = subprocess.check_output(prefix + ["ls-files", "--others", "--exclude-standard", "-z"], timeout=30).decode("utf-8")
    return sorted(set(filter(None, (tracked + new).split("\0"))))


def test_filter(value):
    if not value.strip() or value.lstrip().startswith("-"):
        raise argparse.ArgumentTypeError("--filter needs a nonempty test-name substring, not a test option")
    if re.search(r"[\x00-\x1f\x7f-\x9f\u2028\u2029]", value):
        raise argparse.ArgumentTypeError("--filter cannot contain control characters or line separators")
    return value


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    commands = p.add_subparsers(dest="mode")
    descriptions = {"dev": "compile only (default: aoww/gui)",
                    "targeted": "run only explicit test-name filters in one package",
                    "core": "alias: dev --package aoww-core",
                    "pdx": "alias: dev --package aoww-script",
                    "navy": "alias: dev --package aoww-navy",
                    "plan": "print changed-file compilation scope; execute nothing",
                    "affected": "alias for plan; execute nothing"}
    for name, help_text in descriptions.items():
        command = commands.add_parser(name, help=help_text, description=help_text)
        command.add_argument("--root", default=str(Path(__file__).resolve().parents[1]))
        command.add_argument("--dry-run", action="store_true", help="print exact command arguments and skipped work; execute nothing")
        command.add_argument("--build-dir", help="literal Cargo intermediate directory; claim a new/empty or already owned path (plan never claims)")
        command.add_argument("--out", default=None, help="evidence parent (default: a fresh batch below target/validation/iterate); existing OUT/mode is refused")
        if name in {"plan", "affected"}:
            command.add_argument("--base", default="HEAD", help="Git diff base (default: HEAD)")
            continue
        command.add_argument("--package", choices=PACKAGES)
        features = command.add_mutually_exclusive_group()
        features.add_argument("--features", default=None, help="explicit Cargo features (dev and synthetic targeted aoww default to gui, Core --tests to test-support, synthetic Core targeted to default,test-support, Mount tests to original-data); targeted long native tests also require --real-data --data PATH --features slow-tests")
        features.add_argument("--headless", action="store_true", help="disable default/gui features")
        command.add_argument("--profile", choices=("iterate", "fast"), default="iterate")
        command.add_argument("--jobs", type=int, choices=(16,), default=16, help="Cargo jobs: fixed at 16")
        command.add_argument("--timeout", type=float, default=3600, help="seconds per build/discovery/test process; queue wait is separate")
        if name in {"dev", "core", "pdx", "navy"}:
            command.add_argument("--tests", action="store_true", help="check library/test code only; execute no runtime tests")
            command.add_argument("--parallel-frontend", action=argparse.BooleanOptionalAction,
                                 help="use isolated rustc -Z threads=16 (default except App, Core, Query, query-model and sim-ai test checks)")
        if name == "targeted":
            selection = command.add_mutually_exclusive_group(required=True)
            selection.add_argument("--filter", type=test_filter, action="append", help="test-name substring; repeat for one OR-filtered run; requires --package")
            selection.add_argument("--suite", choices=SUITES, help="explicit small synthetic suite; infers package")
            command.add_argument("--link-mode", choices=("default", "fast", "edit"), default="default",
                                 help="Windows MSVC integration tests only: fast uses rust-lld, edit also disables code folding and dead stripping")
            command.add_argument("--test", dest="core_target", metavar="TARGET", choices=sorted(CORE_TEST_SOURCES),
                                 help="one Core integration target (e.g. cache_contracts) with --package aoww-core --filter")
            command.add_argument("--core-opt0", action="store_true", help="opt-in Core package codegen opt0 for commands/economy/script/recruitment/rail-cache/sea-supply/nav-cache/air-cache synthetic suites only; keeps the default profile unchanged")
            command.add_argument("--real-data", action="store_true", help="enable real-data-tests for the selected filters; requires --data; long tests additionally need --features slow-tests")
            command.add_argument("--data", help="game-data directory for explicitly selected real-data tests")
            command.add_argument("--test-threads", type=int, default=1,
                                 help=f"libtest threads (capped at {MAX_REAL_DATA_TEST_THREADS} with --real-data)")
            command.add_argument("--rayon-threads", type=int, default=2)
    return p



def evidence_directory(root, args):
    """Choose a prospective path without following links or creating anything."""
    parent = Path(args.out) if args.out is not None else Path("target/validation/iterate") / f"{time.time_ns()}-{uuid.uuid4().hex}"
    if not parent.is_absolute():
        parent = root / parent
    return parent.absolute() / args.mode


def cargo_commands(args):
    """Build commands from explicit choices, never from changed-file selection."""
    check_tests = getattr(args, "tests", False)
    if check_tests and args.mode not in {"dev", "core", "pdx", "navy"}:
        raise ValueError("--tests is only supported for dev/core/pdx/navy compilation checks")
    suite = SUITES.get(getattr(args, "suite", None))
    package = args.package or (suite[0] if suite else {"core": "aoww-core", "pdx": "aoww-script", "navy": "aoww-navy"}.get(args.mode, "aoww"))
    query_contracts = package == "aoww-query" and args.mode == "targeted"
    if query_contracts:
        package = "aoww"
    features = args.features
    if args.headless or (query_contracts and features is None):
        features = ""
    elif features is None and package == "aoww-mount" and (
        check_tests or (args.mode == "targeted" and not args.real_data)
    ):
        # The cache tests exercise original-data code on temporary synthetic trees.
        features = "original-data"
    elif features is None and package == "aoww-query" and check_tests:
        # Match the feature set used by the App's integration tests.
        features = "default,test-support"
    elif features is None and package == "aoww-core" and (
        check_tests or (args.mode == "targeted" and not args.real_data and not args.core_opt0)
    ):
        # Match cargo logic-tests and the Core integration test fingerprint.
        features = "default,test-support"
    elif features is None:
        # Reuse the App test executable built by quick legacy. Explicit features,
        # headless and native data runs keep their own configurations.
        app_gui = args.mode == "dev" or (args.mode == "targeted" and not args.real_data)
        features = "gui" if app_gui and package in {"aoww", "aoww-assets"} else ""
    features = [f for f in features.replace(",", " ").split() if f]
    if args.mode == "targeted" and args.real_data:
        # Keep short native iterations on the standard core feature variant.
        # Long simulations require an additional explicit feature opt-in.
        features += ["real-data-tests"]
    features = sorted(set(features))
    command = ["cargo", "test" if args.mode == "targeted" else "check", "--locked", "--offline",
               "--profile", args.profile, "--jobs", "16", "--package", package, "--no-default-features"]
    if getattr(args, "core_opt0", False):
        if package != "aoww-core" or args.profile != "iterate" or features or not suite:
            raise ValueError("--core-opt0 requires an iterate Core synthetic --suite (commands/economy/script/recruitment/rail-cache/sea-supply/nav-cache/air-cache), without features or real data")
        command += ["--config", "profile.iterate.package.aoww-core.opt-level=0"]
    core_target = getattr(args, "core_target", None)
    if core_target and (args.suite or package != "aoww-core"):
        raise ValueError("--test requires --package aoww-core and --filter")
    if args.mode == "targeted" and args.suite in CORE_SUITE_TARGETS:
        core_target = CORE_SUITE_TARGETS[args.suite]
    if args.mode == "targeted" and package == "aoww-core" and not core_target:
        core_target = "core_runtime"
    if core_target:
        # Share the testkit with Cargo aliases, retaining explicit native features.
        required = {"test-support"}
        if args.core_opt0 or (args.features is None and not args.headless):
            required.add("default")
        features = sorted(required.union(features))
    if features:
        command += ["--features", ",".join(features)]
    if args.mode == "targeted":
        integration = core_target or ("query_contracts" if query_contracts else None)
        target = ["--test", integration] if integration else ["--lib"]
        link_mode = getattr(args, "link_mode", "default")
        if link_mode != "default":
            if not integration:
                raise ValueError("--link-mode fast/edit requires a single integration target")
            if sys.platform != "win32":
                raise ValueError("--link-mode fast/edit requires Windows MSVC")
            # Keep Cargo features and all dependency fingerprints identical.
            # Cargo rustc emits the test executable without invoking the harness.
            command[1] = "rustc"
            flags = ["-C", "linker=rust-lld"]
            if link_mode == "edit":
                flags += ["-C", "link-arg=/OPT:NOICF,NOREF", "-C", "link-arg=/DEBUG:NONE"]
            return package, features, [command + target + ["--message-format=json", "--", *flags]]
        return package, features, [command + target + ["--no-run", "--message-format=json"]]
    if check_tests:
        command += ["--lib", "--tests", "--message-format=json"]
    return package, features, [command]


def checked_test_artifacts(log):
    """Require Cargo evidence that test code was checked without an executable."""
    events = [json.loads(line) for line in Path(log).read_text(encoding="utf-8").splitlines() if line.strip()]
    if not all(isinstance(event, dict) for event in events):
        raise ValueError("test check requires Cargo JSON objects")
    finished = [event for event in events if event.get("reason") == "build-finished"]
    if len(finished) != 1 or finished[0].get("success") is not True:
        raise ValueError("test check requires one successful Cargo build-finished event")
    artifacts = [event for event in events if event.get("reason") == "compiler-artifact"
                 and isinstance(event.get("profile"), dict) and event["profile"].get("test") is True]
    if not artifacts or any(event.get("executable") is not None
                            or not isinstance(event.get("target"), dict)
                            or not isinstance(event.get("features"), list)
                            or not isinstance(event.get("filenames"), list) or not event["filenames"]
                            for event in artifacts):
        raise ValueError("test check requires test compiler-artifacts without executables")
    return [{key: event[key] for key in ("target", "features", "profile", "filenames")} for event in artifacts]


def listed_tests(output):
    return sorted(set(re.findall(r"^(.+): test\r?$", output, re.M)))


def effective_test_threads(args):
    """Cap test threads for heavy real-data suites to avoid Rayon pool oversubscription."""
    if getattr(args, "real_data", False):
        return min(args.test_threads, MAX_REAL_DATA_TEST_THREADS)
    return args.test_threads


def targeted(args, root, out, env, package, build_command):
    """Build once, preflight each selector, then run the deduplicated union once."""
    out.mkdir(parents=True, exist_ok=True)
    filters = list(SUITES[args.suite][1] if args.suite else dict.fromkeys(args.filter))
    evidence = {"state": "FAIL", "filters": filters, "suite": args.suite,
                "evidence_directory": str(out), "temporary_directory": str(out / "tmp"),
                "build_dir": build_paths.select_build_dir(root, getattr(args, "build_dir", None), environ=env),
                "core_opt0": getattr(args, "core_opt0", False),
                 "per_filter": {}, "selected_names": [], "processes": []}

    integration = build_command[build_command.index("--test") + 1] if "--test" in build_command else None
    evidence.update(package=package, target=integration or "lib", **batch_report.metadata(build_command, env))

    def process(command, name):
        try:
            result = v.measured(command, root, out, name, env=env, timeout=args.timeout)
        except (TimeoutError, subprocess.TimeoutExpired) as error:
            # measured persists its failure record before raising. Keep this
            # phase in the selection's process/timing evidence as well.
            try:
                result = json.loads((out / f"{name}.process.json").read_text(encoding="utf-8"))
                if not isinstance(result, dict):
                    raise ValueError("process record is not an object")
            except (OSError, ValueError):
                result = {"command": list(map(str, command)), "duration_seconds": 0,
                          "timing_unavailable": True}
            result.update(phase=name, state="FAIL", error=f"{type(error).__name__}: {error}")
            evidence["processes"].append(result)
            print(json.dumps(result), flush=True)
            raise
        result["phase"] = name
        evidence["processes"].append(result)
        print(json.dumps(result), flush=True)
        if result["exit_code"]:
            raise ValueError(f"{name} failed (exit {result['exit_code']}); see raw logs")
        return "\n".join((out / f"{name}{suffix}").read_text(encoding="utf-8", errors="replace")
                         for suffix in (".stdout.log", ".stderr.log"))

    try:
        process(build_command, "cargo-1")
        artifact = v.cargo_artifact(out / "cargo-1.stdout.log", "test", root, integration or package)
        if integration:
            target = artifact["target"]
            expected = (root / INTEGRATION_SOURCES[integration]).resolve()
            if target.get("kind") != ["test"] or Path(target.get("src_path", "")).resolve() != expected:
                raise ValueError(f"expected the {integration} integration executable")
        if getattr(args, "core_opt0", False):
            evidence["core_artifact"] = {"opt_level": artifact["profile"].get("opt_level"),
                                         "features": artifact.get("features")}
            expected_features = ["builtin-ai", "default", "test-support"] if integration else []
            if artifact["profile"].get("opt_level") != "0" or artifact.get("features") != expected_features:
                raise ValueError(f"--core-opt0 expected an opt0 Core test artifact with features {expected_features}")
        binary = artifact["executable"]
        evidence["binary"] = binary
        evidence["features"] = artifact.get("features", evidence["features"])
        list_command = v.test_discovery_command(binary, filters, exact=bool(args.suite), ignored=False, allow_all=False)
        ignored_command = v.test_discovery_command(binary, filters, exact=bool(args.suite), ignored=True, allow_all=False)
        available = set(listed_tests(process(list_command, "list-tests")))
        ignored = set(listed_tests(process(ignored_command, "list-ignored")))
        if not ignored <= available:
            raise ValueError("ignored discovery disagrees with the scoped test listing")
        selected = set()
        invalid = []
        for selector in filters:
            matches = sorted(name for name in available if (name == selector if args.suite else selector in name))
            runnable = sorted(set(matches) - ignored)
            evidence["per_filter"][selector] = {"matches": matches, "runnable": runnable,
                                               "ignored": sorted(set(matches) & ignored)}
            if not runnable:
                invalid.append(selector)
            selected.update(runnable)
        evidence["selected_names"] = sorted(selected)
        if invalid:
            raise ValueError(f"filters matched no runnable tests: {invalid!r}")
        # Exact discovered names avoid ignored cases and any accidental expansion.
        test_threads = effective_test_threads(args)
        evidence["test_threads"] = test_threads
        command = [binary, *sorted(selected), "--exact", f"--test-threads={test_threads}"]
        evidence["run_command"] = command
        # Keep local selections portable to Windows' 32767 UTF-16 command-line
        # limit, with room for quoting/launcher differences. Never split runs or
        # silently fall back to a broader selector.
        command_units = len(subprocess.list2cmdline(command).encode("utf-16-le")) // 2 + 1
        if command_units > 30000:
            raise ValueError(f"selected test command is too large ({command_units} UTF-16 units); "
                             "use narrower --filter values or an explicit small --suite")
        output = process(command, "tests-1")
        if not v.test_output_ok(output, expected=len(selected), expected_ignored=0):
            raise ValueError("selected tests did not all pass with zero ignored tests; see raw logs")
        evidence["state"] = "PASS"
    except (ValueError, OSError, TimeoutError, subprocess.TimeoutExpired, KeyboardInterrupt) as error:
        evidence["error"] = f"{type(error).__name__}: {error}"
        raise
    finally:
        evidence["timings_seconds"] = {
            phase: sum(p.get("duration_seconds", 0) for p in evidence["processes"]
                       if p["phase"] in names)
            for phase, names in {"build": {"cargo-1"}, "discovery": {"list-tests", "list-ignored"},
                                 "execution": {"tests-1"}}.items()}
        v.write_json(out / "selection.json", evidence)


def parallel_frontend_env(root, env, build_dir):
    """Enable rustc's parallel frontend for check-only modes in an isolated target dir."""
    overrides = {"RUSTC_BOOTSTRAP": "1"}
    existing_flags = env.get("RUSTFLAGS", "").strip()
    if "-Z threads=" not in existing_flags and "-Zthreads=" not in existing_flags:
        flag = f"-Z threads={PARALLEL_FRONTEND_THREADS}"
        overrides["RUSTFLAGS"] = f"{existing_flags} {flag}".strip()
    external = build_dir["environment_value"] or build_paths.local_build_dir(root)
    if external is not None:
        overrides["CARGO_BUILD_BUILD_DIR"] = os.path.join(external, build_paths.CHECK_CACHE)
    elif "CARGO_TARGET_DIR" not in env:
        # Without a configured location, keep intermediates with this isolated target.
        overrides["CARGO_BUILD_BUILD_DIR"] = str(root / "target" / build_paths.CHECK_CACHE)
    if "CARGO_TARGET_DIR" not in env and build_dir["environment_value"] is None:
        overrides["CARGO_TARGET_DIR"] = str(root / "target" / build_paths.CHECK_CACHE)
    return overrides


def main(argv=None):
    p = parser()
    argv = list(sys.argv[1:] if argv is None else argv)
    # No mode selects the daily compile path; also allow iterate.py --dry-run.
    if not argv or argv[0].startswith("-") and argv[0] not in {"-h", "--help"}:
        argv.insert(0, "dev")
    args = p.parse_args(argv)
    root = Path(args.root).resolve()
    if args.mode == "targeted":
        if not args.suite and not args.package:
            p.error("targeted --filter requires --package")
        if args.suite and args.package and args.package != SUITES[args.suite][0]:
            p.error("--package conflicts with the selected suite")
        if args.suite and (args.real_data or args.features):
            p.error("synthetic suites use no features or real data; use explicit --filter instead")
        if args.real_data != bool(args.data):
            p.error("use --real-data and --data together for targeted real-data tests")
        if min(args.test_threads, args.rayon_threads) < 1:
            p.error("test and Rayon thread counts must be positive")
    try:
        if args.mode in {"plan", "affected"}:
            plan = impacted(changed_paths(root, args.base))
            plan["build_dir"] = build_paths.select_build_dir(root, args.build_dir, environ=os.environ)
            evidence = evidence_directory(root, args)
            plan.update(evidence_directory=str(evidence), temporary_directory=str(evidence / "tmp"),
                        environment={"TMP": str(evidence / "tmp"), "TEMP": str(evidence / "tmp")})
            print(json.dumps(plan, ensure_ascii=True), flush=True)
            return 0
        if args.timeout <= 0:
            p.error("--timeout must be positive")
        package, features, commands = cargo_commands(args)
        # Cargo accepts dependency-qualified features; retain those arguments
        # while applying the same native-data policy to their feature suffix.
        feature_names = {feature.rsplit("/", 1)[-1] for feature in features}
        if {"real-data-tests", "slow-tests"}.intersection(feature_names) and not getattr(args, "real_data", False):
            p.error("real-data-tests/slow-tests belong to targeted --real-data --data, not daily compilation")
        env = os.environ.copy()
        env["CARGO_BUILD_JOBS"] = "16"
        # The iterate profile now enables incremental compilation for the main
        # worktree; drop any inherited override so the profile decides, and
        # keep the cache bounded with scripts/trim_incremental.py.
        env.pop("CARGO_INCREMENTAL", None)
        env.pop("AOWW_DATA_DIR", None)
        env.pop("AOWW_PACK", None)
        env.pop("AOWW_PACKS_DIR", None)
        env.pop("AOWW_REQUIRE_DATA", None)
        build_dir = build_paths.select_build_dir(root, args.build_dir, environ=env)
        if build_dir["environment_value"] is not None:
            env["CARGO_BUILD_BUILD_DIR"] = build_dir["environment_value"]
        out = evidence_directory(root, args)
        tmp = out / "tmp"
        environment = {"CARGO_BUILD_JOBS": "16", "TMP": str(tmp), "TEMP": str(tmp)}
        if args.mode in CHECK_MODES:
            shared_test_check = args.tests and package in {"aoww-sim-ai", "aoww-commands", "aoww-core", "aoww-query-model", "aoww-query", "aoww"}
            parallel = args.parallel_frontend if args.parallel_frontend is not None else not shared_test_check
            if parallel:
                environment.update(parallel_frontend_env(root, env, build_dir))
        if args.mode == "targeted":
            environment["RAYON_NUM_THREADS"] = str(args.rayon_threads)
            if args.real_data:
                environment.update(AOWW_DATA_DIR=str(Path(args.data).resolve()), AOWW_REQUIRE_DATA="1")
        env.update(environment)
        plan = {"mode": args.mode, "packages": [package], "features": features,
                "profile": args.profile, "plan_only": args.dry_run, "cwd": str(root),
                "commands": commands, "environment": environment,
                "build_dir": build_dir, "evidence_directory": str(out), "temporary_directory": str(tmp),
                "unset_environment": [name for name in ("CARGO_INCREMENTAL", "AOWW_DATA_DIR", "AOWW_REQUIRE_DATA") if name not in environment],
                "not_run": NOT_RUN + (["all tests"] if args.mode != "targeted" else ["unselected tests"])}
        if getattr(args, "tests", False):
            plan.update(scope="test-code compilation only", runtime_tests_executed=0)
            plan["not_run"] += ["runtime tests"]
        if args.mode == "targeted":
            plan["core_opt0"] = args.core_opt0
            plan["test_threads"] = effective_test_threads(args)
            plan.update(filters=list(SUITES[args.suite][1] if args.suite else args.filter), suite=args.suite,
                        slow_tests="enabled explicitly" if "slow-tests" in feature_names else "not enabled; long native tests require --features slow-tests; ignored-only selectors fail",
                        discovery="list scoped matching tests and scoped ignored tests; require runnable matches per filter",
                        execution="one exact-name OR run of the discovered runnable union")
        if args.dry_run:
            plan["not_run"] += ["compilation", "targeted tests", "resource lane acquisition"]
        print(json.dumps(plan, ensure_ascii=True), flush=True)
        if args.dry_run:
            return 0
        if args.mode == "targeted" and args.real_data and not (Path(args.data) / "map/definition.csv").is_file():
            raise ValueError("missing runtime game data map/definition.csv")
        # Atomic reservation rejects files, directories, broken links, and a
        # concurrent invocation that won the same explicit OUT/mode name.
        out.mkdir(parents=True, exist_ok=False)
        tmp.mkdir()
        with v.heavy_lane(v.resource_directory(root), 1800):
            if build_dir["source"] == "cli":
                build_paths.claim_build_dir(root, build_dir["value"])
            if args.mode == "targeted":
                targeted(args, root, out, env, package, commands[0])
                commands = []
            for index, command in enumerate(commands, 1):
                check = None
                if getattr(args, "tests", False):
                    check = {"state": "FAIL", "scope": "test-code compilation only",
                             "runtime_tests_executed": 0, "not_run": ["runtime tests", "full acceptance"]}
                try:
                    result = v.measured(command, root, out, f"cargo-{index}", env=env, timeout=args.timeout)
                    if check is not None:
                        check["process"] = result
                        if result["exit_code"] == 0:
                            if result.get("state") != "PASS":
                                raise ValueError("test check process did not report PASS")
                            check["artifacts"] = checked_test_artifacts(out / f"cargo-{index}.stdout.log")
                            check["state"] = "PASS"
                finally:
                    if check is not None:
                        v.write_json(out / "test-check.json", check)
                print(json.dumps(result), flush=True)
                if result["exit_code"]:
                    return result["exit_code"]
        print("Selected test commands completed; no full acceptance was run." if args.mode == "targeted"
              else "Compilation completed; no tests or full acceptance were run.")
        return 0
    except (ValueError, OSError, subprocess.CalledProcessError, subprocess.TimeoutExpired, TimeoutError, KeyboardInterrupt) as error:
        print(f"iterate: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
