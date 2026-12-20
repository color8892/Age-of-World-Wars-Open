# Development, Build and Final Acceptance

The current version and validation scope are in [current status](current-status.md); each section describes the rules, operations and explicit limitations. In development only the current save format is accepted; descriptions of older versions are historical, and historical test results are not current acceptance.

- [Commit conventions](#commits)
- [Daily development and candidate final acceptance](#validation)
- [Single-player acceptance checklist (T13)](#acceptance-t13)
- [Windows build and test speed](#windows-build-speed)
- [Simulation and performance comparison](#performance)
- [Change-directed tests, checkpoint replay and background runs](simulation-workflow.md)

For script conditions, effect branches, argument binding and ordered array edits, run
`cargo test --locked --profile iterate --no-default-features -p aoww-script-ops --lib`.
This links only the small interpreter operations and parser. For production
changes, smoke also exercises Core's script array and scripted effect contracts.
Changes to flow.rs also select Core's condition dispatch tests. Editing
evaluation.rs or numeric.rs runs the variable, condition, script runtime,
array and effect checks as well.
For supply network changes, smoke selects the logistics and maritime contracts
plus the cache dependency and ground allocation tests. The complete workspace
gate remains available via `python scripts/aoww.py accept`.

<a id="commits"></a>

## Commit conventions

The aim is that a regression can be traced to a single rule, so that `git bisect` and revert do not drag along unrelated changes.

- **One rule per commit.** New rules, rule fixes, refactors, performance work and documentation are each committed separately. Multiple rules in the same batch are split into multiple commits rather than squashed into one.
- **Rule commits come with behaviour tests.** Tests must follow the path that a player or the daily advance would take (commands, `step_day`, script effects), and verify the result together with the save/load round-trip. Do not merely set a field and read it back. Where a synthetic world can express the test, do not write only real-data tests (see [synthetic backdrop](#synthetic-backdrop)).
- **Refactors and performance commits do not change results.** The message must state the bit-for-bit identity evidence (probe, checksum or 1/8-thread comparison).
- **Save-format version bumped once per change set.** If several commits in the same PR change persistent state, `VERSION` is bumped only once, at the end. Do not bump a version for every small change within a day.
- **Messages state first which rule changed and why.** Counts, checksums and timings go in the later part of the message or in the validation receipt, not in the title.
- **PRs follow [.github/pull_request_template.md](../.github/pull_request_template.md)** and list the rules, the tests and the NOT_RUN items.

<a id="validation"></a>

## Daily development and candidate final acceptance

Desktop builds install the AI planner in the application entry point. Standalone Core and Query builds use the built-in planner by default.

Use `cargo query-check` for the two independent query libraries. Run `cargo query-tests` for the headless application contracts in `tests/query_contracts`. A targeted `--package aoww-query --filter ...` selects this same executable. Add `--features real-data-tests` to `cargo query-tests` for local data coverage. Use `cargo country-tests` for country registration. Query and query-model test checks share the standard cache unless you request `--parallel-frontend`.

Run `cargo model-tests` for scorecard changes and `cargo parser-tests` for state history or war goal parsing. Use `cargo app-tests` for the App and audio libraries with the workspace GUI and accessibility features.

Use `cargo command-tests` for command diagnostics and `cargo model-tests` for choice validation. Run `cargo query-tests` to cover the live rule adapters. For the standalone logistics scenarios, use `cargo logistics-tests`. The full `cargo core-contracts` alias includes this target.

Run `cargo audio-tests` for catalog, decoding and mixer changes. Use `cargo mount-tests` for synthetic cache publication and fingerprint tests. Government, designer and production panel changes can start with `cargo query-check` and `cargo model-tests`.

For AI construction changes, use `cargo ai-check` and `cargo ai-tests` before rebuilding the desktop. Run `python scripts/aoww.py targeted --suite ai-build` for the five construction regressions with recorded evidence.

Run `python scripts/aoww.py desktop -- play --pack own` to build and launch with the same linker and features as `cargo desktop-fast`. Run `cargo sim-contracts -- script_arrays:: script_effects::` for the extracted script contracts.

For an incremental Windows desktop build with installed data, run `cargo desktop-fast`. It uses the bundled rust-lld only for the final executable and keeps the normal iterate library cache. The output is `target/iterate/aoww.exe`, shared with other iterate builds.

All development and validation tools are entered through `python scripts/aoww.py <subcommand>`: `dev`, `core`, `targeted` and `plan` (compilation and targeted tests), `quick` (fast synthetic regression), `check` (architecture, document links, ruff/mypy for `scripts/` and `git diff --check`), `validate build|test|exec|snapshot|full` (formal receipts), `accept` (candidate final acceptance), `clean`, and `trim` (temporary and incremental caches), `perf` (fast headless build plus `aoww bench` for performance experiments, see [performance experiments](#perf-experiments)), and `determinism` (runs `aoww bench` for the cases in [determinism_matrix.py](../scripts/determinism_matrix.py) at 1 and 8 threads and compares every checksum with `scripts/determinism_baseline.json`; it needs the local game data and a build with `--features original-data`; CI runs it as the `real-data-determinism` job on the [self-hosted runner](self-hosted-runner.md), with `--short` on pull requests and every case on pushes to master, and `--record` rewrites the baseline only after an intended change in results). Run it after any refactor that touches simulation code: unit tests did not catch a checked-cast panic that only the chaos run reached. The options of each subcommand are the same as in the original scripts; `python scripts/aoww.py <subcommand> --help` lists them. The original scripts can still be run directly.

The feature-graph pre-check is connected to build and full. Dependency qualifiers are not treated as root cfgs; Cargo tree only verifies the graph, while the formal artifact features are still checked. Currently the five full contexts (air-combat, tactics, Core, App and CLI) must pass the pre-check before the strict-first stages run. The original four-context study is kept in the feature pre-check.

Run `python scripts/aoww.py audit-tests` to check Rust source inclusion after moving tests. Add `--inventory` to list production files containing test attributes. Use `cargo sim-contracts selectable_missions::` for missions, `cargo sim-contracts raid_routes::` for raids and `cargo sim-contracts sea_route::` for navigation.

For Data or Navy unit tests, run `cargo test --locked --offline --profile iterate --no-default-features -p aoww-data --lib FILTER`, or the same with `-p aoww-navy`.

Use `cargo economy-tests queues::` or `python scripts/aoww.py targeted --suite queues` for training and construction queue rules.

Run `cargo economy-tests production_lines::` for retooling and `cargo equipment-tests production::` for admission, assignment and rollback.

Use `cargo economy-tests` for the economy simulation library or `cargo economy-tests factory_capacity::` for factory allocation rules.

Use `cargo diplomacy-tests` for the 38 synthetic diplomacy and autonomy tests. The Core contracts CI job includes these tests.

Run `cargo equipment-tests` for the equipment and market tests.

Core has no library unit tests. Cargo skips the library test executable by
default. Run `cargo core-tests` for the `core_runtime` integration target
with `test-support`. It lists 20 synthetic cases including two ignored
cases. With `--features real-data-tests` it lists 43 cases including seven
ignored cases. Both isolated long journeys retain their original names.
Use `cargo core-contracts` for full Core coverage. A plain
`cargo test -p aoww-core` omits targets that require `test-support`.

For a focused run after editing the moved tests, use `cargo industry-runtime equipment_conversion::`
or `cargo operations-runtime dlc_on_demand_tests::`. Cache comparisons in
`catalog_runtime::cache_mode_tests` require local game data. Run them with
`cargo catalog-runtime --features real-data-tests cache_mode_tests::`.

Run `cargo core-contracts` for all 37 Core integration targets, including command
display. Use `cargo data-contracts` for data loading. The following targets let
you edit and link one group at a time.

| Command | Coverage |
| --- | --- |
| `cargo cache-contracts` | Supply, intel, naval search, fleet fuel and aircraft models |
| `cargo inventory-contracts` | Equipment, refits, armour, licences and exercises |
| `cargo deployment-contracts` | Naval invasions, airborne deployment and air combat |
| `cargo army-runtime` | Army headquarters, movement, training and recruitment |
| `cargo catalog-runtime` | Map, save, game data, focus definitions and country AI |
| `cargo country-runtime` | Politics, diplomacy, leaders, laws and peace |
| `cargo industry-runtime` | Equipment, markets, buildings and issued equipment |
| `cargo operations-runtime` | Air support, fleets, air operations and naval AI |
| `cargo script-runtime` | Events, conditions, script variables and scopes |
| `cargo world-runtime` | Commands, production, trade and world simulation |

Use `cargo personnel-tests starting_armies::` for initial deployment
and `cargo personnel-tests training::` for queue ordering and removal.
Both commands skip Core. For daily recruitment, run `cargo army-runtime world_recruitment::`
and `cargo world-runtime training_equipment::`. Changes to the training queue
also select diplomacy, equipment and simulation contracts in `smoke`.

The CI Core job counts these ten targets together with `cargo core-tests`.
The contracts job covers the other 26. Both retain their original test floors.
Run `python scripts/aoww.py targeted --suite rail-cache` for a small synthetic
selection. The `nav-cache`, `sea-supply` and `air-cache` suites also run exact tests from
`cache_contracts`. The runner checks the Cargo target, test source, names
and ignored status before launching them. These four suites use the same
`default,test-support` features as other Core contracts.

To run one Core integration filter, select the Cargo target with `--test`.
The runner builds just that test binary, checks its source, lists runnable and
ignored matches and executes the runnable cases once. Omit `--test` to select
`core_runtime`, which also hosts the `script` and `recruitment` suites. For a data-dependent filter, add `--real-data --data "$env:AOWW_DATA_DIR"`.

```powershell
python scripts/aoww.py targeted --package aoww-core --test inventory_contracts --filter armor_classes_invalid_save_discriminant --rayon-threads 8
```

Use `cargo sim-contracts` for pack selection and occupation tests. These tests run in the Core contracts CI job. `cargo logic-tests` includes the test-support feature for compile checks.

For save file I/O, run `cargo save-io` to test integrity checks, staged writes and backup rotation independently of Core.

Daily development pauses the full regression and keeps every existing test.
Python 3.12+ and Rust 1.100.0 are required. Local Cargo uses **16 jobs** (the user's selected setting, lowered from 24 on 2026-11-21); hosted CI keeps **4 jobs**.

```powershell
python scripts/aoww.py dev
python scripts/aoww.py core --tests
python scripts/aoww.py dev --tests
python scripts/aoww.py dev --dry-run
python scripts/aoww.py targeted --package aoww --filter <name>
python scripts/aoww.py targeted --package aoww-core --test world_runtime --filter command_result_tests
cargo equipment-tests production::
python scripts/aoww.py targeted --package aoww-data --filter defines:: --filter occupation_identity:: --filter resources::
python scripts/aoww.py targeted --package aoww-data --filter technology_sharing:: --filter peace_data:: --filter license_data::
python scripts/aoww.py targeted --package aoww-data --filter aircraft_catalog:: --filter aircraft_design_draft:: --filter aircraft_design_validation:: --filter fingerprint::
python scripts/aoww.py targeted --package aoww-data --filter modifiers::
python scripts/aoww.py targeted --package aoww-rules --filter peace_quote::
python scripts/aoww.py targeted --suite commands
python scripts/aoww.py targeted --suite economy
python scripts/aoww.py targeted --suite supply
python scripts/aoww.py targeted --suite script
python scripts/aoww.py targeted --suite recruitment
python scripts/aoww.py targeted --suite tactics
python scripts/aoww.py targeted --suite air-combat
python scripts/aoww.py targeted --package aoww-tactics --filter land_tactics_ --real-data --data game-data
python scripts/aoww.py plan --base HEAD
python scripts/aoww.py affected --base HEAD
python scripts/aoww.py accept --dry-run
```

<a id="perf-experiments"></a>

**Performance experiments (2026-12-09).** `python scripts/aoww.py perf [--scale 1|20] [--threads N] [--scopes PREFIX,...] [--expect CHECKSUM]` builds the `fast` profile without the GUI (`--no-default-features --features real-data-tests`) and runs `aoww bench` with the runtime profile on, printing ms/day, the checksum and the slowest named scopes. After a one-line edit in `sim-naval-air` the build took 37 s, against 190 s for the GUI `fast` build and 242 s for the GUI `release` build (the GUI executable alone is 106 s of a 163 s `fast` build; the sim crates are 13 to 24 s each). Checksums equal `release` (1x chaos 5 days `d46b08cbffa0d441`); throughput is about 4% lower (8 threads 1166 against 1120 ms/day at 1x), so use it for relative A/B comparisons and `perf --release` for the numbers that are recorded. Other measured edit-to-result times for the same edit: `aoww.py dev` 8 s, core test build `--no-run` 59 s; the full real-data workspace test run is about 30 min (12 libtest threads). Measured split of that run (`target/validation/mc20-20261208/testtime/`): the core unit suite was 1,447 s of 1,731 s and one test, `ita_focus_event_produces_state_intel_and_holder_change_survives_header_one_eight` (64 simulated days on the real world, about 1,174 s in the `iterate` profile), was the whole critical path; the other 3,505 core tests sum to 5,226 s of CPU time and finish in about 380 s on 24 threads. That test now carries the same `slow-tests` gate as the other long real-data simulations (it runs in `accept` and with `--features real-data-tests,slow-tests`), so the core suite takes 382 s (3,505 passed, 0 failed, 62 ignored) and the default full run about 8 min. Run alone that test takes 136 s, so the rest of its 1,174 s was contention, not simulation: 24 concurrent tests all use the one global Rayon pool. Limiting the pool halves the core suite (iterate profile, 24 libtest threads, 3,505 passed in every run; 382 s with the default 24 Rayon threads, 251 s with 12 libtest threads, 241 s with `RAYON_NUM_THREADS=4`, about 170 to 200 s with 1 or 2 across 12, 16 and 24 libtest threads; single runs, noise about 20 s). The App suite is unaffected (218 s either way: its longest test, a 191 s offscreen GPU case, is the critical path). `validation.py` now defaults `--rayon-threads` to 2 (was 8); `accept` keeps its own settings (release profile, 12 libtest threads, `RAYON_NUM_THREADS=8`), which were not re-measured. Tests that need several worker threads build their own pools and passed at 1 and 2.

Local warm-compile comparison: for small edits in the Core test layer, on an environment that allows hard links, the median went from 21.982 to 17.192 seconds (21.79% less). This is a specific environment difference from four pairs per group. It is not extrapolated to cold compilation or to all project changes, and terminals that already had hard links do not count the gain again.

Local NTFS intermediate-directory comparison and usage: for the same Core small edit, the production check went from 21.897 to 4.366 seconds, and the daily GUI check from 24.416 to 6.372 seconds. Each is from eight alternating warm samples; it is neither a cold-compilation nor a game gain. Daily iterate and quick add an explicit `--build-dir`, and the corresponding trim must name the same location. Finished artifacts and evidence remain in the repo target.

To keep intermediates outside the checkout on one machine, use a new or empty directory and claim it first with a `--build-dir <path>` run of an iterate mode or `quick`; once any other Cargo run (including an editor's) has written there it is not empty and cannot be claimed. Each checkout needs its own directory: `aoww.py` refuses to build when the configured directory's owner marker names another checkout. Then create the git-ignored `.cargo/config.local.toml` (the tracked `.cargo/config.toml` includes it only when present) with `[build]` and `build-dir = "<same absolute path>"`. Check modes then keep their parallel-frontend cache in its `check-par` subdirectory. `trim` needs the same `--build-dir` and then covers both that cache and its `check-par` one; `clean` still reports only the repo target. Dedicated target directories (`check-par`, baseline measurement, and `validation.py --target-dir` other than `target`) keep their intermediates inside themselves.

An additional World-method and ordinary-function comparison measures the compilation boundary with the same rule and actual object checks. A single diagnostic is not a guarantee of permanent speed-up. Temporary call redirections have been restored; later choices still follow the actual rule closure and the frequency of modification.

If `check` or Clippy exits 0 but an incremental-metadata finalize diagnostic appears, the cache cannot be considered healthy. The small-crate diagnostic and the actual project both reproduce it on the local ReFS. NTFS intermediate directories are normal; a small ReFS comparison on the installed 1.99 still fails. The toolchain and incremental are kept, and an unknown working session is retained under the protection policy.

Newly added explicit `iterate core --tests` and `dev --tests` perform only metadata and type checking, with runtime 0. After they pass, targeted tests must still be run. The formal `full --strict-clippy` can first run one strict lint over the whole workspace, targets and features, and stops the later stages on failure. The daily default is unchanged. `--tests` applies only to dev, core, pdx and navy; it does not enable native-data features and does not link test executables. The new entries and their measured scope are in test-compile feedback.

Omitting the mode defaults to dev. Dev checks the default aoww GUI/app package with
`cargo check -p aoww --profile iterate --no-default-features --features gui --jobs 16`;
its leaf dependencies compile naturally. Other packages require an explicit
`dev --package aoww-types` / `aoww-data` / `aoww-rules` / `aoww-script` / `aoww-navy`, or Windows `-Package`.
AI test checks (`python scripts/aoww.py dev --package aoww-sim-ai --tests`) share the standard Cargo cache with `cargo ai-check`. Use `--parallel-frontend` for an isolated check.

Core test checks (`python scripts/aoww.py core --tests`) share the standard frontend, test-support feature and cache with `cargo logic-tests`. Use `--parallel-frontend` to opt into the isolated cache, or `--headless` to omit test-support and its gated targets. Explicit feature lists take precedence.

App test checks (`python scripts/aoww.py dev --tests`) also use the standard cache. Synthetic `targeted --package aoww` runs default to `gui` so they can reuse the App test executable from `quick`. Use `--headless` for the previous no-feature build. Explicit features and real-data runs keep their existing settings.

Other check-only modes (`aoww.py dev|core|pdx|navy`) enable `RUSTC_BOOTSTRAP=1` and `RUSTFLAGS="-Z threads=16"` in an isolated `CARGO_TARGET_DIR = target/check-par` by default so the different `RUSTFLAGS` does not invalidate normal test/build caches (opt out with `--no-parallel-frontend`; never enabled for `targeted`, `validate`, or `accept`). On the 2026-11-22 Windows 24-thread warm-deps `aoww-core` check measurement, `--lib` dropped from 38.84s to 15.17s (2.56x) and `--lib --tests` from 97.85s to 45.53s (2.15x).
It performs no tests, no full data hash and no second-profile build. Targeted tests are
optional and require an explicit package and filter, or a named synthetic suite. Repeated
`--filter` values share one Cargo build and one libtest execution. The runner first
lists selector-matched tests and ignored tests in two discovery processes, requires a
runnable match for **every** filter, then runs the deduplicated runnable union by
exact name. A valid filter cannot hide a typo or an ignored-only filter. Option-like
filters, control characters and line separators are rejected. Ignored matches are recorded but excluded from execution.
An empty selection never falls back to a full suite. `plan` and `affected` only
record selections and reasons; neither automatically executes focused tests.
`--dry-run` prints commands without executing them. Final acceptance is
`python scripts/aoww.py accept` (`--dry-run` prints its plan).

The bounded `targeted --suite commands/economy/supply/script/recruitment/tactics/air-combat` choices infer their
package and select explicit synthetic test names: command result propagation, debug
format and front routing (3); production admission, reset, manual trade priority and factory construction queue (4); supply distribution
sources, bottlenecks and blocked paths (4, in `aoww-rules`); core script runtime dispatch, three-valued
logic and short-circuit order (2); and recruitment raw-rate, error-order, context and audit
regressions (7). The recruitment suite
uses exact names and synthetic worlds; native recruitment journeys remain separate.
Tactics selects 36 synthetic cases; the four native cases are still governed by the existing real-data-tests and required-data policy. The complete boundary, the 40 native items and local measurements are in the dedicated tactics leaf crate.
The synthetic facility-construction journey can be run with `python -B scripts/iterate.py targeted --package aoww-core --test statecraft_contracts --filter special_projects_tests::facility_construction_queue_pays_creates_caps_and_repairs_one_real_facility`. Its local feedback and concentrated validation are in the construction-rule boundary.

Air-combat selects the 29 synthetic cases of the zero-dependency `aoww-air-combat` crate, with no native data and no slow features; Core keeps the adapter integration. The boundary, the complete validation and the development-stability measurements not yet passed are in the air-combat leaf report. The anonymous and named bomber loss witnesses were both calibrated with a synthetic three-aircraft exact-loss case. The later single-day trace under Core default with bounded execution passes 13 and has 6 ignored; this is not the full native suite. The newly added ignored items are native diagnostics that must be run explicitly. Non-zero bomber losses in the current native 20-day fixture still do not pass; the inventory and bounded diagnostics are in the native air fixture report.
Parser-only checks remain explicit:
`targeted --package aoww-script --filter tests::`.
The factory case uses the small synthetic production world and retains 400 full
country-AI calls, normal construction costs, queue ordering and cancellation, and physical
factory completion checks. It does not need `--real-data` or a game installation.
For production-rule edits, `targeted --suite economy --core-opt0` explicitly uses
Core package opt0. The iterate profile accepts this option for the commands,
economy, script, recruitment, rail-cache, sea-supply, nav-cache and air-cache synthetic
suites. Omit explicit features. The three cache suites select `cache_contracts`. The commands and economy suites
select `world_runtime`. All five enable the testkit automatically. The default stays unchanged.
Earlier production-edit feedback
was 71.641 versus 23.244 seconds; test-only edits showed no gain. See the
bounded measurement and usage, including
warm-up and switching costs and source-identity cache exclusions.
The front-routing case uses a 12x12 synthetic map, normal combat, and three full
days. It checks both reachable border orders and a disconnected friendly garrison.
The native-world journey tests keep their separate integration scope.
Changes to defines, terrain, resistance-identity selection, resource parsing and the diplomatic and technology-sharing catalogs are verified first in `aoww-data`.
Data-package local tests do not compile Core or App. Changes wired into World must still check the consuming side.
Aircraft catalog, draft and design validation likewise use the Data entry. Without `--real-data`, native cases are excluded.
World GateContext and the integration of submission, production and save/load remain in Core. Running only Core does not run tests that have been moved into Data.
Supply-graph and allocation rules are verified with `targeted --suite supply` or `targeted --package aoww-rules --filter supply::`;
the integration with World, the fairness ledger and the counting interface remain in Core's tests.
The ordered multiplier rule for peace quotes is verified with `targeted --package aoww-rules --filter peace_quote::`;
faction references, script scopes, retained command scores and the save/load flow are still verified by Core's `peace_cost_flow_tests`.
`affected` propagates types → data → core → app, and rules → core → app; PDX changes also include navy.
They use no real data, GUI or optional features. Suites cannot be combined with
filters, conflicting packages, features or real-data flags. Explicit filters retain the
`--real-data --data PATH` opt-in for proprietary-data cases. This enables
`real-data-tests` only; long native cases also require explicit `--features slow-tests`.
An ignored-only selector fails preflight rather than silently skipping its test.
Each actual invocation defaults to a fresh batch below `target/validation/iterate/`.
The printed `evidence_directory` is the absolute mode directory; targeted writes
`selection.json` there. An explicit `--out PATH` keeps `PATH/<mode>`, but an existing
mode directory, file or broken link is refused before the resource lane or build.
The mode directory is reserved atomically, so competing invocations cannot
overwrite the winner. Dry-run and plan print prospective paths without creating them.
TMP and TEMP use the printed `temporary_directory` beneath that mode directory.
Failed invocations retain it for diagnosis. No previous evidence is automatically deleted.

The selection receipt records each filter's matches,
ignored and runnable names, the actual exact-name command, process results and separate
build, discovery and execution timings. The adjacent raw logs retain failures. These
local logs do no source or data identity hashing and are not final-acceptance receipts.
`--timeout` bounds each build, discovery or test process separately; the resource
queue has its own wait limit. Timed-out phases retain their failure record and
measured duration where available; missing raw timing is marked unavailable.
Exact-name expansion is capped at 30000 UTF-16 command-line units for Windows
portability. Overly broad selections fail before execution and request narrower
filters or a small suite.
The slow-test profiling and benchmark scripts were removed on 2026-11-07; for the earlier measurements see the native journey cost breakdown.
For process-initialisation comparisons, contrast separate single-filter invocations
with one invocation containing repeated filters. Count the execution processes, and use
the recorded execution timings separately from build and discovery time.

One warm comparison on 2026-11-01 used the same current binary and eight disjoint
synthetic test selectors, with three alternating samples per mode after warm-up.
Recreating the previous separate Cargo/test dispatch took a median 4.198 s;
grouped targeting took 1.349 s, including its build check and two discovery calls.
The source and binary hashes stayed unchanged during measurement. This includes
the existing 250 ms process/memory sampler and has no CPU-affinity or background-load
control. It establishes neither cold-build gains nor real-data OnceLock savings.
Evidence and the exact selectors: `target/validation/local-feedback-20261101/benchmark/summary.json`.

The [manual workflow](self-hosted-runner.md) defines these checks, in order: toolchain sync (`scripts/check_hygiene.py`), the PR commit message body (`scripts/check_commit_msg.py`), `cargo fmt --check`, the independent core build, architecture rules (`scripts/check_architecture.py`, including the `World` field cap), the default GUI/accessibility build, the leaf-crate and Core synthetic tests, the Core public contracts, the App GUI library tests, strict Clippy (`-D warnings`), `cargo deny`, the dependency unsafe ratchet (`scripts/geiger_report.py`; on pull requests it runs only when a manifest, `Cargo.lock`, `deny.toml`, the toolchain, the geiger tooling or `ci.yml` changed, because the scan takes 6-7 minutes; every push to master runs it), the Clippy safety ratchet (`scripts/clippy_safety.py`), the Python tool tests and documentation links, and on that runner the real-data 1/8-thread determinism replay (`--short` on pull requests). `aoww.py quick` is no longer a CI step (its selectors are a subset of the leaf, Core, App and contracts jobs and it was 23-31 of the lint job's 27-36 minutes); the CI jobs use `scripts/check_test_floor.py` to require 429 passes for the Core group, 2,331 for the other Core contracts and 407 for App, so a silently lost test module is still caught. Raise a floor when the suite grows. The same workflow also runs on this computer without GitHub: `python scripts/aoww.py ci` ([local CI](local-ci.md)).
Both ratchets only tighten: a count above its baseline fails, and after removing occurrences you refresh the baseline with `--update` in the same PR. The Clippy safety baseline (`scripts/clippy_safety_baseline.json`) is per crate and lint over non-test code; it was rebuilt on 2026-12-02 (user decision) at 6,900 occurrences over 26 crate/lint keys, adding the crates split out of core since the previous baseline.
The jobs above cover the independent core, the default GUI/accessibility build,
strict Clippy, workflow tools and documentation links. It also runs the Core public contracts
(`--test public_contracts`, including the World save/load boundary) and the headless App GUI library
tests (`-p aoww --lib --features gui`) on synthetic fixtures; neither needs game data, a window or a GPU,
and the data-dependent cases stay ignored. `python scripts/aoww.py quick`
runs bounded synthetic regressions for command refusal and replay, CLI/runner day rollback,
current-format saves, worker panic and thread-count determinism. The default legacy
suite groups 14 selectors into seven build/test configurations. The contracts suite groups
four selectors into one. Each group builds once, discovers selector-matched and ignored tests, checks
each selector's original minimum count, and executes the exact deduplicated union once.
Ignored tests cannot satisfy a minimum. Proprietary data and long-run simulations are not required.
Use `--jobs 16 --offline` locally; hosted CI defaults to 4 jobs. The daily `dev`
command remains compile-only. Full synthetic CI remains a manual workflow.
Each invocation writes a fresh `target/validation/quick/<suite>-<time>/` report with
raw build, list and test logs and per-selector coverage. `--out` selects a new directory
inside target; existing directories are refused to preserve earlier evidence.

The 2026-11-01 development-tool review measured the same 56 target/test pairs with
one warm-up per implementation, followed by A B B A A B. The old per-selector runner
took 6.208, 8.618 and 8.628 s; the grouped runner took 4.175, 4.778 and 4.863 s. Medians:
**8.618 → 4.778 s** (44.6% less elapsed). This batch also wakes process monitoring
as soon as a child exits, rather than always sleeping another 250 ms. Both outer
timers used the same current monitor; individual effects were not isolated.
These are warm local workflow measurements without affinity or background-load control,
not cold compilation or game-runtime results. Raw sequential pre-fix measurements
and the counterbalanced comparison remain separate in
`target/validation/dev-speed-review-20261101/quick-paired/summary.json`.

For the opt-in public contract suite, run:

```powershell
python scripts/aoww.py quick --suite contracts --jobs 16 --offline
```

`contracts` selects 31 tests covering two public commands, two save boundary
cases, 24 codec cases and three runtime cases. These include a per-day comparison of
checksums and save bytes with one and eight workers across seven synthetic worlds,
and a save resumed over a fresh world and over one that has played past it, compared
day by day with the game that never stopped, across eight synthetic worlds.
It excludes App/GUI and private script, journal and team tests. The default
`--suite legacy` retains the previous quick coverage plus the moved contracts.
The compile-only daily `dev` workflow is unchanged.

The legacy default now shares its preceding App GUI dependency context when
building the public contracts harness. Private journal, save and command checks
run in `country_runtime`, `catalog_runtime` and `world_runtime` respectively.
Standalone `--suite contracts` keeps its isolated default. For a batch that has
just built App lib tests with `gui,real-data-tests`, use
`--suite contracts --build-context app-real`. An explicit `--build-context isolated`
reproduces the previous legacy build configuration. Contexts preserve the named
contracts target and reject extra App targets. See the [build-context measurement](#contract-compile-sample)
for the controlled App-to-contracts compile comparison and its limits.

<a id="contract-compile-sample"></a>

One warm-cache sample per target, using the same build command after a test-only
small edit, took 183.107 s for unit tests and 3.448 s for contracts. The fixed order
was unit then contracts. All source edits were fully restored before the complete
test runs. This is not a cold-build comparison or evidence for production-source
changes, and a single fixed-order sample does not establish a general speedup.
Evidence: `target/validation/quality-phase-b-20261031/`.

For critical local changes, select only related compilation or explicitly filtered
tests. End validation when those checks pass. Do not append per-package full
acceptance, complete headless/GUI regression, full hashes, long simulations or
performance comparisons to the daily workflow.

Formal `validation.py test` also discovers each filter independently, rejects
option-like, empty or control-character selectors, and binds cached results to the
discovery logs and exact selection evidence. An internal full-suite call must
explicitly use `allow_all=True`; it is not a fallback for an empty user selection.
With `--data-scope simulation`, installations containing a registered DLC descriptor
use a conservative full data snapshot: DLC content can live at any safe relative
path and use arbitrary archive extensions. The manifest records the requested and
effective scopes. This adds formal hashing work; daily dev and quick do not hash data.

The formal `validation.py test` captures the complete source once before and once after execution. The same stage is shared by the compile projection and the execution identity, and before and after are still re-captured and the observations checked. This warm short-test entry measurement does not apply to daily iterate, and it does not reduce the completeness checks for native data and fixtures.

Schedule final acceptance only for a candidate completion build with the agreed
features connected, core gameplay playable and no known blocker. It is not a
per-commit, per-batch or per-milestone gate. Explicit `python scripts/aoww.py accept`
retains the existing full acceptance checks. Required
real-data runs enable `real-data-tests` and `AOWW_REQUIRE_DATA=1`; missing or
malformed data is a hard failure. Final acceptance also enables `slow-tests`, the
about 30 long simulations (the 900-day historical Anschluss run, thread-count
determinism runs of whole wars, and similar) that a daily real-data run leaves ignored.
With them the `aoww-core` suite takes about 9 minutes; without them about 45 seconds
(2026-10-07 measurement on this machine). A targeted native run uses
`iterate.py targeted --package aoww-core --filter TEST --real-data --data PATH`.
It enables only `real-data-tests`, matching the standard core test feature set.
To run a named long case, additionally pass `--features slow-tests`. Naming a
long case without that opt-in fails if its only matches remain ignored; it does
not enable the feature or fall back to other tests. Native desktop and long-run
checks need separate evidence. Formal real-data validation verifies the data
once per run (user decision 2026-12-02): the `scripts/validation.py` full
workflow's `data-verify` stage runs the CLI's `defines --verify-data` before any
suite, re-reading every source and cache byte, and every later process mounts in
fast mode without `AOWW_VERIFY_DATA`; the data manifest must stay equal to the
verified one until the run ends, or the run fails as STALE. A single manual run
still verifies with `AOWW_VERIFY_DATA=1` or `--verify-data` before the first
mount. Report unexecuted items as NOT_RUN with reasons;
a script PASS does not establish that every manual acceptance item ran.

<a id="synthetic-backdrop"></a>

### Synthetic backdrop

Rule-level behaviour needs only a test with "some country, state or division", and it should not be skipped in CI merely because original data is absent. Such tests call `crate::testkit::synthetic_backdrop()` at the start of the function and carry no `real-data-tests` ignore. When there is no game data, `testkit::real_world` returns, for that test's thread, a synthetic 12×6 GER/POL world. When data is present or `real-data-tests` is enabled, the real 1936 world still runs, and both must pass. Tests that verify the content of original files (defines, history, native directories, `vanilla_*` / `native_*` / `installed_*`) do not apply and remain restricted to real data. Newly written rule tests should prefer building synthetic fixtures directly with `testkit::world` or `synthetic_world`.

For a deeply nested Windows report directory, pass
`validation.py full --tmp-dir target/validation/<batch>/tmp` along with the normal
full-validation arguments. The option must resolve inside this checkout's
`target/`. It applies to Cargo, native tests and Python checks, and restores the
caller's TMP/TEMP afterwards. The summary records `temporary_directory`. Without
the option, the default remains `OUT/tmp`; keep that path short enough for child
tools that do not support Windows extended paths.

`validate full` records per-item timings for air-combat, tactics and
`core_runtime`. The explicit Core counts below apply only to that executable
with `default,real-data-tests,test-support`. Check the current inventory before
reuse. The `core-extracted` stage runs the other seven runtime executables
and all 28 `*_contracts` suites. It discovers new targets automatically and
keeps the current list as a minimum to detect accidental removal.
Each must report an unfiltered suite with at least one pass. The receipt
`core-extracted/suites.json` records the requested targets, actual Cargo
execution order, passes and ignores. Missing, extra and duplicate executables
fail the stage even when the number of test summaries matches. To run this
stage alone with installed data, use
`python scripts/validation.py core-extracted --data <data> --target-dir <target> --out <fresh-output> --rayon-threads 8`.
This skips the separate `core_runtime` executable and the other full stages.
Use the workspace run for the remaining contracts. App tests
require `--run-app-tests` and explicit counts. The `--contracts` flag adds the
selected public contracts after App and before the CLI build.

```powershell
$buildLocation = Get-Content target/validation/ntfs-build-dir-20261102/location.json | ConvertFrom-Json
$env:CARGO_BUILD_BUILD_DIR = $buildLocation.build_dir
python -B scripts/validation.py full --out target/validation/full-local-new --tmp-dir target/validation/full-local-new/tmp --data game-data --target-dir target --profile iterate --jobs 16 --test-threads 8 --rayon-threads 8 --expected-passed 36 --expected-tactics-passed 40 --expected-tactics-ignored 0 --expected-ignored 7 --run-app-tests --expected-app-passed 523 --expected-app-ignored 35 --contracts --strict-clippy
```

App uses its formal build receipt and writes `app-test-times.json`; the JSON names and the ignored set must match discovery item by item. Contracts reuse quick's app-real and app-gui graph and its selector checks. The report records the actual features, artifacts and freshness, and does not assume sharing merely because names are similar. Quick is currently fixed to iterate and this worktree's target, so `full --contracts` rejects other profiles and targets. The complete dependency graph of extra App features must still be checked against Cargo artifacts. App runtime and contracts not explicitly requested are listed as NOT_RUN. If any stage fails, its original receipt is retained, and later stages do not count as success. Per-item timings include shared-fixture waits, so parallel times cannot be added up as wall time.

`--contracts-out PATH` requires `--contracts`; the default is `OUT/contracts-output`. After resolution it must be a not-yet-existing subdirectory of `ROOT/target`, and it cannot equal target itself. Errors are rejected before the heavy lane, preflight or build. If `--out` is placed in owned C evidence, explicitly add `--contracts-out target/validation/<new-batch>/contracts-output`; this does not relax quick's profile or Cargo target restrictions. The summary records `contracts_output_directory`, which is null when contracts is not selected. An actual quick start still re-verifies the directory; if another writer creates the same path, it is refused.

An explicit `full --reuse-test-results` can reuse Rust suite results that have the same identity and complete raw output. By default everything is run anew. A new `--out` must keep the same `--tmp-dir` to maintain the TMP and TEMP identity. The summary lists new runs and reuses separately; other stages are not skipped because of this. Full usage and validation limits.

`full --tactics-native-subset` can copy the two real native files needed for the complete Tactics 47/0 into a private root. That root is still fully hashed, and the originals are used separately as fixtures. The actual before and after snapshots must match the provenance at copy time. The default full data scope is unchanged. Core, App and bench still use the original root, and the new configuration keeps the four native cases. In local alternating measurements of the same 40 items, the median went from 48.859 to 1.640 seconds, including copying and checking. This is an optional partial workload; the data scope and its variation are in the native input subset.

The formal full run defaults to air-combat 36/0 and tactics 47/0 (`TACTICS_SUITE_COUNTS` in `scripts/validation.py`, also the only shape the native subset accepts), and then verifies Core. If names, ignore counts or quantities do not match, subsequent stages are blocked. Under strict, if explicitly requested, it is still the first stage. `--strict-clippy` runs only once when explicitly requested and executes no tests; on failure it retains the raw output and blocks later stages. When not requested, full's NOT_RUN list includes this check. The previous batch's normal full result has a separate complete final receipt.

Declare formal completion only when every required final acceptance item has
passed for the candidate. Required NOT_RUN items leave acceptance incomplete.
The entry points enforce explicit scope and execution, not candidate readiness.
Developers must assess connected features, playability and blockers, and record
separate desktop, old/new simulation and performance evidence
as agreed. These steps are not run automatically by the final-accept script.

Automatic push and PR CI runs one iterate GUI/app workspace Cargo check
(`--workspace`, rather than the local default package selection). A manual workflow_dispatch
requires `final_accept=true` and runs one Release GUI synthetic workspace suite,
Clippy and Python tool checks. Job gates prevent the automatic check and the manual
suite from running together. Proprietary-data, desktop, external old-save and
long-run checks are NOT_RUN on that runner. This is not complete game acceptance.

<a id="coverage"></a>

### Test coverage report

`python scripts/aoww.py coverage` measures which code the data-free synthetic tests (`cargo test --tests` with Core test support, proprietary-data cases ignored) actually run, using `cargo-llvm-cov`. It never edits Rust source and needs no game data. One-time setup: `cargo install cargo-llvm-cov --locked` and `rustup component add llvm-tools-preview`.

- Default scope is every workspace crate except the App crate; `--app` adds it (GUI feature set), `-p <crate>` limits the run, `--jobs N` sets cargo jobs (default 16), `--dry-run` prints the cargo command.
- Output goes to `target/coverage/`: `coverage.json` (raw llvm-cov export), `summary.json`, and `report.md` with per-crate totals, a "test first" table of modules, a "test first" table of the 40 files with the most uncovered lines (the top 100 are also in `summary.json` as `files_priority`) and a per-module table. `--from-json <file>` re-summarises an existing export without re-running tests.
- A module is the first path component under a crate's `src/`; directories with more than 40 files (today `core/sim`) are split one level deeper. Test-only files (`*_tests.rs`, `tests_*.rs`, `tests/`, fixtures) are excluded from the numbers.
- "Test first" ranks modules by absolute uncovered lines, so a large half-covered module outranks a tiny empty one. Line % is the headline figure.
- Reading it: lines only exercised by `#[ignore]`d proprietary-data tests count as uncovered, so a low figure can mean "tested only against real data" rather than "untested". Use it to choose where to add synthetic tests, not as a quality gate; nothing fails below a threshold.
- A full run takes about 4 to 7 minutes on a 4-core machine (instrumented core build); CI runs it only after a merge to master (`coverage` job, non-blocking, never on pull requests) and publishes the report as the job summary and a `coverage-report` artifact.

First measurement (2026-11-20, 4-core Linux container, synthetic lib tests, 77.8% lines overall): the largest gaps are `core/query` (47.5%, 5,454 uncovered lines), `core/script` (62.7%, 4,302), `core/sim/economy` (73.8%, 3,789), `core/sim/land` (75.1%, 3,065) and `core/sim/naval` (2,791); small modules with very low coverage include `core/game_data` (15.8%) and `core/sim/catalog_buildings` (19.7%). The leaf crates are 73% to 99%.

<a id="acceptance-t13"></a>

## Single-player acceptance checklist (T13)

Purpose: to run a **repeatable** acceptance of the implemented scope in the [current original-game gap report](data.md#historical-inventory), and to list separately what automated verification and desktop manual acceptance can each prove. The current version and confirmed scope are in [current status](current-status.md).

A complete acceptance of a candidate completion build is scheduled explicitly only after the agreed features are connected, the core is playable and there are no known blockers. It is complete only when all required items pass. After daily compilation and local checks pass, the process ends. This checklist is not appended to them, and it is not run per sub-project, per commit or per batch. Candidate conditions are judged by the developer, and a script PASS covers only the automated parts that were executed. When a required manual or comparison item is NOT_RUN, the complete acceptance is still incomplete.

- Data-copy revision value: record `game-data/hoi4_rev.txt`. If `launcher-settings.json` exists, also record its `rawVersion`. The local machine currently has the latter, but the acceptance report must still record the value actually read in this run.
- Save-format version: the `VERSION` in `crates/save/src/lib.rs` is authoritative (read the code before quoting it; do not copy it from the documentation).
- Data-source and packaging constraints: see [packaging and data-source contract](data.md#packaging).

<a id="acceptance-t13-a-自动部分統一入口"></a>

### A. Automated parts (unified entry)

`python scripts/aoww.py accept`; add `--dry-run` to view the plan only.

The script first checks the data directory and the readable version number or revision value. It then runs the full Release GUI and real-data workspace tests. Next, using the same-configuration CLI, it runs smoke tests, the original-data path check, the UI audit, the missing-data error, a 100-day smoke run, a 1100-day dynamic simulation, save round-trips, truncated-save rejection and cross-thread determinism checks. Real-data tests set `AOWW_REQUIRE_DATA=1`; a missing local copy fails and must not be skipped silently. The longest single core tests (`CORE_ISOLATED_TESTS` in `scripts/isolated_tests.py`: the Anschluss slow test and the ITA intel journey) start in their own processes right after the test build, from the core test executable named in the build's JSON output, while the workspace run skips them with `--skip`; each is its own step and passes only with exactly one test passed. The `validation.py full` core suite uses the same list: the isolated tests that the selection runs start with the shared process, each in its own, and their JSON timings merge into one report whose counts equal a single-process run (a listed name that is part of another test name is refused, since `--skip` matches substrings). On 2026-12-01 the core suite took 610 s in one process and 236 s with the ITA journey split out (same executable, default Rayon pool; `target/validation/20261201-testsplit/`); with the validation settings (`RAYON_NUM_THREADS=8`, 8 test threads) it took 460 s and 205 s (`target/validation/20261202-testsplit-rayon8/`). The log and `summary.json` of each step are written to `target/verification/<time>-final-accept/`, which records the `GameDataVersion` and `GameDataRevision` where available.

Daily `dev` only compiles. `targeted` must specify a package and a filter, or an explicit small synthetic suite. Use `quick` for bounded synthetic regressions and `accept` for final candidate validation. Neither is required before every commit. Check the final report's `State`, test counts, NOT_RUN entries and log paths. If the source changes during execution, the result must show `STALE` and may not be used for acceptance. Historical reports cannot substitute for candidate evidence.

The 100-day simulation in the script is a smoke check; the 1100-day simulation takes about three years. The completion of a ten-year (3650-day) stability acceptance is not claimed at present. Explicit final acceptance runs `python scripts/aoww.py accept` directly. Desktop on-device checks, real external old saves, and old/new simulation and performance comparisons are recorded separately; the script does not run these items automatically.

<a id="acceptance-t13-b-交互部分必须真机点无法由脚本代替"></a>

### B. Interactive parts (must be done by hand on the device; cannot be replaced by scripts)

Execute in order, and record the result and screenshot path for each step. The following keeps the interaction acceptance requirements of T13; the implemented scope in practice follows the current comparison report.

| # | Action | Pass criterion |
|---|---|---|
| 1 | In the project root, run `cargo run --release -- play` | Enters the main menu; the terminal shows the game-data source. Windows and Debian use the same command |
| 2 | Main menu → 1936 → select GER → Start | The map is rendered with the original art; date 1936.1.1 |
| 3 | Space pauses and resumes; `+`/`-` change speed; `M` cycles map modes; F1–F10 | Each map mode shows a visible change |
| 4 | Open N national focus, technology, production, construction, foreign trade, politics/advisors, the formation designer and deployment training | Each opens and can be operated on one item (e.g. start a national focus, add a production line) |
| 5 | Select units: right-click to move; `Z` draws a defence line (left-drag along a whole border, right-drag to cut); `X` draws an attack line; `Shift+X` draws a breakthrough route; click "Execute plan" to sortie; `R` returns control to the AI | Command arrows and front lines display correctly; units act on orders |
| 6 | Army group: create an army group in the army panel → appoint a commander → set a border plan → execute → pause | Units are pushed to the border; after pausing, no new orders are accepted |
| 7 | Esc → game settings: change the resolution, toggle one video option and vertical sync | Takes effect immediately; still in place after reopening the window; `target/release/aoww-settings.txt` matches |
| 8 | Advisors: appoint once, replace once, trigger one conditional refusal | Costs and modifiers change correctly; the refusal shows a clear message |
| 9 | Alerts: click to jump, right-click to ignore, click the arrow to restore | All three behaviours are correct |
| 10 | Help button in the top bar | Opens the help window; Esc closes it |
| 11 | Ctrl+S → Esc → Load game; also try Esc named save | The working directory has `save.aoww`; `saves/` has the named save; loading returns to the save date |
| 12 | In settings, change autosave to daily and advance several days | `autosave.aoww` appears |
| 13 | Walk through the key pages at each of three window sizes: 1280×720, 1600×900, 1920×1080 | The politics and advisor entries can be fully operated, with no control misalignment or text overflow |
| 14 | Exit normally from the menu | The process ends with no error dialog |

Item 13 must be accepted per size with the current program, recording the size and screenshots. The historical P0 record cannot substitute for this run's result.

<a id="acceptance-t13-c-尚未达到原版完整范围的功能"></a>

### C. Features not yet at full original scope

These gaps must not be marked as ported just because automated tests pass. The [latest original-game gap report](data.md#historical-inventory) is authoritative:

| Prerequisite | Current state | Related acceptance items |
|---|---|---|
| T02 UI | A static list with 0 unconnected items does not mean every dynamic interaction has been verified on the desktop | B-4, B-5, B-9, B-13 |
| T05–T10 | Most basic subsystems have implementations and automated tests, but full original rules, DLC conditions and on-device operation still have gaps | B-4 to B-9 |
| T11 Intelligence | Agencies, operatives, intelligence networks, some operations and the cipher system are implemented; full visibility, more operations and GUI integration still need comparison | B-4, B-13 |
| T12 Script | Some unsupported keys, no-op effects and approximate semantics remain; confirm the actual impact with runtime diagnostics | National focus and event dependencies; confirm with script-coverage diagnostics |
| T13 Interaction | Automated flows cannot replace the 14 desktop clicks and the three window-size checks | B-1 to B-14 |

<a id="acceptance-t13-d-记录格式"></a>

### D. Record format

Each record states: task ID, execution date, build (executable hash), command or click sequence, expected result, actual result, screenshot and log paths, and remaining differences. Original-game rules that cannot be confirmed are marked "to be verified"; do not use speculated values as conclusions.

<a id="linux"></a>

## Working on Linux (cloud sessions)

Cloud sessions run on Linux. Formatting, Clippy, synthetic tests, the Python tool tests and the architecture check all run there with the same commands; use `python3` for Python.

- In a fresh checkout run `cargo fetch --locked` first. The architecture check and the credits list use offline `cargo tree` and `cargo metadata`, which fail if the dependencies were never fetched.
- `python3 scripts/aoww.py check` reports a `credits crate list` failure on Linux. `art/rust-crates.tsv` is generated from the Windows platform dependencies; do not regenerate it on Linux. Every other item should pass.
- The CI minimum test counts are computed on Windows; a Linux test count may differ and is not comparable.
- The executable is `target/iterate/aoww` (no `.exe`). `determinism` looks for `aoww.exe` by default, so pass `--exe target/iterate/aoww`. `replay_corpus.py` picks the right one itself.
- `--link-mode fast`, `--link-mode edit` and `cargo sim-edit` work only with Windows MSVC.
- The cloud has no original data. Use the bundled `content/own` for `aoww bench`, the `own` cases of the replay corpus and the synthetic tests. List original-data checks as not run in the report and ask for them to be run on Windows.

<a id="windows-build-speed"></a>

## Windows build and test speed

For simulation builds using the local data feature on Windows, choose one
command for the editing session. All three use the iterate profile with
the same app and original-data features. The final executable shares the
same output path, so rebuild with the intended command before running it.

| Command | Final executable |
| --- | --- |
| `cargo sim-build` | Default linker and options |
| `cargo sim-fast` | Rust LLD with normal size optimizations |
| `cargo sim-edit` | Rust LLD with unused code removal and identical code folding disabled for faster local links |

The linker flags apply only to the application binary. The edit build is
larger. Use the same profile and linker for both sides of runtime comparisons.

For one integration test target on Windows MSVC, use
`--link-mode fast` for Rust LLD or `--link-mode edit` for a larger
executable with less linker work. The default remains Cargo's normal test
build. The optional modes pass flags to the final target through `cargo rustc`.
The runner still discovers tests, checks filters and executes the selected
tests. Library tests use the default mode.

```powershell
python scripts/aoww.py targeted --suite sea-supply --link-mode fast
python scripts/aoww.py targeted --package aoww-core --test script_runtime --filter array_runtime_tests:: --link-mode edit
```

For changes to initial country state, military defaults or the railway
graph, start with the standalone [World Init tests](../crates/world-init/src/seed_tests.rs).
The second command checks the assembled simulation against recorded day-one
checksums. The smoke selector includes both for implementation edits.

~~~powershell
cargo world-init-tests
cargo test --offline --locked --profile iterate -p aoww-core --features default,test-support --test sim_contracts synthetic_day_golden::
~~~

Local Cargo compile parallelism is fixed at **16 jobs**, and hosted CI uses **4 jobs**. Test threads and Rayon threads are set separately. Daily commands, the dev, targeted and final-accept scope, the candidate acceptance requirements and the latest measurements are all summarised in [validation efficiency](development.md#validation).

<a id="windows-build-speed-构建配置"></a>

### Build configuration

The simulation core is compiled independently as `aoww-core`, and the application as `aoww`. Shared vocabulary lives in `aoww-types`, part of the data parsing in `aoww-data`, and the PDX and navy leaf packages are also depended on. See [the core / GUI boundary](architecture.md#core-gui). Release uses three-level optimisation, Thin LTO and one code-generation unit.

`fast` inherits Release, uses 16 code-generation units, and its dependencies use level-2 optimisation. The default daily check uses `iterate`: level-1 optimisation for the project, 256 code-generation units, no LTO, and level-2 optimisation for dependencies. The configuration is authoritative in `Cargo.toml`.

The repository does not select a linker, so a build needs nothing beyond the pinned toolchain's default. LLD is a per-machine opt-in for machines that have it installed: put the settings in the user-level `%USERPROFILE%\.cargo\config.toml`, not in this repository. For `x86_64-pc-windows-gnu` set `rustflags = ["-C", "link-arg=-fuse-ld=lld"]` under `[target.x86_64-pc-windows-gnu]`; for `x86_64-pc-windows-msvc` set `linker = "lld-link.exe"` under its target table. Cargo ignores target `rustflags` whenever the `RUSTFLAGS` environment variable is set (the check-only parallel frontend sets it).

For the behaviour of these settings and custom configurations, see the [Cargo official configuration reference](https://doc.rust-lang.org/cargo/reference/profiles.html). The artifacts of each configuration are stored separately in `target/iterate`, `target/fast` and `target/release`. Live compilation artifacts are kept to save rebuild time. Do not run `cargo clean` for daily changes; disposable temporary directories are cleaned by the entries below.

<a id="memory-safety"></a>

## Memory and data safety guards

- **Zero `unsafe`**: `[workspace.lints.rust] unsafe_code = "forbid"` in `Cargo.toml`; every member crate and the app opt in with `[lints] workspace = true`, and `scripts/check_architecture.py` fails if one does not.
- **Dependencies**: `deny.toml` is checked by `cargo deny check` in CI (advisories, licenses, wildcards, unknown registries). Our own crates are `publish = false`.
- **Dependency unsafe report**: `python scripts/geiger_report.py` runs `cargo geiger` for the Windows target and compares per-package unsafe counts with `scripts/geiger_baseline.json`; a new package with unsafe code or a higher count fails, and `--update` refreshes the baseline after review (install with `cargo install cargo-geiger --version 0.14.0 --locked`). It also checks that no workspace source contains the `unsafe` keyword. Most unsafe sits in the graphics, windowing and OS-binding crates (`windows`, `wgpu-hal`, `ash`, `glow`, `winit`) and in `memchr` and `hashbrown`; it cannot be removed while the app uses them.
- **Hostile-input fuzzing**: besides the save mutation tests, `aoww-script` (`hostile_input_tests`), `aoww-data` (`hostile_input_tests.rs`: pack manifest, sharing, aces, BOP, rules, targeted decisions, block parsers) and `aoww-core` `map/map_hostile_tests.rs` (definition.csv, provinces/rivers BMP, adjacencies, railways, supply nodes, placements) feed deterministic mutations to the readers and require no panic, stack overflow or huge allocation. `AOWW_FUZZ_ROUNDS` raises the budget. The loaders that deliberately `panic!` on invalid values (defines and similar) are outside this contract.
- **Panic and cast ratchet** (runs in CI): `python scripts/clippy_safety.py` counts `unwrap`, `expect`, `panic!`, indexing and lossy numeric casts per crate in non-test code against `scripts/clippy_safety_baseline.json` and fails on any increase; run it with `--update` after removing occurrences.
- **Checked narrowing**: `aoww_types::cast::to_u16(x)` (also `to_u8`, `to_u32`, `to_i16`, `to_i32`, `to_i64`) returns `x` unchanged when it fits and panics at the caller when it does not, instead of `x as u16` wrapping silently. Use it for ids, counts and indices; keep `as` only where truncation is the point (hash folds, dither salts: mask first, e.g. `(x & 0xFF) as u8`).
- **Release overflow checks**: `overflow-checks = true` in `[profile.release]` (measured 2026-11-21 on `fast`, dynamic war 3 days, best of 3 per round, 3 alternating rounds: 298.2 vs 298.2 ms/day at 1 thread and 285.8 vs 285.2 at 8 threads, on vs off, i.e. within 0.2% and the checksum is identical, so the guard is effectively free; evidence in `target/validation/overflow-bench/results.txt`).

<a id="validation-scratch"></a>

### Temporary-directory cleanup policy

Rust tests write their temporary directories to `target/validation/<batch>/tmp`, and Cargo may also leave `*/incremental`. These directories are for rebuildable staging. Tests may also write subprocess logs or failing inputs into them, so not every file in a directory can be treated as disposable. Batch temporary directories are handled with `python scripts/aoww.py clean`: **by default it only reports and deletes nothing**, and only `--apply` deletes. It considers only directories named `tmp` or `incremental` under `target/`. Receipts, logs, archived binaries, game data, saves and screenshots stored outside these directories are never selected. Before deleting a tmp directory, archive the failing inputs, subprocess logs, screenshots or save fixtures that must be kept. Files inside tmp are deleted along with it, so tmp cannot serve as the only retained evidence. For routine incremental-cache management, the `python scripts/aoww.py trim` policy below, which keeps the newest session, is preferred.

By default it only reports. When a candidate contains evidence-type files such as logs, JSON, images or saves, the whole package is protected. An optional `--evidence-manifest` (schema=1, with `files` giving source, bytes and sha256 for each file) lets `retain` keep archives that already exist with identical content, and `discard` marks fixtures that the caller explicitly declares disposable, file by file. The tool does not copy archives. The manifest and archives must lie outside all candidate and tmp/incremental paths, and new files do not inherit earlier decisions. Size, recent use, links, content and the final ancestor boundary are re-verified. `days` and `protect-over-gib` accept only non-negative finite values. Stop the producers first; a snapshot provides no writer lease.

The default `--scope all` performs a full scratch discovery, and `--scratch-dir` in this mode appends an explicit nested tmp. To check only the directories named in this batch, use `--scope explicit`: each directory must already exist, be named tmp, and lie inside this checkout's target. It may be repeated, is de-duplicated, and overlapping, out-of-bounds or linked entries are refused. This mode does not perform incremental, other-batch or DLC-metadata discovery. In the example, replace `my-batch` with the actual batch name. Report first, and add `--apply` only after the retained scope has been confirmed:

```powershell
python scripts/aoww.py clean --scope explicit --days 0 --scratch-dir target/validation/my-batch/candidate/tmp
```

Expensive candidates still need `--include-expensive`, and recent use is still protected by `--days`. Empty directories can be cleared. Symbolic links, junctions, paths outside target, and observed changes are refused. `--json` outputs the complete list of protected, retained, explicitly discarded and error items.

When a timed batch ends, `python scripts/aoww.py validate exec` runs the full report by default. It writes `scratch.json` for the batch and prints a summary. `--clean-tmp apply` cleans up; `off` does not write scratch.json, and a schedule that opts out records NOT_SCANNED. For local work, `--scratch-scope explicit --scratch-dir <existing tmp>` reports or cleans only the listed directories. Each path has its boundary, existence and links checked before the queue or child runs, and after execution it still passes the original evidence and final snapshot guards. `explicit` cannot omit the directories, and `off` cannot be combined with scope or dir options. The `AOWW_CLEAN_TMP` of `final_accept.py` still passes the original options through.

The PowerShell example below creates an independent batch, makes the child process TMP and TEMP match the listed directories, and restores the shell environment afterwards. Complete all related changes before concentrated validation. The complete cache report and trim are left to the end of the batch:

```powershell
$batchOut = "target/validation/local-$([Guid]::NewGuid().ToString('N'))"
$batchTmp = [IO.Path]::GetFullPath("$batchOut/tmp")
New-Item -ItemType Directory -Force -Path $batchTmp | Out-Null
$previousTmp, $previousTemp = $env:TMP, $env:TEMP
try {
    $env:TMP = $batchTmp
    $env:TEMP = $batchTmp
    python scripts/aoww.py validate exec --out "$batchOut/schedule" --scratch-scope explicit --scratch-dir $batchTmp -- cargo check -p aoww-data --locked --offline --profile iterate --jobs 16
} finally {
    $env:TMP, $env:TEMP = $previousTmp, $previousTemp
}
```

`iterate` and `quick_tests` use their own batch TMP. When wrapped in exec, the wrapper's explicit list does not automatically include the sub-entry's tmp. After a child process ends, archive or clean according to the temporary directory it lists. Do not create iterate's mode directory in advance, because it must be reserved atomically by that run.

The schedule's `duration_seconds`, start, finish and exit fields keep the child-process semantics. New fields add setup, queue_acquire, child_wall, scratch, lease_release and exec_total seconds. exec_total runs from the run_exec entry until lease release or the final receipt write. It excludes Python startup, argparse, the final schedule write and stdout; the complete entry-point speed is measured separately from outside. Phases not executed are null, not a false zero. If the child succeeded but scratch or release failed, child_state and exit are retained, and the whole batch is state=FAIL, scheduler_exit_code=1, with failed_phase locating the failure. Queue, timeout and cancellation also leave a schedule; existing handled errors still produce failure.json. Unexpected bugs keep their traceback. Measured data and scope.

`python scripts/aoww.py clean --scope all` additionally lists, read-only, the user-level DLC caches, those specified by `AOWW_CACHE_DIR`, and the caches of old checkouts. Even with `--apply`, these DLC caches are only reported and must be handled manually. `explicit` does not perform this discovery, and combining it with `--active-cache` or `--measure-dlc-cache` is refused. `--active-cache` is selection evidence supplied by the caller, not proof of a running reader; not selecting one also does not prove that no other process is using the cache. A publication lock is not a reader lease, and lock files may remain. The existence or absence of a file cannot establish that deletion is safe. The old `target/asset-cache/dlc` is not migrated or deleted automatically. For cache location and verification modes, see [data mounting](data.md#dlc-mount-cache).

<a id="建置及執行身分"></a>

## Build and run identity

`release` remains opt3, thin-LTO and CGU1. `iterate` is opt1, LTO off and CGU256, with incremental compilation, no debug info, and dependencies at opt2. It is a compilation-versus-runtime trade-off. Acceptance and simulation performance comparisons still use release. `fast` keeps incremental off.

Build-speed measurement (2026-10-24, core test binary, iterate):

| Case | Time |
| --- | --- |
| Full rebuild, incremental off | 332 s |
| One-line test edit, incremental, `rust-lld` | 180 s |
| One-line test edit, incremental, MSVC linker | 193 s |
| One-line production edit, incremental, `rust-lld` | 229 s |

Incremental was turned off after its caches reached about 45 GB across several worktrees (2026-10-11). With one main worktree, `python scripts/aoww.py trim` now trims old completed sessions toward a soft 64 GiB target, keeping the newest complete session of each crate bucket. Working or unknown layouts are protected. An unreachable target is reported rather than deleting the whole warm cache. Much of the remaining compilation cost is still concentrated in Core. Splitting the World-independent data and rules gives their local tests a smaller build target.

Profile measurement (2026-11-01, warm cache, jobs 24, median of the timed samples; one `black_box` line inserted into a used function body each time):

| Case | `lto = false`, CGU16 | `lto = "off"`, CGU16 | `lto = "off"`, CGU256 |
| --- | ---: | ---: | ---: |
| Production edit, core lib | 97 s | 56 s | 57 s |
| Production edit, core test binary | 123 s | 59 s | 60 s |
| Test-only edit, core test binary | 100 s | 31 s | 14 s |

`lto = false` in Cargo still runs crate-local ThinLTO. `-Z time-passes` put about 85 s of a test-only rebuild in `LLVM_thinlto`, with linking at 0.7 s. A 218-test filtered run took 17.2 s before and 18.8–19.3 s after (warm).
Evidence: `target/validation/core-split-baseline/` and
`target/validation/core-split-step3/`.

The line-table debug info was then dropped (`debug = false`): inserting a line otherwise shifts the debug locations of every later function in the file, and re-codegens them. Same session, mean of two timed samples:

| Case | `debug = "line-tables-only"` | `debug = false` (current) |
| --- | ---: | ---: |
| Production edit, core lib | 56.3 s | 48.5 s |
| Production edit, core test binary | 57.1 s | 51.6 s |
| Test-only edit, core test binary | 13.4 s | 12.6 s |

Panic messages still report `file:line:col` (compiled-in locations). Full `RUST_BACKTRACE` output loses line numbers. Evidence:
`target/validation/core-split-debug/`.

Building `aoww-core` at opt-level 0 (dependencies at opt2) was measured and not adopted. Same session, mean of two timed samples, then one full Core run (`--features real-data-tests`, 3,653 passed in both):

| Case | `iterate` (opt1) | `aoww-core` opt0 |
| --- | ---: | ---: |
| Production edit, core lib | 51.5 s | 8.8 s |
| Production edit, core test binary | 53.7 s | 15.1 s |
| Test-only edit, core test binary | 13.4 s | 13.7 s |
| Full Core suite run | 412 s | 1,166 s |

About 39 s saved per production edit is lost to one full suite run (+754 s), and a separate profile would add another 10–15 GB target directory. Evidence: `target/validation/core-split-opt0/`.

```powershell
python scripts/aoww.py validate build --out target/validation/core-build --target-dir target/validation/core-target --profile iterate --kind test --features real-data-tests --jobs 16
python scripts/aoww.py validate test --out target/validation/core-run --receipt target/validation/core-build/build-receipt.json --data C:/path/to/game-data --data-scope simulation --filter testkit::cached_world --filter save_format_of_a_synthetic_world --test-threads 1 --rayon-threads 8
```

Cargo JSON supplies the actual executable; filenames are never guessed. Archived binaries are read-only and hash-checked. Build identity includes compiled inputs, package, toolchain and compiler hash, features, profile, Cargo configuration and compiler environment. Data, fixtures, test scripts, thread counts and test selection affect execution identity rather than forcing compilation. Leaf identities follow ordinary local module and dependency paths. Unresolved layouts, build scripts or platform dependencies widen to the conservative Rust snapshot. Declare external build-script inputs with `--compile-input`.
New archived executables are copied into a private staging area, checked against the unchanged Cargo output, and then published without replacing an existing artifact. An interrupted copy leaves diagnostics in `archive_staging` in the FAIL receipt. It cannot reserve the final executable path or block a healthy retry. Published artifacts retain the existing per-key paths, schema and collision checks. See artifact publication and storage audit.

Successful test results may be reused only with an explicit `--reuse-result`, an exact current execution identity and intact logs. Reports distinguish reuse from new execution. Failed, stale, partial or corrupted receipts cannot pass. Multiple `--filter` values are OR-selected in one libtest process, so OnceLock and seed initialisation are shared. Changing scripts or docs invalidates execution results, even when the existing binary remains valid.

Artifacts are local to a checkout. Worktrees cooperate through one OS-owned heavy lane; they do not share a writable Cargo target. Cross-worktree source-snapshot and build deduplication is not implemented yet. The owner PID, token, cwd and queue delay are recorded. Owner locks are never removed while held. Normal completion, failure and cancellation release the OS handle.

Wrap other expensive work with the same scheduler:

```powershell
python scripts/aoww.py validate exec --out target/validation/clippy -- cargo clippy --workspace --locked --offline --jobs 16 --no-default-features --features gui -- -D warnings -A dead_code
python scripts/aoww.py validate exec --out target/validation/gui -- python scripts/accept-gui.py --binary ARCHIVED_BIN --test-binary ARCHIVED_TEST --game DATA --fixtures PRIVATE_FIXTURES --out target/verification/gui
```

<a id="初始化與輸入範圍"></a>

## Initialisation and input scope

The existing map and GameData OnceLock caching is retained. A test-only seed is stored per WarMode. Each test gets independently cloned dynamic state and its own Static wrapper. Read-only Arc catalogs remain shared until Arc::make_mut. Arc::get_mut on the outer Static remains usable. Historical migration fixtures bypass the seed and keep their thread-local frozen constructor. Production World::new has no seed cache. `--world-cache off` permits paired test comparisons.

Native offscreen App reopen tests may reuse the already-parsed raw map within the same fixed data case. Each App gets an independent deep clone, while World, Runner, GPU and settings are still re-created. There is no cross-case global cache. The actual scope and the single observations are in map-parse reuse.

<a id="save-test-helpers"></a>

New save and load tests use only the current VERSION. They add no old formats, migrations or old-format expectations. Full round-trips use `World::save_to` and `load_from`, which include the Header and post-load reconstruction. Before corrupting bits, first confirm that the unmodified version reads back successfully. `testkit::load_complete(w, bytes)` also requires complete file bytes. `testkit::world_bytes` and the body encoding of bare `state_all` can only be used for low-level encoding comparisons; they cannot stand in for a save that includes the Header. Existing historical helpers are not templates for new tests.

`--data-scope simulation` is the execution-identity scope of the validation tool. It covers common, history, events, map, country_metadata, root files, DLC text and descriptors, and directory membership. It excludes unmounted DLC art and archive contents, and localisation, gfx and interface. GUI and app artifacts refuse this narrow scope. The identity check of this tool re-reads contents, additions, deletions and observed values. It is a different mechanism from the metadata fast mode of game mounting.

<a id="可選計時工具與報告契約"></a>

## Optional timing tools and report contract

The existing `state-intel` profile exposes `targeted_ai.clone_conditions`, offers, weights and launch, and `targeted_offers.category_cache_check`; the last item is the cost of a test-only assert. Closed category gates: the candidate did not pass the Release benefit condition and has been reverted. Diagnostics and evidence are kept. New rules should first use a minimal synthetic world.

Archives use an independent copy, verify and read-only publish. Different bytes under the same key are still refused. Identical bytes re-verify the Cargo source state and SHA before returning. Automatic content sharing has not been adopted. On ReFS the logical copy size cannot be taken directly as reclaimable space; see storage review.

The cache and output receipts of `validation.test` use compact plain JSON. Since receipt schema 3 (2026-12-08) they, and the build receipts, record each input as its content sha256, file count and observation digests, before and after, not as per-file rows; a build or test that turns STALE also lists up to 50 changed paths per input in `stale_changes`. Earlier receipts are not reused. Other reports are pretty-printed by default. Consumers should parse the JSON and not depend on indentation or line counts. Historical receipts are not rewritten. Measurements of space and local writes are in compact receipts.

Local Cargo is fixed at 16 jobs (24 from 2026-10-08, lowered to 16 by the user on 2026-11-21; hosted CI remains 4), separate from the libtest and Rayon thread counts. The full test suite uses 8 libtest threads. Measured on 2026-11-21 (24 GB machine, core `real-data-tests` lib suite, 3,451 passed, `RAYON_NUM_THREADS=8`, one run each): 8 libtest threads took 163 s with a 1.4 GB peak working set, 16 threads took 205 s with a 2.2 GB peak. Memory is not the limit; more threads are slower, so keep 8 (evidence: `target/validation/mem-test/`). Full data validation uses four-way bounded content reads, re-reads content, and checks file and directory observations and additions and deletions. Daily game mounting can use a persistent metadata index; for conditions and limits see [data mounting](data.md#dlc-mount-cache). A mount index is not cross-worktree build deduplication. Test-only timing does not enter production or saves, and it must keep the original cases' day counts, call counts and thread conditions. Results are judged by input, build and execution identity and complete logs. STALE, failed, partial or damaged evidence cannot PASS. Process sampling at 250 ms and a single local result are not enough to quantify a stable speed gain.

<a id="計時工具使用條件"></a>

## Timing-tool usage conditions

`AOWW_TEST_PROFILE=1` enables test-only hooks; normal CLI and GUI runs have no such timing. Nested stages overlap and cannot be added together. Shared startup is attributed to the first selected case of that process. The original measurement scripts `profile_slow_tests.py`, `benchmark_hash.py`, `benchmark_jobs.py` and `compare_simulation.py` were removed on 2026-11-07; they can be retrieved from git history if needed.

The five profiling modes record the libtest selector and the existing profile tag separately. After the economy and country modules were split, the selectors use the current paths, while the Rust tags keep their existing names. Exact discovery is used. The four ignored cases in a real-data-only artifact are still refused. A slow-tests artifact must be built explicitly; it is not enabled or skipped automatically. The five modes stay at serial 1, and after success or failure they restore the caller's `AOWW_TEST_PROFILE`. `--all-tests` keeps the normal ignored policy and the default 8 workers. A positive integer `--test-threads` can schedule the measurement. It does not change the Rayon pools fixed within each case, and it does not automatically run long runs. Expected passed and ignored counts must be valid; invalid options are refused before execution.

<a id="performance"></a>

## Simulation and performance comparison

The baseline and performance matrix tools use the Cargo target directory
for default output. The matrix defaults to one forward round with one sample
per worker count. For matching checksums, exceeding the threshold on either
median time or the nearest-rank daily P95 fails the comparison.

Only run `aoww bench`, `chronicle` or `eval` in an explicitly scheduled candidate acceptance. Bind them to the same Release, data, parameters and the actual binary. Check results and checksums first, then compare times. Load, initialisation and simulation times are kept separate. A functional change can alter war outcomes and cannot be called a performance gain directly. The historical measurement tables and per-round reports can be restored from Git history.

Stress starts (benchmark only, 2026-12-02): `aoww bench` (and `eval`/`snapshot`) accept `--air-scale N` and `--navy-scale N` (1 to 20, default 1). They repeat every starting land-based air wing, named ship (native OOB, repeats named `#2`, `#3`, ...) and anonymous fleet N times with matching aircraft, ship and submarine pools, so per-wing or per-ship scans and per-entity parallel work are measured under heavy load. They are not game rules, are not saved and cannot be combined with `--load`; scale 1 is the real start and every checksum is unchanged. The load also changes shape (carrier wings, fuel, air bases, dockyards and convoys are not scaled; repeated task forces have no parent fleet), so compare a change only against its own base at the same scale, over short windows. A performance change is kept only if the normal scenarios are not slower and the stress scenario is clearly faster. The bench prints the force census (`starting forces:` and one `forces threads=.. day=..` line per run).

The standard same-source 1/8-worker comparison uses a fresh process per entry, repeat 1, a fixed process mask and external per-entry checksum comparison. The `same` each single-N process prints for itself does not prove cross-process consistency. The parent and child scopes of a profile are not added together, and cross-thread Instant times are not treated as OS CPU time.

On this machine, the cold Release build of this batch failed after about 300 seconds of waiting in project references, from SDL and MSBuild multi-node builds. After the diagnostics were kept, the same source built the identical opt3, thin-LTO and CGU1 artifacts successfully with `--jobs 1`. This is bounded troubleshooting for that native build; the specific IPC root cause is not confirmed. The usual daily 24-job and `iterate` settings remain. The original failure and the successful SDK and CMake records are in the report above.

<a id="build-cache-cleanup"></a>

## Build-cache cleanup

`target/iterate/incremental` grows with feature combinations and failed builds. The maintenance tool is `python scripts/aoww.py trim --limit-gb 15 --dry-run`; after previewing, drop `--dry-run` to clean. One run covers `<profile>/incremental` and the check-only `check-par/<profile>/incremental` under the same target, with one shared limit and one oldest-first order. It deletes starting from the oldest complete session, keeps the newest complete session of each bucket, and protects working and unknown layouts. Every feature, target-kind and mode combination is its own bucket (on 2026-11-21 `aoww_core` alone held 48 buckets and 23 of 28.8 GB), so one session per bucket leaves nothing for that rule to remove; `--stale-days N` (default 3, `0` turns it off) therefore also lets the newest session of a bucket untouched for N days go, still oldest first and only while the cache is over the limit. If the retained floor exceeds the target (default 64 GiB), it reports that the target cannot be reached and does not switch to deleting the whole batch. Deletion uses the shared resource queue, and paths, links and snapshots are re-checked. Executables, dependency builds and validation evidence are kept. A deleted scenario may need rebuilding in future; a retained scenario can still reuse the warm cache.

When an external intermediate directory is used, maintenance must also pass `--build-dir` with the same path. Only locations this project has marked are accepted, and the deletion scope is not chosen from the ambient environment. For measurements, setup and capacity, see NTFS intermediate directory.

When cleanup fails, the CLI prints a single JSON report on stdout, keeps the human-readable error on stderr, and exits with 1.
A failure after the plan has been obtained is preserved by `TrimError.report`. It lists the complete sessions already deleted, the failing phase and path, and up to eight snapshot field differences together with their total. A partial rmtree does not count as a complete deletion, and after a failure `remaining` is null. The plan's estimate of the amount subtracted is not a re-inventory or a physical release amount. When no usable report exists, `removed` is also null.
The tool keeps its owner, link, working-session and snapshot protections. It does not automatically refresh or retry because of hard-link permission changes.
A directory's allocated size does not represent its content, so the snapshot fixes it at 0 to avoid rejecting NTFS 0/4096 variations. Directory membership, type and mode, mtime and ctime, inode and device, and the size of every ordinary file are still checked item by item.
Four synthetic NTFS comparisons of the frozen original are in `target/validation/trim-hardlink-audit-20261102/probe.json`. They prove that a read-only hard link across sessions can trigger protection, but they do not retrospectively prove the cause of changes in earlier real cleanups.

This round additionally cleaned old debug, probe, iteration and flycheck artifacts, and the duplicate DLC extraction caches in the core test working directories. It kept the workspace-shared DLC cache, the original data, saves, Git and `target/validation`. Sizes before and after cleanup, and the per-directory disposition, are recorded in `target/validation/occupation-diplomacy-20261026/`. Regenerable caches are not counted as original game data.
