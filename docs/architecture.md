# Core and Application Architecture

## Hourly simulation and presentation

The hourly scheduler keeps the ordered deadline stages in `sim/hourly.rs`.
Each stage declares its due predicate and next wake-up. Continuous work still
requires a one-hour batch. Maintenance stages run in their original order,
including at the day boundary. The strict-clock integration test compares
saved bytes with and without skipping idle hours. Production uses fallible day
entry points. The old `step_day` helper exists only with `test-support` and
fails the fixture on a rejected day.

After air operations, `split_air_naval_settlement` lends separate mutable
crew and mine ledgers to the two domains. Both read the same surviving wings.
Only substantial paired workloads use the existing simulation pool. The
initial scheduling thresholds are 32 mine receipts and 4,096 potential crew
and wing comparisons. These are tuning choices, independent of game rules.

`aoww-query-model` contains snapshots, map presentation and projections over
state. It has no dependency on command dispatch or simulation crates. Shared
eligibility results live in `aoww-types::outcomes`. Adapters requiring simulation
rules live in `aoww-query::model`. Snapshot assembly sums population by owner
in state order. Player panels reuse one economy and one resource projection.
Parallel resource rows require independent script reads and an existing pool
of at most eight workers. Published worlds still serve as rollback checkpoints.

The current version and validation scope are in [current status](current-status.md); each section describes rules, operations and explicit limitations. During development only the current save format is accepted, and descriptions of old versions are historical; historical test results do not count as current acceptance.

