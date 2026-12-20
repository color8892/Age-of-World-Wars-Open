# Public core contracts

This integration target links the normal core library with `test-support`; it does not compile the core unit-test harness or include production Rust source files.

Run `python scripts/aoww.py quick --suite contracts --jobs 16 --offline` for these 31 tests. This narrower run excludes App/GUI tests, private condition dispatch, worker-panic internals, and private journal and file sealing checks. `python scripts/aoww.py quick` defaults to `--suite legacy` and retains their original quick coverage plus these contracts. Neither mode substitutes for the full regression suite.

Each module selector must execute at least its extracted test count (commands 2, codec 24, save_boundary 2, runtime 3); Cargo failure, no matches, or a reduced count fails the run.

## Extraction membership

Extracted test function names are preserved; the two UTF-8 contracts are new. The old public tests are removed from their unit-test modules; private tests and helpers stay there. Existing journal tests exercise private serialized sections and stay in the legacy suite; no internal API is exposed for this target.
The World load boundary also checks a malformed UTF-8 flag key inside a valid current Header and container, and requires the destination World's bytes to remain unchanged.

| Original source | New integration selector |
| --- | --- |
| `crates/core/src/save_integrity_tests.rs` | `codec::vec_overcount_does_not_become_a_shorter_successful_list` |
| `crates/core/src/save_integrity_tests.rs` | `codec::vec_rejects_every_truncation_of_a_literal_payload` |
| `crates/core/src/save_integrity_tests.rs` | `codec::wider_elements_still_reject_truncated_bodies` |
| `crates/core/src/save_integrity_tests.rs` | `codec::vec_rejects_nonzero_and_huge_counts_at_eof` |
| `crates/core/src/save_integrity_tests.rs` | `codec::deque_rejects_nonzero_and_huge_counts_at_eof` |
| `crates/core/src/save_integrity_tests.rs` | `codec::set_rejects_nonzero_and_huge_counts_at_eof` |
| `crates/core/src/save_integrity_tests.rs` | `codec::numeric_map_rejects_nonzero_and_huge_counts_at_eof` |
| `crates/core/src/save_integrity_tests.rs` | `codec::boolean_map_rejects_nonzero_and_huge_counts_at_eof` |
| `crates/core/src/save_integrity_tests.rs` | `codec::string_list_map_rejects_nonzero_and_huge_counts_at_eof` |
| `crates/core/src/save_integrity_tests.rs` | `codec::flag_map_rejects_nonzero_and_huge_counts_at_eof` |
| `crates/core/src/save_integrity_tests.rs` | `codec::valid_vec_keeps_trailing_fields_and_current_version_header` |
| `crates/core/src/save_integrity_tests.rs` | `codec::empty_collections_at_eof_remain_valid` |
| `crates/core/src/save_integrity_tests.rs` | `codec::valid_collection_bytes_match_independent_literals` |
| `crates/core/src/save_integrity_tests.rs` | `codec::nested_string_list_overcount_is_not_swallowed_by_its_map` |
| `crates/core/src/save_integrity_tests.rs` | `codec::resource_rows_reject_count_at_eof_before_clearing_existing_rows` |
| `crates/core/src/save_integrity_tests.rs` | `codec::fixed_country_lengths_are_still_checked_before_replacement` |
| `crates/core/src/save_integrity_tests.rs` | `codec::matching_fixed_count_with_missing_payload_is_not_accepted` |
| `crates/core/src/save_integrity_tests.rs` | `codec::checked_count_preserves_the_first_failure` |
| `crates/core/src/save_unit_tests.rs` | `codec::battle_plan_saveable_round_trips_all_line_kinds_and_fields` |
| `crates/core/src/save_unit_tests.rs` | `codec::peace_pending_saveable_validates_limited_pairs_on_write_and_read` |
| `crates/core/src/save_unit_tests.rs` | `codec::roster_leader_and_global_flag_round_trip_via_save_codecs` |
| New public codec contract | `codec::empty_fixed_list_preserves_the_following_field` |
| New public codec contract | `codec::invalid_utf8_strings_fail_without_changing_destination` |
| New public codec contract | `codec::valid_chinese_string_round_trips_with_current_header_and_trailing_field` |
| `crates/core/src/sim/command_result_tests.rs` | `commands::player_command_entry_preserves_full_save_bytes_when_preflight_rejects` |
| `crates/core/src/sim/command_result_tests.rs` | `commands::command_batch_preserves_error_indexes_and_continues_later_valid_commands` |
| `crates/core/src/save.rs` | `save_boundary::load_distinguishes_missing_file_from_invalid_content_without_changing_world` |
| New public save boundary contract | `save_boundary::a_save_continues_the_same_game_over_a_fresh_or_an_already_played_world` |
| `crates/core/src/sim/tests_land.rs` | `runtime::synthetic_war_is_deterministic_across_thread_counts` |
| `crates/core/src/sim/tests_land.rs` | `runtime::a_world_saved_mid_war_simulates_identically_after_loading` |
| New public runtime contract | `runtime::synthetic_worlds_match_one_and_eight_threads_every_day` |

The legacy `save::` selector retains the private file sealing checks; `sim::command_result_tests::` retains raw dispatch and diagnostic formatting checks. Domain-specific handler signatures now reject cross-domain calls at compile time, replacing the obsolete runtime wrong-domain case. The two former standalone runtime selectors now belong to `runtime::` here. The moved tests retain their behavioral assertions; the trailing numeric field uses the public `Saveable::state` entry point to the same codec.