- [Responsibility boundary between core and GUI](#core-gui)
- [Large implementations split into files by domain](#domain-modules)

Crate folders omit the `aoww-` prefix (`crates/core` holds package `aoww-core`, `crates/save` holds `aoww-save`); package and Rust crate names keep it, because a package named `core` would collide with the standard `core` crate.

The application is the composition point for the simulation and the read-only client.
`aoww-core` owns world loading, time advancement, the script runtime, command dispatch
and saves. `aoww-query-model` owns snapshots, view types and map palettes. `aoww-query`
reads shared world and domain types. It receives the remaining rule callbacks through
[`Bindings`](../crates/query/src/bindings.rs), assembled by the [application](../src/client_rules.rs).
Neither query package depends on Core, even for tests. Changing Core alone recompiles
the application while both query libraries remain reusable. Editing shared domain
types can still rebuild both sides.

[World inspection](../crates/world/src/inspection.rs) provides shared read-only
rules for passage, country release, occupation identity, army leader availability
and focus selection errors.
The naval and air simulation lists available bases through its existing host.
These queries need no individual callbacks from the application. The architecture
check includes development dependencies of both query packages.

The land simulation prepares [hourly division modifiers](../crates/sim-land/src/hourly_modifiers.rs).
It keeps commander and membership inputs separate from live country modifiers.
[Scripted army grants](../crates/sim-land/src/scripted_army.rs) use the same
division creation and template refresh callbacks as regular land operations.
[Personnel](../crates/sim-personnel/src/recruitment.rs) takes the deployment
snapshot before queued training, then both recruitment passes share its supply
and province choices. Core supplies the script host and schedules the batch. Air support reductions
remain ordered by division ID and reinforcement rates follow roster order.

[Starting armies](../crates/sim-personnel/src/starting_armies.rs) place
divisions by victory points, province area and ID. Core supplies historical
templates and technology lookups. Starting and trained divisions share their
initial field values, with separate organization and experience rules.

The [daily training queue](../crates/sim-personnel/src/training.rs) checks
owner, veteran and subject manpower before charging any pool. The
[economy simulation](../crates/sim-economy/src/recruitment.rs) allocates
equipment and checks readiness. Personnel processes ties in queue order,
keeps unfinished entries in their original order and deploys completed
entries by priority. These deployments and AI recruitment use the same
supply accounting and province cache invalidation.

[Regional mobilization](../crates/sim-personnel/src/regional/mobilization.rs)
owns daily budgets, grants, refunds, starting reserves and ledger validation.
Core resolves scripted targets and rates in state order before personnel
stages any changes. Grants precede refunds, and a failed settlement leaves
both national reserves and state claims unchanged. Core retains the save
codec and the scheduling of reconciliation.

The intelligence simulation owns [daily command power](../crates/sim-intel/src/command_power.rs)
and deducts active raid reservations from the cap. Core schedules accrual before
experience and retains its public read functions.

The politics simulation owns [election scheduling](../crates/sim-politics/src/elections.rs),
[focus tree transitions](../crates/sim-politics/src/national_politics.rs) and
[script flag updates and expiry](../crates/sim-politics/src/value_flags.rs).
Core evaluates the initial focus scripts, dispatches election events synchronously
and validates the saved state. The election calendar tests run independently with
`cargo test -p aoww-sim-politics --test election_calendar`.

The application evaluates live event scopes and targeted offers at snapshot publication.
Command previews that need to stage effects use a private world copy. The simulation
owns the live dispatcher. `aoww-types::command_error` defines each refusal category and
each domain converts its own errors to it. `aoww-data::world_data::ScenarioCatalog`
exposes borrowed data for panels without exposing loading or mount operations.
[Client integration tests](../tests/query_contracts/main.rs) bind the real rules to the
public projection APIs. Source mounts across crate boundaries are prohibited.

[Core](../crates/core/src/sim/hourly.rs) owns the clock, supply refreshes and
deadlines. The [naval and air scheduler](../crates/sim-naval-air/src/hourly.rs)
orders navigation, search and operations, and aircraft and carrier updates
within each hour. The coordinator still controls when each phase runs.
[Land simulation](../crates/sim-land/src/batch_roster.rs) computes occupancy,
the first division index and reserve membership from the post-landing roster.
[Aircraft coverage](../crates/sim-naval-air/src/aircraft_designs/coverage.rs)
serves AI region scoring, order validation, operation assessment and the
weather-accident scan. Its inputs are scoped to an immutable world snapshot.

[Sea supply](../crates/sim-naval-air/src/sea_supply/funding.rs) can distribute
independent groups of exporters across workers. Shared transit controllers
keep exporters in the same group. The [allocation solver](../crates/logistics/src/fairness/domestic.rs)
also accounts for shared recipients when reusing domestic and import grants.
[Economy](../crates/sim-economy/src/supply/ground_refresh.rs) stores the two
passes separately so repeated refreshes preserve the correct hourly credits.

The hourly scheduler overlaps independent reads in the existing Rayon pool.
A single worker or an active script evaluation frame keeps the serial path.

Every input-size cut-off of a parallel path is a named `Gate` in
[`aoww_types::parallel`](../crates/types/src/parallel.rs); the sizes in the table
below are those gates. Gates change speed, never results. The synthetic test world
is below most of them, so `aoww_types::parallel::force()` in tests, or
`AOWW_FORCE_PARALLEL=1` in a run, opens all of them; the
[parallel paths test](../crates/core/tests/parallel_paths.rs) requires the forced
run to reproduce the serial checksums. Conditions that guard correctness (script
frames, cache bypass, capture) are never forced. `scripts/check_architecture.py`
rejects a size literal beside a parallel call.

| Snapshot | Concurrent work | Ordered result |
| --- | --- | --- |
| [Unit fuel](../crates/sim-land/src/unit_fuel/requests.rs) | Division demand and warm fleet cache probes from 512 divisions and 64 fleets | Resolve design misses in fleet order after joining. Sort requests before national payment. |
| [Fuel grants](../crates/sim-land/src/unit_fuel/prepare.rs) | From 4,096 ordinary requests, plan each country's combined division, fleet and repair grants independently | Debit in country order with repair requests last. Full and empty budgets skip proportional allocation. |
| [Hourly demand](../crates/sim-economy/src/supply/hourly.rs) | From 1,024 divisions, check the prior ground and sea projection while collecting current demand unless truck wear forces a rebuild | Replay credits only after the new demand matches the old vector. |
| [Supply](../crates/sim-economy/src/supply/ground_refresh.rs) | Rail projection and occupation-adjusted demand from 4,096 provinces | Settle domestic allocation before imports. |
| [Naval search](../crates/sim-naval-air/src/naval_spotting.rs) | Ship templates, fleet identities, contacts and air observation geography from 128 fleets | Keep the fuel callback on the caller. Traced searches retain lazy geography. |
| [Land preparation](../crates/core/src/sim/world/world_hourly/prep.rs) | HQ and air support protection, diplomatic passage, active ciphers and scratch buffers alongside country and state modifiers from 192 states | Record air superiority failures first, then protection failures in country order. |

These thresholds control scheduling only. Work joins before the next mutation.
In the profiler, fleet probes and the ordered merge both contribute to fuel
fleet timings. Their invocation count does not measure national fuel payments.

Core schedules the hourly land phases. [Combat](../crates/sim-land/src/combat_phase.rs)
and [movement](../crates/sim-land/src/movement_phase.rs) execute in `aoww-sim-land`.
Enemy assessments and movement use fixed input ranges. Each range returns its
deltas in roster order. The coordinator commits shared totals, captures and
events in the original order. The [day's issue ledger](../crates/sim-economy/src/issued_ledger.rs)
freezes actual holdings by division ID and projects them into the current roster.

The [production planner](../crates/sim-economy/src/production_plan.rs) and
[factory capacity](../crates/sim-economy/src/factory_capacity.rs) belong to
`aoww-sim-economy`. Core schedules settlement and can supply a read-only
observer to the same day transaction. The observer is for disposable CLI runs.
Reports read the exact pre-production market receipts, including convoy losses.
No observer data enters a save or a simulation digest.

`aoww-types` holds dependency-free weather/resource vocabulary, the missing-slot sentinel, typed IDs (`CountryId`, `ProvinceId`, `StateId`), `IdIndex`/`IdSlice` helpers and the shared SplitMix64 stream;
`aoww-data` owns defines, terrain, resource parsing, the pure occupation identity
selector, faction/peace/license/technology-sharing catalogs, and the aircraft
catalog/draft/validation closure. Its GateContext stays implemented by Core's
World adapter; catalog semantics and duplicate resolution remain Data child modules.
Data also owns the single shared SHA-256 implementation used through Core's shim.
Country modifier value types, fixed/numeric source semantics and the unchanged
registry are in Data too. Core keeps source aggregation (compute), VariableStore
and its save codec, and reexports existing modifier paths. The 19 pure modifier
tests are in Data; five loader integration tests stay in Core.
[Scope history](../crates/script-ops/src/scope.rs) tracks typed ROOT, FROM
and PREV bindings. Targeted and occupation callbacks establish their
initial scope chain when entering the frame. Scope guards stay on the
entering thread and restore the previous history on unwind.
Core validates world references, reads operands, owns the daily calendar and
commits changes. The [evaluation stack](../crates/script-ops/src/evaluation.rs)
keeps temporary variables, arrays and loop budgets local to each thread.
Nested calls for the same world share a frame. Isolated calls restore the
outer stack on exit. [Numeric operations](../crates/script-ops/src/numeric.rs)
validate variable conditions, preserve expression order and plan updates.
Core checks whether a native zero divisor qualifies for the special rule.
The script operations crate depends only on the parser and also handles
argument binding, array edits, three-valued conditions and effect branches.
State
repairs and monthly population growth live in `aoww-sim-economy::state_ticks`.
The hourly equipment snapshot is local to one simulation day. Reordering or
replacing divisions rebuilds the indexed view, and explicit invalidation drops
the matching frozen issue and origin record. No cache is serialized.

Data depends only on types and the PDX parser (`aoww-script`). `aoww-rules` owns pure supply graph
search, allocation and ordered peace quote multiplication with no dependencies;
core owns their World and profiling adapters and also uses the navy leaf crate. `aoww-navy` also owns the naval search contact runtime (`aoww_navy::naval_search`: contact identities, hourly progress, source quality clocks, access checks and their save encoding); Core builds its `SearchRules` from defines and supplies live identities and hostility.
`aoww-tactics` owns the complete land-tactics catalog and deterministic stateful selection kernel; it depends only on script/types. Data responsibilities remain unchanged. Core owns World adapters, actual battle-state lifecycle and Saveable codecs. Original Core tactic module paths reexport the same leaf types; only current_modifiers becomes public for Core consumers. The shared RNG has one Types implementation and the Core util path is a reexport, not a wrapper.
`aoww-air-combat` owns pure air settlement, roles, Rules and AirStats with zero dependencies. Core owns World/Data adapters and wing mutation, and reexports the same AirStats type at its existing path. Non-generic backends preserve callback and arithmetic order; the 29 synthetic cases have an independent local test entry. See the boundary and validation report for measured limits.
`aoww-operatives` owns the operative recruitment pool and recruitment runtime (script only); `aoww-air-service` owns the aircraft service runtime (serde only; its tests use Data's designer chain as dev-dependencies). Core reexports both at their original `aoww_core::operative_recruitment_*` and `aoww_core::aircraft_service_runtime` paths and keeps the World adapters, events and save wiring. The operative runtime's inspection helpers for Core tests sit behind its `test-support` feature.
`aoww-economy` owns the daily resource-market matching (which seller fills each deal) and the trade state (`Trade`, `TradeState`: imports, daily resource books, route cache, their save encoding), the equipment trade records (`MarketOffer`, `PurchaseContract`, `EquipmentSubsidy`, `ProductionLicense`, the license source, access, request and derivative records, and the imported-model license snapshots and licensing state with their request epoch), the production records (`EquipmentPolicy`, `EquipmentConversion`) and the scripted equipment reward records (`EquipmentReward`, `EquipmentRewardSnapshot`), and the naval design and dockyard work-order records (`NavalDesign`, `NavalHistoricalDesign`, `NavalEquipmentSnapshot`, `NavalWorkOrder`, name reservations, port repair policies) with their save encoding (schema markers behind its `layout-proofs` feature), and the equipment design records (`Stats`, `DesignPlan`, `EquipmentDesign`, `AircraftDesignProfile`); it depends on types, save, logistics (for `EquipmentType`) and serde. Core's `WorldMarket` adapter answers its narrow `MarketWorld` questions and keeps the lazily filled land/sea route caches in the same call order; the daily market run that reads other domains, contracts and admission stay in Core, which reexports both types at `aoww_core::sim`.
`aoww-diplomacy` owns pure opinion arithmetic (template bounds, monthly decay, whole-point truncation) and the subject state (`SubjectState`: overlords, autonomy tier, freedom score and its sub-point remainder, the score arithmetic, consistency check and save encoding) and the world-tension state (`WorldTensionState`, `TensionEntry`, `TensionCause`); it depends on save and serde. Core keeps opinion state, the daily autonomy tick, tier changes, tension changes and the define/template lookups, and reexports these types at `aoww_core::sim`.
`aoww-country` owns the per-country script progress records (`FocusState`, `DecisionState`, `MissionState` with `ActiveMission`, `ResearchState` with `ResearchBonus`, `PoliticsState` with `Ideology`, `PoolState` with `ConscriptionLaw`, `DoctrineState` with `DoctrineProgress`/`MasteryBank`/`MasteryTimedEffect`, `ExperienceState` with `UnitMasteryDaily`, `TechSharingState`) and their save sections, including the read checks that need only a count or a `known` predicate; it depends on save and serde. Core runs the focus, decision, mission, research and sharing scripts, data lookups and the technology aggregates rebuilt after a load, and reexports the types at `aoww_core::sim` (`ActiveMission` also at `aoww_core::save`, `Ideology` at `aoww_core::country_ai`).
`aoww-intel` owns intelligence rules and state that need no `World`: the combat/captive intel source pools (`IntelSourcePool`, `IntelPoolRule`), their daily settlement, decay, caps, save records and load check, and the land/naval/air combat gain formulas; and the geographic networks and operation tokens (`IntelNetworkState`: records, save encoding with its `layout-proofs` schema marker, load check, posting/recall/token bookkeeping, and the anchor-gain spread over a state graph); and the operative actor and event-queue records (`OperativeEventState`: actors, hook frames, envelopes, deaths, slot locks, country generations, their save encoding and the identity/order/range load check); and the persistent operative missions (`OperativeMissionState`: mission kinds, posts, bilateral influence, the stacking and fixed-point helpers, save encoding and load check); the operative lifecycle records (`OperativeLifecycle`: refresh clocks, generated candidates, trait progress, deaths, save encoding and load check); and the operation effect receipts (cipher completions, direct intel rewards, coordinated covert strikes, their keys, save encoding and load check); and the operation preparation bills (`IntelPreparationState`: frozen phases, factor, equipment cargo with its lots, factory work, completion counters, the cost scaling, save encoding and load check); it depends on save, logistics (for equipment lots) and serde. Core's `intel_sources`, `intel_networks`, `operative_events`, `operative_missions`, `operative_lifecycle`, `intel_operation_effects` and `intel_preparation` adapters supply liveness, state control, the state graph, agencies and operatives, country and operative modifiers, captives, radar coverage, the per-node strength update, event execution and the catalog/generation checks, the daily mission and lifecycle ticks, reward grants and strike flights, bill planning, collection and refunds, and reexports `IntelPoolRule` at `aoww_core::intel_visibility`.

`aoww-logistics` owns logistics state that needs no `World`: the named land equipment lots (`EquipmentLots`, `BatchModel`, `EquipmentBatchKey`, `AssignedEquipment`, `NamedInventory`) with their save encoding (its schema markers behind the `layout-proofs` feature), origin and batch-property checks, and the take/split/retain arithmetic, plus the kit-slot count `KINDS` and the stable equipment kinds and armour families (`EquipmentType`, `TankClass`, `BASIC_KINDS`; Core keeps the archetype resource-cost lookup); the lend-lease agreements and lines (`LendLease`, `LendLeaseLine`) with their save encoding; and the supply truck records (`HubTruckAllocation`, the `TruckWearState` wear ledger) with their save encoding; and the physical cargo records (`SeaRoute`, `LendLeaseShipment`, `SeaSupplyShipment`, donated missile origin chains, train model lots) with their save encoding and the missile-lot arithmetic; and the fuel and supply ledgers (unit and airport fuel stores, naval fuel requests, the national fuel debit with its fractional carry, the supply fairness carry) with their save encoding; and the division equipment deficits (`EquipmentDeficit`); it depends on save and serde. Core reexports them at their old paths (`sim::equipment_inventory`, `sim::KINDS`, `sea_route::SeaRoute`, …), keeps route finding, and keeps the aggregate stocks, production draws, lend-lease accrual, dispatch and shipments, truck wear sampling, hourly fuel refills and consumption, supply settlement and every decision to move equipment.
`aoww-save` owns the save byte format: the file header (magic, `VERSION`), the `Bin` field codec, `Saveable` for primitives and std containers, name-keyed maps through `MapValue`, and postcard serde sections. It depends only on types (for `WeatherCondition`), serde and postcard. Navy, tactics and aircraft service implement `Saveable` for their own records through it; Core reexports `Bin`, `Header` and `Saveable` at `aoww_core::save` and still decides which fields a save holds and in what order.
Peace quotes borrow catalog rows and pass opaque enable payloads to a lazy callback;
faction reference validation, script scopes, diagnostics and final rounding remain in core.
The executable requires `app`; `gui` adds rendering/window
dependencies. Defaults retain the original GUI/accessibility entry point.

`scripts/check_architecture.py` checks the core's default, real-data and
test-support dependency graphs, rejects app/graphics imports in core sources,
prevents root recompilation of core sources and checks the production GUI query
boundary. Outside tests, no application source (GUI, CLI, player JSON or runner)
may assign to or push into `World` fields; front ends change the simulation through
commands or core methods such as `World::set_peace_conference`. It also requires types/rules/air-combat to have zero dependencies, limits data/tactics to their
intended local leaf dependencies (including dev/build/target/optional edges), and
rejects source paths/includes that compile another crate's source. All leaf/core
sources live in their respective `crates/*/src/`
directories; the root `src/` contains the application. Root compatibility
reexports are not second copies of the simulation.

The original `aoww_core::defines`, `terrain`, `occupation_identity` and
`sim::{WeatherCondition, NONE, res}` paths are kept through reexports, with the same type identity.
Cross-domain native tests stay in Core; data-parsing tests run independently in Data.
This batch is a bounded pilot: `aircraft_data` still needs TechData; equipment still needs
EquipmentType / missile rules; game_data's BorderWarTraitCatalog still involves
leader illness / abilities and terrain vocabulary, so it stays in Core.
Further moves must first untangle these concrete dependencies; measurements are in the split plan.

The pure supply rules take Graph / Root / Node, demand, reserved budget and the fairness carry, and return the allocation result.
Core keeps the World snapshot, the path-cache lifecycle, fairness state and saves; rules contains only the existing thread-local route buffer pool.
A static generic SupplyProfiler connects the original ten kinds of timers / counters back to Core; standalone rule tests use NoopProfiler.
Production calls of the generic rules are still monomorphised at the consumer, so the benefit of the separate crate is mainly local testing; it does not guarantee faster full Core compilation or game speed.

<a id="core-gui"></a>

## Responsibility boundary between core and GUI

Army, government/intelligence/diplomacy, production/research,
state/logistics, equipment designers, navy/air, doctrines, peace, factions,
wars, country appearance and map orders consume semantic core projections or
scoped query services. GUI panels do not receive World. App retains its current
World and Runner, uses queries to assemble panel data and sends the existing
Commands through Runner. Selection, eligibility, capacity and model validation
run in core; localisation, images, screen coordinates and presentation sorting
remain in the application. Pure geometry catalogs and the existing published
Snapshot remain shared read inputs.

The adapters preserve the original mix of live state and Snapshot, candidate
order, rejection order and command identifiers. The autonomy check now evaluates
country FROM without cloning World and keeps a bound state FROM's priority.
Test-support fixture helpers let existing app tests exercise private core state
without opening those fields to the application. No save format or fields,
gameplay rules, AI policy, Runner publication semantics or cache settings change.
No runtime-speed claim is made.

This completes the defined item-3 boundary. It does not promise an additional
six-crate layout or a new minimal Snapshot/Command type system. CLI and Runner
still coordinate core World lifecycle; the public core API and shared domain
types can be refined separately when a concrete use requires it.

<a id="陸軍視圖範例"></a>

## Threads of the game session

[`SimRunner`](../src/runner.rs) is the handle the front ends hold; the loop behind it is
[`runner/sim_thread.rs`](../src/runner/sim_thread.rs). The simulation thread only copies the
world for a save. [`runner/writer.rs`](../src/runner/writer.rs) encodes and writes the copies on
one more thread, in the order they were asked for, and the outcome is published when the file
is finished. `completed_ticket` does not pass an unfinished save, so a caller that waits for a
ticket still finds the file. A load, a reset or a player-API file request first waits for the
saves in progress, and quitting does too.

## Army view example

`query::army_panel(&World, player)` builds `view::army::ArmyPanelView`, computing identity, members, command capacity and tactical semantics in the core. The GUI only does localisation, positioning, drawing and command submission. Existing source files are still compiled by the core through explicit module paths, and the root crate uses compatibility reexports.

<a id="domain-modules"></a>

## Large implementations split into files by domain

[Core](../crates/core/src/sim.rs) coordinates simulation and dispatch. The
[loader](../crates/core/src/game_data.rs) separates parallel catalog loading
from country history parsing. [World initialization](../crates/core/src/sim/world/world_initialization.rs)
passes scenario inputs to [World Init](../crates/world-init/src/lib.rs).
That crate constructs country and military state, maps provinces to states
and builds the railway graph. It takes shared types and slices, so it can
run without Core, AI, Query or the application. Core assembles the resulting
world and refreshes derived values. Recruitment reads the refreshed country modifiers. The opening
production plan runs after train stock is initialized and before supply spreads.

The AI, naval and air, economy and politics hosts each compose two narrower
traits. Functions that need only one set of callbacks accept that trait
directly. AI operations and construction use separate interfaces in
[the AI API](../crates/ai-api/src/lib.rs). Shared map queries read
[World helpers](../crates/world/src/helpers.rs) directly. Equipment design
and license lookups stay inside the economy crate.

[Script conditions](../crates/core/src/script/conditions.rs) keep the
existing dispatch order across country relations, scope changes, flags,
country statistics and state conditions. State, character and political
[effects](../crates/core/src/script/effects_extra/world_mutations.rs) remain
separate. [Air and naval command dispatch](../crates/core/src/sim/world/cmd_air_navy.rs)
owns batch synchronization. Its wing, fleet and range modules handle
individual commands and reachability.

Command routing keeps the outer `match` thin: `apply_army` and `apply_economy` route each large variant to its own `army_*` / `eco_*` handler method (bodies unchanged, parameters are the variant's fields by reference), and every `OperationsCommand` variant goes through `apply_operations` instead of living in `apply_command`. The per-batch preparation tables of the hourly land loop (CAS damage reduction, division fuel ratios, issued equipment, land reinforce rate) are built by `sim/world_hourly_prep.rs`; `hours_batch` only calls them. These are pure moves with no change to rules, call order or save bytes.

`World`'s fields are grouped by domain into sub-structs (`sim/world/world_state.rs` holds `World`; the sub-structs are in `world_static.rs`, `world_domain_state.rs` and `world_runtime_state.rs`): `naval` (NavalState), `air`, `strategic` (nuclear weapons, missiles, anti-air missiles), `intel` (intelligence and operatives), `logistics` (railways, supply hubs, supply network), `factions`, `war` (wars, war goals, peace conferences, air and sea zone control in `war.zones`), `focus`. Sub-struct fields keep their original `pub` / `pub(crate)` visibility and drop the redundant domain prefix (for example `naval_runtime` → `naval.runtime`). `state_all` and each `Saveable` read and write the same fields in the original order, so the grouping does not change the save bytes. New fields of the same domain go into the corresponding sub-struct, not directly onto `World`. The hourly land-combat buffers live in `combat` (`CombatScratch`), the per-state factory, dockyard and infrastructure arrays in `buildings`, the sea, carrier and navy-role state in `naval`, and the fuel, train and rail-cache state in `logistics`. Compliance and collaboration state is in `occupation`, leader, advisor and medal state in `people`, army ability, HQ and reserve state in `army_command`, event scheduling in `event_queue`, per-country runtime tables in `countries` (`CountryRuntime`) and per-state tables in `state_grid` (`StateGrid`). The per-day order and flow fields and entrenchment are in `combat`, the railway snapshot and connectivity cache in `logistics`, the script influence, weekly bombing and convoy counters, dynamic-country and casualty trickle tables in `countries`, and the state-control watch and per-province weather in `state_grid`. The coordination settings of the intelligence agency are in `intel.coordination`, the equipment deficits in `equipment`, the CAS ground-AA receipts in `combat`, and the human country, command journal, game rules and data configuration in `session` (`SessionState`). Equipment stockpiles, captured stock, designs, named inventory, refit policies, conversions and template locks are in `equipment` (`EquipmentState`), and per-state resource and sabotage tables in `resources`. Decisions, targeted decisions, war goals, technology sharing and world tension are in `statecraft` (`Statecraft`). Opinions are in `diplomacy.opinions`, governments in exile in `people.exile`, operative recruitment in `intel.recruitment`, doctrines in `research.doctrines` and the next division id in `army_command.next_div_id`. Trade, lend-lease and the equipment market are in `commerce` (`Commerce`), the player's selectable missions in `statecraft.missions`, civil wars, border wars and raids in `war.conflicts`, and the land-battle tactic state in `combat.tactics`. Troop and sea transit (paradrops, lifts, sailings, landings) is in `logistics.transit`, subject and autonomy state in `diplomacy.subjects`, the fleet registry in `naval.fleet_registry`, aircraft service, design profiles and aces in `air.air_service`, special projects in `strategic.special_projects` and military industrial organizations in `production.mio`. `scripts/check_architecture.py` caps the number of fields on `World` (`WORLD_FIELD_LIMIT`, currently 37, which is also the current count); a new field must either replace one or go into an existing sub-struct, and the cap is lowered when more fields move out. It also enforces `CORE_WILDCARD_IMPORT_LIMIT` (337), `IMPL_WORLD_METHOD_LIMIT` (3,436), `RAW_COUNTRY_PARAM_LIMIT` (1,096) and `SIM_TO_QUERY_VIEW = 0`.

Oversized files are split into a thin entry file plus a same-named folder of cohesive submodules, with unit tests moved into sibling `*_tests.rs` files or topic folders. Examples: `sim/economy/supply.rs` (with `supply/` holding `network`, `network_cache`, `railway`, `hourly`, `sea_funding`, `seeds`, `domestic_plan` and `ground_refresh`), `sim/land/unit_fuel.rs` (with `unit_fuel/` holding `types`, `prepare`, `requests`, `ratios`, `division`, `buffers`, `activity` and `base_fuel`), the naval-invasion tests (topic submodules) and the land-tactics runtime tests. These are pure moves: method bodies and call order are unchanged, so results stay bit-for-bit identical. The same applies to the tooling: `scripts/validation.py` keeps the orchestration entry points (`build`, `run_tests`, `run_full`) and re-exports every moved name, while manifests, process/lane handling, output parsing and archiving live in `validation_manifest.py`, `validation_process.py`, `validation_parse.py` and `validation_archive.py`; its tests are divided into `test_validation.py`, `test_validation_exec.py` and `test_validation_full.py`.

The country fields of player commands (`owner`, `seller`, `subject`, `exile`, `enemy`, `ally`) use `aoww_types::CountryId`, and domain command handlers also take `CountryId` where converted (ratcheted by `RAW_COUNTRY_PARAM_LIMIT`) and return structured `CommandError` without implicit `From<String>` / `From<&str>`; World's remaining internal per-country arrays are still indexed by `u16`, wrapped with `CountryId(..)` at the boundary and unwrapped with `.raw()` / `.index()`.

`gpu/app.rs` keeps the shared App types, startup and asset preparation; `gpu/mod.rs` keeps the frame methods that need to coordinate the world lifecycle directly; screenshots and panel validation are in `gpu/screenshot.rs`. The remaining methods are split into `app_*.rs` files by snapshot, overlays (`app_overlay.rs`, `app_overlay_hud.rs`, `app_overlay_popups.rs`), map input, plans, sessions, economy, intelligence, diplomacy, armies, operations, command dispatch (`app_dispatch.rs`, `app_dispatch_hud.rs`, `app_dispatch_modals.rs`) and input, with the window-event trait in its own `app_window.rs`. Moved methods use `pub(super)` to keep their access scope within the GPU module; panels still use semantic queries and Commands.

The core entry point loads modules in its own crate; the World and defines submodules keep the necessary explicit paths, and the App only reexports core modules. Method contents and the expansion order of defines were compared independently during the split; the differences from removing old saved fields are recorded separately in v217 and are not lumped in as a pure move.

<a id="共用工具與測試-api"></a>

## Shared utilities and test API

`crates/core/src/util.rs` keeps the numeric constants in source order; the SplitMix64 sequence has a single implementation in `aoww_types::rng` and is reexported by util, and SHA-256 uses the single implementation in `aoww_data::fingerprint` through a shim; the existing public Core hashing entry points are unchanged. Inner constants in the technology file still override outer ones. `src/gpu/ui_helpers.rs` belongs to the App and unifies element-tree lookup, first-hit rectangle, row name plus key, and identical buttons; hidden lists are passed in by each panel.

### Randomness

Every random draw of the simulation goes through `aoww_types::rng`. A draw is a pure function of a `Stream` and the keys it is about, such as `rng::chance(Stream::NavalAccident, &[day, ship], p)`: there is no generator state to advance, so the result cannot depend on the worker count, the order systems run in, or whether a save was loaded in between. Each system has its own `Stream`, whose salt is derived from the stream's name, so two systems that key a draw by the same day and id still draw unrelated numbers. Keys are mixed in order and with their count, so `[a, b]`, `[b, a]` and `[a, b, 0]` are different draws. A battle or a name that needs several draws seeds a `StreamRng` from its stream and keys and steps it in a fixed order.

A new random rule adds a `Stream` variant (its name is part of the outcome, so renaming one changes results) and passes every id the draw is about as its own key, instead of packing or xor-ing ids into one word. `scripts/check_architecture.py` rejects the SplitMix64, Murmur3 and xxHash mixing constants in simulation crates outside `rng.rs`; the few fingerprints that use one for a cache key are listed with their count and reason in `MIXER_ALLOWLIST`. Randomness outside the simulation (sound, assets, the GUI) stays separate and is not checked.

Iteration order is part of the outcome too. `HashMap` and `HashSet` use a random seed per process, so the workspace denies `clippy::iter_over_hash_type`: data that the simulation walks (modifier maps, building, doctrine and template definitions) is kept in `BTreeMap`, and a loop over a hash table is allowed only with `#[expect(clippy::iter_over_hash_type, reason = "...")]` saying why its order cannot reach the result, for example because the list is sorted right after.

Alternative wrappers and diagnostics called only by tests are compiled under `cfg(test)`; Core entry points needed by App tests use `cfg(any(test, feature = "test-support"))`. Production player commands, semantic queries and physical consumption chains are kept. Old wrappers with no callers are deleted outright, with no idle compatibility layer kept; native IDs, base-model licensing and AI comparison switches still in use are judged separately by their actual use. Cleanup and the later icon / gameplay scope are in the batch plan.
