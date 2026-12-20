<a id="海軍船坞與海上運輸"></a>

# Navy, Dry Docks and Sea Transport

The historical batch validation and version migration records are in Navy validation history.

This document keeps the implementation records for each version. "Not yet implemented" and NOT_RUN describe only the batch of that time. Current sea refueling has formal player commands, physical transport costs and range, and night search has an hourly and position model. The current gaps and validation scope are governed by [current status](current-status.md).

<a id="detection-modifiers"></a>

## Naval search modifiers (engine rule, 2026-10-26)

- **`spotting_chance`**: the search progress of the observing country is multiplied by (1 + value).
- **`spotting_chance_against`**: when searching for ships of the target country, the progress is multiplied by (1 + the target country's value).
- **`navy_visibility`**: the visibility of the target country's ships is multiplied by (1 + value).
- **`night_spotting_chance`**: night is determined from the observing fleet's real sailing position and the local hour. Only ship-search sources are multiplied by max(0, 1 + value); radar, air and cipher sources are not amplified. It does not apply during the day or when the position is unknown, and a zero modifier keeps the existing bit-for-bit results. The native military spirit selection entry is listed separately as a feature fix in this round.

The values come from the sum of country modifiers. When all are 0, the result is identical bit for bit to before.

<a id="carrier-positioning"></a>

## Carrier air power and positioning (engine rule, 2026-10-26)

The following engine rule is designed in-house and does not claim to be equivalent to the original.

- **Carrier air power**: the combined power of one side's carriers on station. Each carrier = number of aircraft it can sortie from its deck × min(1, aircraft count ÷ `CARRIER_PLANES_AMOUNT_FOR_POSITIONING` (50)). Aircraft that are airborne or under maintenance are not counted.
- **Positioning penalty**: when the opponent's power is higher, our positioning is reduced by min(`MAX_CARRIER_RATIO_POSITIONING_PENALTY_FACTOR` (0.2), `HIGHER_CARRIER_RATIO_POSITIONING_PENALTY_FACTOR` (0.2) × (opponent ÷ ours − 1)). When we have no carrier air power and the opponent does, the penalty is the full 0.2.
- **Engagement strategy and retreat**: see [naval engagement judgment](#naval-engagement). Carrier power affects naval combat only through positioning.
- **Full investment**: "when ships are built at full dock capacity, the build time matches the original" is a final live-acceptance item and is not written up as a rule.

<a id="naval-combat-modifiers"></a>

## Naval combat coefficient modifiers (engine rule, 2026-11-08)

- **`naval_coordination`**: naval coordination, which affects naval gun hit chance (hit chance is multiplied by `1 + coordination × 0.1`).
- **`screening_efficiency`**: screening ship efficiency bonus, which scales our own screening efficiency (multiplied by `1 + screening_efficiency_factor`).
- **`positioning`**: naval combat positioning bonus. The country positioning bonus is injected into `PositioningSide.bonus`, increasing the positioning advantage.
- **`convoy_retreat_speed`**: disengagement speed bonus for transport convoys (`ShipRole::Other`). It is added to `naval_retreat_speed` to scale the hourly retreat distance.
- **`naval_critical_score_chance_factor`**: critical hit and critical score chance modifier, applied to the critical-hit chance after a naval gun hit (multiplied by `1 + critical_score_chance_factor`).

Tests: `naval_ship_combat::tests`, `sim::naval_condition::tests::convoy_retreat_speed_scales_other_ship_retreat`.

<a id="naval-engagement"></a>

## Naval engagement judgment (engine rule, 2026-10-25)

Once hostile ships in the same sea area have been detected, combat no longer starts unconditionally:

- **Strength** (Lanchester square law): `S = firepower × durability`. Our side uses real surviving ships; the enemy side uses still-valid legal observation snapshots. See [convoy and intelligence estimation](#naval-information-assessment). Firepower = Σ (light guns, heavy guns, torpedoes × matching efficiency) × (1 + damage modifier). Efficiency blends the native `AGGRESSION_*_EFFICIENCY_ON_LIGHT/HEAVY_SHIPS` according to the known enemy capital-ship (including carrier) HP ratio. Durability = Σ HP × armor efficiency ÷ (1 − defense modifier, minimum 0.1). Armor efficiency = armor ÷ the HP-weighted best penetration of known enemies × `AGGRESSION_ARMOR_EFFICIENCY_MULTIPLIER`, clamped to `AGGRESSION_MIN/MAX_ARMOR_EFFICIENCY` (the maximum is used when no known enemy has penetration).
- **Aggression**: values are taken from the native `AGGRESSION_SETTINGS_VALUES`. A side takes the most aggressive value among its fleets. AI fleets look up `AGGRESSION_LEVEL_BY_MISSION_WEAKER／STRONGER_OR_EQUAL` by mission (the former is used when the local strength is weaker; with −1, weaker gives low, otherwise medium). The AI does not currently assign strike fleets, so a 0 in the table (no engagement, patrol mission) is also treated as −1; otherwise there would be no naval battles between AIs. Restore this once the AI assigns strike fleets. Player fleets and ships without a fleet default to "medium". Named fleets can override the value to 0–4 through [player engagement control](#naval-player-engagement), saved in v212.
- **Starting combat**: a new battle requires that at least one side has detected the other and satisfies `S_own × aggression ≥ S_enemy`. Otherwise no battle begins. Ongoing battles are not affected.
- **Disengaging during combat**: after the minimum battle duration in hours has passed, if `S_own × aggression × 0.8 < S_enemy` in a given hour, that side's ships and any with organization ≤ 20% enter the existing disengagement roll and escape accumulation.

The disengagement hysteresis of 0.8 (`naval_aggression.retreat_hysteresis`) is an engine constant (approved by the user on 2026-10-25). For player commands and interface, the repair-to-combat threshold and the submarine escape ratio, see [player engagement control](#naval-player-engagement). Convoy strength and intelligence error are already wired into the same start and retreat judgment; see [convoy and intelligence estimation](#naval-information-assessment) for the rules.

<a id="native-submarine-flow-20261012"></a>

## Native submarine missile cross-stage verification (2026-10-12)

Two new `missile_original_data_built_*` regressions were added. They read the local native hull and modules, equipment, defines, technologies, special items, raids and building data. On a small map they run the actual `queue_named_ship`, dock completion, fleet departure, reloading, launch, platform invalidation, a full `save_to/load_from` and flight settlement. Ship-building progress is set to the last 0.01 IC before completion, and the actual dock consumer pays for it. The 12 missile bodies are supplied to the inventory fixture by a legal native model. This only verifies the ship-completion wiring and the consumption of physical launches; it does not replace full military-industry or dock investment, or original build-cost acceptance. The Gotterdammerung is enabled, and the native pre-loaded rocket and nuclear-missile submarine branch without Man the Guns is used. This does not replace a per-DLC matrix.

The conventional missile cases check the native capacity of ten per slot, overflow and the atomic rejection of loading and unloading at sea, that launch deducts only one loaded missile, that a sunk ship destroys unfired remaining missiles while keeping already-fired flights, and that a full save-load-continue and a retry at the same arrival hour do not cause double damage. The nuclear case uses 14 small daily preparation ticks to verify the native 14-day threshold. Before firing, a sinking cancels the launch and returns the reserved warheads and command points. After firing, when the platform changes hands, the old holding country's launcher is cleared and the fired snapshot continues. Actual native success and failure sampling is kept, and a guaranteed-success nuclear strike is not assumed. A successful result goes through the formal military deadline settlement. The nuclear strike is scheduled 2 native hours after arrival, and the full bytes are compared only at the completed daily save boundary. At the moment of arrival, the exact hourly checksum retry is checked first, so that a transient mid-state is not treated as a saveable daily boundary.

Both native regressions in this section and the one existing native model definition check are all **PASS / 0 ignored**. The 9 synthetic tests in the same batch and the core and App GUI no-run builds also passed; see consolidated evidence. Platform production code was not changed. Failures of the first round's save boundary and of the fixture that missed the nuclear-strike schedule are kept on record. The complete original missile trajectories, full military and ship-building investment, per-DLC testing, long runs and genuine external legacy saves still await final acceptance.

<a id="submarine-family-gate-20261012"></a>

## Conventional missile admission after submarine refit (2026-10-12)

Physical submarine missile platforms already have a module and slot chain, loaded physical missiles, range, flights and raid consumption. The "not yet implemented" note in the early section below reflects only that historical version. A new candidate fixes a gap in the conventional launch pre-check, which did not then verify `missile_launcher_accepts`. After loading guided or ballistic missiles, if the physical ship has been refitted into a nuclear-only SLBM module, the launch must be rejected even when the slot and position are still valid. The read-only pre-check and its retry do not change inventory, source, loading, flight ID or checksum. Subsequent existing reconciliation handles the no-longer-compatible loaded missiles under the established rules, and no refund is added.

The source is the two launch modules' `allow_equipment_type` in `common/units/equipment/modules/00_ship_modules.txt` of the local 1.19.3 data. The physical-ship `finish_refit` regression and the native module case have been added from source. The syntax and whitespace checks pass. Compilation, behavior and the native fixed-point check are **NOT_RUN**. The complete naval engagement strategy and the remaining original-game comparisons are still incomplete.

<a id="naval-light-recon-20261006"></a>

## Named dock projects and repair

<a id="naval-light-recon-20261006-操作入口"></a>

### Operation entry

The "Dock / Ships" tab of the navy panel opens a paged menu. You can choose an available model to build one ship, and switch the delivery port and adjust the requested dock count. After selecting an existing ship, the same model list is used for refit. Illegal targets show the reason for rejection immediately. Project rows show IC progress, requested and actually allocated docks, and offer pause, cancel and complete. Ship rows show the real ShipId, model, HP, repair scheduling status and repair pause. The repair limit can be adjusted down to 0.

The native player JSON `player.query` with `topic: "navy"` provides `capacity/design/port/work/ship` rows and still uses the existing paging. The action values supported by `player.command` are:

| kind | Parameters |
| --- | --- |
| `navy_build` | `hull`, `variant` (may be null), `name`, `port`, `dockyards` |
| `navy_refit` | `ship`, `hull`, `variant`, `dockyards` |
| `navy_work_pause` | `id`, `paused` |
| `navy_work_cancel` | `id` |
| `navy_repair_limit` | `limit` |
| `navy_repair_pause` | `ship`, `paused` |
| `navy_port_repair` | `port`, `priority` (0 low / 1 medium / 2 high), `enabled` |
| `navy_refit_scuttle` | `id` (refit project ID) |
| `naval_design` | `hull`, `name`, `source` (may be null), `modules`, `upgrades`, `mio` (may be null) |
| `naval_design_obsolete` | `design` (design ID), `obsolete` |

For the light-tank recon rule, see [land forces](land.md#light-tank-recon). As before, read the observation's `player_revision` first, then supply a unique `command_id`. Both the GUI and JSON pre-check the actual running API, and the core Command handler checks again. The organization designer provides a separate "Light tank recon company" option, which is mutually exclusive with cavalry and motorized recon. The new US and Japan game starting templates keep this identity directly. Historical light-tank production lines can be adjusted in the existing production and model menus.

<a id="naval-light-recon-20261006-真实实现"></a>

### Actual implementation

- The build queue records cost and progress per ship, by specific hull, variant, name and delivery port. On completion it registers a real ship, keeps the model, role, maximum HP and delivery port, and enters the reserve fleet inventory. The actual game no longer adds anonymous warships out of thin air using a fixed 20/10 dock-day count.
- For the same hull, and for [cross-hull conversions that the original target hull explicitly allows](#naval-hull-conversion-20261007), the existing ShipId is recorded. The module conversion cost is read. Completion keeps the name, experience, fleet and damage ratio, and updates hull, design, role and attributes. A ship being refitted still cannot sail, transfer, change port or bypass occupancy by disbanding its fleet while paused. An early cancel releases the ship; cancelling beyond the original 20% cancellation threshold is rejected. The explicit `navy_refit_scuttle` scuttles the real ship, removes the project and releases the manufacturer task.
- Each day the country's actual docks have a single budget. Repairs are allocated first within the repair policy and port slots, then construction and refit are allocated by project ID, and the remainder goes to the existing transport-ship production. Repairs and refits never allocate the same ship twice, and paused projects do not occupy docks. When a port is out of control, docks are missing or the model is unavailable, progress is kept and the reason is shown.
- The raw material demand for building and refitting hulls and modules enters the existing resource and trade pipeline. Demand is calculated from the docks actually allocatable. A resource shortfall reduces progress, and a severe shortfall gives zero progress. Dock IC uses the country energy coverage, interpolated between the original 2.0 and 2.5 endpoints. Raw materials use the existing daily industrial demand model, and no raw-material inventory is invented.

<a id="naval-light-recon-20261006-规则依据和范围"></a>

### Rule basis and scope

Installed version `Operation Postern v1.19.3.0.c01a (5632)`. See [local naval rule check](navy.md#naval-rules-20261006) for details. Based on `common/defines/00_defines.lua`: DEFAULT_MAX_NAV_FACTORIES_PER_LINE=10, CAPITAL_SHIP_MAX_NAV_FACTORIES_PER_LINE=5, default repair ratio 0.25, refit hull base cost 0.2, cancellation threshold 0.2, and the energy endpoint and resource shortfall constants. The specific hull, module cost and resources, and `can_convert_from` are read from `common/units/equipment`. Only the official wiki domain was tried; where access was restricted, the restriction was not bypassed.

The following are limited implementations or explicit engine conventions:

- Player JSON can submit strictly validated module or legacy upgrade designs and actually build or refit them. The GUI does not yet have new module editing controls. The MIO design snapshot, manufacturers, and national dock and refit modifiers are wired into actual projects. v139 wires in parsable initial historical `design_team` data and source freezing; see [historical design execution flow](#naval-history-designs-20261007) for the scope. The licensing project wiring passed the specialized validation in this batch; the scope is in current status, and the full licensing rules remain to-do. Port strike deduction of refit progress was connected in v141 via [port strikes](#port-strikes).
- The existing convention for repairs is one dock per ship per day, one port slot and 5% of maximum HP. It actually consumes `repair_speed_factor`. This does not claim an exact original IC/HP conversion. High-priority ports get shared docks first, disabled ports get a zero share, and then projects receive budget by ID. Within the same priority, ordering is by ShipId; the default medium priority is an engine convention. Automatic return to port, allied-port repair and the complete original default rules are not finished.
- For refits, each resource uses `max(target demand − source ship demand, target demand × 0.2, 0)`. The source and target each consume their corresponding frozen snapshot, and then the manufacturer resource modifier is applied. The minimum ratio is read from an original define. The combination of differences and rounding up of national demand still need verification on the original game in live play. When the teardown cost is missing, 0 is used. The exact per-line allocation and integer rounding of the original have not been reproduced.
- Original transport-ship production still uses the old fixed dock-day convention. Pure synthetic test worlds without a catalog keep the old abstract warship output, to preserve historical fixture behavior. When the real game has a catalog, this path is not used. No new sailor manpower ledger was added, and the sea and air AI was not extended.

Naval attributes are resolved from the catalog's hull and modules and the legacy `upgrades`. Actual player upgrades and historical upgrades both affect in-service ships. The base of the module multiplier and the final combination of multiple upgrade modifiers still need verification on the original game in live play. Loading the script and passing the specialized validation must not be described as full acceptance of the original designer.

The per-ship entry accepts only parsable warship roles and hulls with an actual research source. Historical ship types already present at game start can continue to be produced. Transport ships keep their original path, and the new menu does not register transport ships as ordinary warships. Special or future hulls whose unlock source cannot be confirmed are not unlocked for free just because they exist in the catalog. A refit must produce a real change in fitted modules; a change in name only is explicitly rejected.

Repair does not create a separate permanent project object. Damaged ships that are waiting in an available home port and are not paused enter the schedule each day; they exit automatically at full HP. Pausing an individual ship, or setting the national repair limit to 0, releases the later days' docks but keeps the damage. Resuming reschedules. Pausing repairs does not refund or discard damage, and is not equivalent to cancelling a build order. Cancelling a build or a legal early refit does not refund IC already spent, and an unfinished ship does not generate inventory because of a cancellation.

<a id="naval-light-recon-20261006-存档与检查"></a>

### Saves and checks

v120 saves projects, progress, pauses, the repair policy and paused ships. The daily derived dock usage is recalculated after loading. v119 and earlier saves are initialized with no projects and the default repair policy, and keep the original ship identities, anonymous counts and ordinary recon. Historical production is not reconstructed backward. States with new projects or light-tank recon identity cannot be downgraded into the old format. The peace v119 sequence and migration remain preserved.

<a id="naval-rules-20261006"></a>

## Local naval rule check

Read-only check of `Operation Postern v1.19.3.0.c01a (5632)` as labeled in `game-data/launcher-settings.json`. This report describes the verifiable script data and its boundaries. The final features and validation are described in this batch's implementation report. The existing peace and effect v119 work is kept, and nothing is committed or pushed.

<a id="naval-rules-20261006-建造及资源"></a>

### Construction and resources

NProduction in `game-data/common/defines/00_defines.lua`:

| Field | Value | Meaning in the data |
| --- | --- | --- |
| DEFAULT_MAX_NAV_FACTORIES_PER_LINE | 10 | Dock limit per line for ordinary warships |
| CAPITAL_SHIP_MAX_NAV_FACTORIES_PER_LINE | 5 | Limit per line for capital ships |
| CONVOY_MAX_NAV_FACTORIES_PER_LINE | 15 | Limit per line for transport ships |
| FLOATING_HARBOR_MAX_NAV_FACTORIES_PER_LINE | 5 | Limit per line for floating harbors |
| BASE_FACTORY_SPEED_NAV | 2.0 | Base dock output |
| POWERED_FACTORY_SPEED_NAV | 2.5 | Output of powered docks; should be tied to the existing national energy coverage ratio, not default to full power |
| PRODUCTION_RESOURCE_LACK_PENALTY | -0.05 | Commented as the output penalty per factory for resource shortage |

Hulls come from `common/units/equipment/ship_hull_*.txt`: `build_cost_ic`, `resources`, and parent/archetype inheritance. Modules come from `common/units/equipment/modules/00_ship_modules.txt`: `add_stats.build_cost_ic`, `multiply_stats.build_cost_ic`, `build_cost_resources`. A module's resource field is not `resources`. For example, the light hull archetype is 400 IC, 2 steel, 25 HP. A complete actual model must also add module and inherited attributes.

The evaluation basis of `multiply_stats` in the existing catalog is already noted in the source code as an approximation. The script provides the operands but not the engine's full internal order of stacking, so it cannot be used to claim that every design cost is reproduced exactly. In the original game, resources represent the industrial input demand during production, not per-ton deduction from warehouse stock. This batch should allocate them through the existing national resource and trade production channel, and report the actual shortage behavior.

<a id="naval-rules-20261006-改装"></a>

### Refit

NProduction: `BASE_NAVAL_EQUIPMENT_CONVERSION_IC_COST_FACTOR=0.2`. The comment states that a refit must include this ratio of the hull's IC. `MIN_NAVAL_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR=0.2`. `SHIP_REFIT_MAX_PROGRESS_TO_CANCEL=0.2`: above this progress, cancellation involves scuttling. `SHIP_REFIT_DAMAGE_TO_PROGRESS_FACTOR=0.5` is the factor converting damage taken during a refit into loss of production progress.

Module entries include `can_convert_from={module_category=… convert_cost_ic=…}` and may also specify `module=…`. `dismantle_cost_ic` and `dismantle_cost_resources` represent the teardown cost. For example, `ship_light_battery_2` converts from the same gun category at 75 IC, and from a specific `ship_light_battery_1` at 45 IC. Newly added modules have a build cost. Removal or replacement should read the teardown and conversion data. The default for an undeclared teardown cost, all resource rounding and the multiplier order cannot be confirmed from these files alone.

Engines and armor are not all banned from refit in the original game. The files explicitly provide same-category engine conversion for heavy engines at 5000 IC (4800 IC for certain older modules), and heavy armor conversion entries at 4500–8200 IC. The hull files also explicitly have `can_convert_from` for converting heavy/cruiser hulls to carrier hulls. Therefore, when this batch supports refit only between the same hull model, it should be labeled as the current implementation scope. It must not be described as an original-game rule that prohibits cross-hull, engine or armor refits. The existing legal design parser should continue to constrain slots, categories, required modules and DLC/technology availability.

<a id="naval-rules-20261006-维修"></a>

### Repair

NBuildings: `NAVALBASE_REPAIR_MULT=0.05` sets how much each naval base level repairs, and the number of ships one base can repair at the same time equals its level. NNavy: `INITIAL_ALLOWED_DOCKYARD_RATIO_FOR_REPAIRS=0.25` is the initial share of docks allowed for repairs. The AI additionally has a share of 0.5 in peacetime and 0.75 in wartime. The AI policy values should not be imposed as hard rules for the player.

`BASE_FACTORY_REPAIR=1.0` and `BASE_FACTORY_REPAIR_FACTOR=2.0` belong to the NBuildings building repair fields. They cannot serve as the basis for an original IC/HP conversion of ships. The original scripts are not enough to independently confirm the complete speed formula relating port level, maximum HP, hull/full-model IC and repair docks. The existing pure scheduler explicitly requires callers to provide `dockyards_per_ship`, `port_slots_per_ship` and `daily_hp_fraction`. This closed loop should explicitly record the engine convention adopted and its daily quantization, ensuring that national dock and port capacity truly constrain, and that construction, refit and repair share one budget. Not redistributing the remaining time each day and ordering by ShipId are scheduling policy choices.

<a id="naval-rules-20261006-外部与未覆盖"></a>

### External sources and what is not covered

Under the authorization, only `https://hoi4.paradoxwikis.com/Naval_production` was attempted. The tool returned that it was not accessible. The restriction was not bypassed, and no unknown formula was filled in from other sites. This report does not treat historical material or personal memory as the 1.19.3 original formulas.

The current connection of player module and legacy upgrade submission, MIO frozen designs and port-based repair policy is described in the next section. The implementation in this batch of initial historical MIO and ship licensing is described in [historical design execution flow](#naval-history-designs-20261007). The complete lifecycle of runtime script variants, the actual port-strike deduction of progress and the full original repair speed still require source material and implementation validation. The cost combination still needs comparison with the original game in live play.

<a id="naval-player-designs-20261007"></a>

## Player ship designs and port repair policy

v138 adds an immutable `NavalDesign` record for each country. `player.command`'s `naval_design` is submitted with a specific hull, a unique name, an optional source design, and per-slot module and per-item upgrade patches. In `modules`, `empty` explicitly removes a module, and an upgrade patch of 0 explicitly removes an upgrade. `source: null` starts from the merged default hull configuration. With MTG enabled, modules are edited. Without it, the legacy upgrades allowed by the hull are edited. `player.query` with `topic: "naval_designs"` returns the actual ID, name, hull, complete fit and obsolete/retired status. The buildable designs in `topic: "navy"` include the currently available player models.

Submission reads the original hull's slot `inherit`, cross-slot aliases and the `default_modules` at each layer. It merges slot by slot rather than replacing the parent table with the whole child table. It strictly checks required modules, categories, the `module_count_limit` comparison operator and module `forbid_categories`. It also checks technology, DLC, the legacy upgrade allow-list, maximum levels and each level's requirements. Unknown slots, missing required modules, duplicate radar and mutually exclusive gun types are rejected atomically: no XP is paid and no design is created. Historical OOB designs keep their known fits and record strict rule diagnostics, so that new submission rules are not retroactively applied to delete starting ships.

The source of legacy upgrades is `common/units/equipment/upgrades/naval_upgrades.txt`. Ordinary statistics are summed from each level's modifiers, and the carrier `carrier_size` is additive. NMilitary's `NAVAL_EQUIPMENT_BASE_COST=25` and `NAVAL_EQUIPMENT_RAMP_COST=5` determine the XP for each added level. The base uses the number of existing upgrade levels on the source design. MTG module changes read the original add/replace/same-parent-family conversion and removal XP, plus the module's own `xp_cost`. The cost is consumed from the national `naval_equipment_upgrade_xp_cost`. Reducing levels does not refund anything. The special-project requirements for advanced submarine upgrades are evaluated through the existing trigger. They must not pass for free while there is no complete project runtime state.

A successful submission pays XP once, freezes the design's MIO attributes and triggers a single design-assignment callback. Actual build and refit select that name. The work order saves the frozen attributes, and on completion the real ship is registered. Obsolescence only prevents new queuing and does not interrupt existing projects or in-service ships. Later copies use a new name and are resubmitted, and old records are never rewritten. Dynamic national reclaim marks a design as retired and keeps the record and name, so that source references for ships held or captured by foreign countries do not change. Service designs, repair, combat and the naval mastery all resolve this immutable source.

The base refit cost is the full source design cost multiplied by the original `BASE_NAVAL_EQUIPMENT_CONVERSION_IC_COST_FACTOR`. The exact module conversion cost is looked up first, then the module category conversion, and if neither table has an entry, the add cost is used. The source module's teardown cost is also included. The difference of the added production multiplier and the module multiplier base follow explicitly implemented conventions, and there is **no live-game exact combination evidence from the original**. The daily actual dock budget consumes `industrial_capacity_dockyard` and, under energy coverage, `industrial_capacity_dockyard_powered`. Refits additionally consume the original `refit_speed`. The general `production_conversion_speed_factor` does not speed up ship refits, based on the ship exception on the locally archived Production page. The exact combination of energy and multiple output modifiers, the minimum conversion resource difference algorithm and cost rounding still need verification.

`navy_port_repair` sets the low, medium or high priority and the enabled state of a currently controlled real port. The `NAVY_DOCKYARD_REPAIR_POLICY_INFO` entry in the local `core_l_english.yml` explicitly states that a high-priority naval base grabs docks first, and that right-click disables it. The daily schedule first allocates to high-priority ports within the national repair limit and the port slots. Disabled ports do not take budget. The policy carries the setting country's identity, so after a port is occupied, the old setting does not apply to the new controller. The default medium priority and the ShipId-ordered allocation within the same priority are engine conventions. The original default thresholds and same-level rules are not yet confirmed.

`ScuttleNavalRefit` accepts only an existing unfinished refit project of this country. It actually scuttles that ShipId, removes the project and releases the manufacturer task. Ordinary cancellation above 20% is still rejected atomically. `apply_named_naval_port_damage` can deduct progress during a refit using `SHIP_REFIT_DAMAGE_TO_PROGRESS_FACTOR=.5`. The combination that converts normalized HP to IC is an unverified convention. Starting with v141, it is actually called by [port strikes](#port-strikes).

The save section writes, in order, each country's design records, the naval mastery last-settled hour, and the port-sorted policy. It sits before the ship section. Loading from v137 or earlier reads these as empty extensions. Non-empty designs, clocks or policies are rejected on a downgrade write. The old ship snapshot layout is kept, and an empty extension does not add to the historical checksum fold. Both reads and writes reject a mastery clock beyond the last actual hour of the save day, `day×24+23`, so that a corrupted save cannot permanently suppress natural gains. Boundary values and the old default None can be read. Loading also checks design ID, name and fit, MIO references, policy order, port, setting country and the priority range.

The `naval_design*` regression covers the original rules, alias and default merging, mutual exclusion, quantity and required modules, legacy upgrade attributes and incremental XP, real creation, building, refit, and immutable old references, MIO save-and-continue, refit resources and the actual modifiers, the general conversion bonus exception, two-port contention, disabling and occupation, scuttling, and the rejection of old writes. Results are recorded uniformly in the current status. The existence of a specialized test in the source does not mean it has been run. The later connections for the initial historical parent version and MIO, and for releasing projects after external sinkings, are described in the section below. Earlier batches for target 29 still listed as open: automatic return to port and allied-port repair; the complete runtime lifecycle of historical variants; the semantics of all licensing selectors; and the gap in the exact original cost and repair combination. The status of later batches is in the current status. The module editing interface is described in the section below.

<a id="naval-designer-gui-20261008"></a>

## Ship module designer interface

Both the production panel and the navy overview have a "Ship designer" entry. Choose a specific hull, or a historical or player model actually executed by this country, as the source. A new design starts from the hull's default modules. A derived design uses the full source fit, then the draft is applied slot by slot. Hull, source, module and military-industrial organization use real stable tokens and model names. On submission, current eligibility is checked again. An obsolete design can still serve as a derivation source, while retired designs and unexecuted history do not appear in the selection list. The naming rules match the backend, and retired model names are not reused.

With Man the Guns enabled, the full hull slots, module categories and technology eligibility are provided. Required slots are marked with `*` and can be explicitly removed and refitted. Module candidates show as selectable or disabled according to slot category, existing quantity limits and mutual exclusion rules. Other required slots that are still missing do not prevent completing the draft step by step. Slots, hulls, sources and organizations are all paginated. A draft that cannot be saved shows the reason and a disabled button. Without Man the Guns, the legacy upgrades allowed by the original game are used instead, including each item's cap and level requirements, and module operations are rejected.

The military-industrial organization list only includes this country's currently available organizations that cover the hull and the real module extension category. A draft saves a stable organization token, and on submission the country's instance index is re-resolved. A derived national model automatically selects the original organization if it is still available. Each submission freezes a new model according to the current organization trait and policy. The original model and existing hulls are not rewritten. Choosing "do not use a national military-industrial organization" follows the existing backend rule `mio: null`. Ordinary sources do not attach a new national organization, and licensed sources keep their frozen foreign organization. If eligibility or technology changes while the draft is open, submission and the simulated command reject it again.

For a complete valid draft, the IC, the 27 ship attributes, the resource demand per dock and the design XP come directly from `preview_naval_design`, including the MIO and equipment bonus snapshot and the XP modifier. The attributes are split across two pages, and cost and resources stay visible. An unfinished draft still shows the current fit attributes, and the cost shows the reason submission is blocked. The interface shows the existing backend results. Its limits on the exact original cost combination follow this chapter's notes, and it does not additionally claim live-game consistency.

Saving issues the actual `CreateNavalDesign`. On simulated receipt, it pays one naval XP and creates a new immutable national model. It can then be used in dock build and refit selection. Returning closes and discards the draft. Names support keyboard and IME input, Backspace, Ctrl+A and Enter. The interface adds no new world state or save section. The actual model is read from the existing v138 design save structure.

The four `parallel_projects_naval_gui*` regressions cover creation and derivation, the exact current backend cost, organization filtering and freezing, rejection for retired, technology, required module, balance and duplicate name, legacy upgrade caps, real build options and save/load, and the actual rendering of module, source, organization and slot pagination at English 1280×800 and Simplified Chinese 1920×1080. All four passed in this batch's unified tests, and the Chinese and English module, source, organization and attribute page screenshots were checked. The scope of execution is in the [current status](current-status.md). They do not replace desktop item-by-item operation or original-game comparison.

<a id="naval-history-designs-20261007"></a>

## Historical design execution flow and initial MIO snapshot

For a new world under v139, each country saves a `NavalHistoricalDesign` and the actual initialization day `naval.history_start_day`. `ShipCatalog::historical_variants` reads the country's historical original AST in order. It first executes the country's own designs without a stated date, then executes the blocks in date order up to and including the initialization date. Nested DLC `if/else_if/else`, AND, OR and NOT all take part in eligibility checks. An unknown condition closes the corresponding branch chain, and an unknown is not turned into false and passed to else. Only the country's own direct design effects are executed. It does not recurse into arbitrary foreign or other scopes. Multiple history programs with the same TAG explicitly fail, because there is no evidence that determines their common execution order.

Country history keeps the AST under the existing lenient parsing contract of `pdx`/GameData. In the original NOR, the trailing 1939 dated wrapper lacks its final closing brace, but the ship design and module blocks inside it are complete. It records `CountryHistoryParseWarning` along with the source path and line number, and this must not block the loading of a world that could otherwise be loaded. Each actual naval `create_equipment_variant` is still checked separately from the original text for closure and local parser warnings. It also checks the concrete type, the optional name, the parent version, the module and upgrade data, and the MIO metadata structure. Incomplete ship blocks, explicit fields with missing values, or bad module or upgrade entries fail explicitly, and the country's naval program is not partially committed. Non-naval statements and warnings from only the outer EOF wrapper have explicit diagnostics. The original files are not silently removed, and game-data is not modified.

The original hull loader actually keeps the whole equipment directory. Presence in the dictionary does not make an entry naval. Validation and the new naval execution flow use the real warship type determination scope after inheritance. Legally nameless infantry or support MIO variants in the Australian original files are handled by their respective equipment domains, and naval rules must not be applied to them in a way that blocks the starting scenario. The original effects documentation explicitly says `name` may be omitted. A nameless ship design still keeps this hull's execution version, its full modules and upgrades, and its name_group. Later `parent_version` patches inherit it for real and it survives save and continue. Without original automatic-naming evidence, no name is invented and it is not passed off as the base version 0 model. It is recorded as `UnnamedNavalVariant`. Production and numeric licensing selections that need a real runtime name explicitly reject this nameless source, while named sub-designs can be built normally. The documentation does not give `type` the semantics of inheriting from the previous design, so a clearly naval block missing a concrete type is still rejected, and the type is not inferred from the country's previous hull.

Version counting increments independently for each concrete hull, and the default hull version is 0. `parent_version` looks up the real version executed for this hull. If none is found, it starts from the hull's default configuration. Modules are inherited slot by slot and upgrades item by item. `empty` and 0 clear the corresponding item. If `name_group` is not given, it is inherited from the parent record. The basis is the `create_equipment_variant` semantics in the local `documentation/effects_documentation.md`. The original ENG source files' parent reset from 0 to 1 and engine reset from 2 to 0 for the `O/P/R Class` and `S Class`, along with the 1939 `Tribal Class`, form the original special-case sources. The latter cannot enter the 1936 available models. The old `ShipCatalog::resolve` keeps the old save's static resolution behavior. Its dictionary and file ordering is no longer treated as the basis for executing a new world's parent version.

Initialization first creates the real MIO, then replays the ship history, and finally registers the naval OOB. An explicitly declared `design_team` is resolved by the existing script resolver through `mio:`, typed MIO variables and event targets. It can only read this source country's real organizations, and it does not guess ordinary numeric variables as organization identities. It saves the equipment bonuses and organization catalog ID applicable to the model at that time. It does not pay design XP and does not trigger the new design assignment callback or funds. An unknown team, or one that does not belong to this country, gets an explicit diagnostic, and the snapshot remains empty. Without an original source, nothing is reconstructed backward. When no team is declared, no inheritance is guessed. At this stage only the actual initial MIO state is frozen. The timing of the MIO trait and variable effects across the whole national history is not replayed.

Real starting ships get their modules and upgrades from the unified resolver, and then only one frozen snapshot is applied to compute maximum HP. Ships also keep the same snapshot for repair and combat to read. Later builds of a same-named original model reuse the initial snapshot. They do not change equipment attributes because of MIO traits unlocked later, and they do not pay design XP or design funds again. The manufacturer remains an optional active production bonus. When a country reclaims a historical design, it is marked obsolete or retired, and the record and name remain for ships foreign countries hold. That country is barred from new queuing or from using the retired design as an editing source.

Licensing uses `frozen_naval_design_snapshot` to obtain the raw design and an independent snapshot. Before importing the buyer's new national stable design ID, it strictly validates the full fit and the snapshot. Neither side's source is written back when either is later modified. In actual shipbuilding, a model with a persistent licensing source may inherit the hull and original modules, but changing modules still requires research. Daily projects consume the real licensed production speed. Copied or modified player designs continue to register the permanent licensing source and the upgrade XP factor. A historical numeric `version` resolves only to a saved original sequence number for this hull. A player's country-wide stable ID has no evidence of being equivalent to an original per-hull version, so using that ID as a numeric selector is explicitly rejected, while the name can still be used. Numeric selection is also explicitly rejected when an earlier same-named version is shadowed by a later version, because the runtime has no independent version identity yet.

A licensed ship derivation also saves `buyer_mio_bound`. A new import keeps a foreign source. By default, `mio: null` copies the frozen attributes of the real parent design, and the same catalog org number is not mistaken for a buyer assignment. Nor is design funding or a callback sent to the buyer's organization. The first explicit selection of a buyer MIO consumes the real takeover XP even if it shares the same org number with the foreign party. It freezes the buyer's current attributes and is marked as bound. Afterwards, the bound buyer snapshot is used by default, and explicit reuse of the same buyer organization is not charged again. This flag is saved with the v139 licensing derivation record. The special regression `license_naval_same_org_foreign_mio_takeover_fee_default_snapshot_and_save` covers the actual charging and atomic rejection for insufficient XP, ship building with frozen attributes, charging after saving, and the corrupted ownership flag.

At the start of each working day, refit ship projects that have already sunk through another path, been transferred to another country, or gone missing are removed. Their manufacturer task, pause flag and dock occupation are released, so sunk-ship projects do not permanently occupy production organization capacity. Automatic return to port and allied-port repair are not provided. The [port strikes](#port-strikes) of v141 call the refit progress deduction.

The history save section sits after the player design section and before the ship section. It saves the start day and the full record for each country in execution order. Reads and writes reject a future start day, duplicate or reversed versions of this hull, reversed execution numbers, illegal fits and invalid snapshots. Reading a v138 or earlier save gives an empty history and None, and does not guess the parent execution program or initial MIO that has been lost. It still uses the old static attributes and the existing per-ship snapshots. A non-empty history, an initialization day, or a new name_group identity is rejected on a downgrade write. Player name_group has been saved since v139, and old saves initialize it to None. An empty state from a pure synthetic world with no history directory does not add to the historical checksum fold.

The new `naval_design_history*` regressions check the source execution order, dates and DLCs, inheritance and clearing, the actual OOB initial HP, queue reuse afterward, completion of construction after a save, retired sources, the reliable boundary of numeric selectors, and the v138 default together with rejection of corrupted reads and writes. `naval_design_external_sinking_*` checks the release of tasks and budget after a real external battle loss. The original ENG World regression keeps the original OOB and the frozen Yarrow attributes for the A/B/C/D Class, and confirms that designs the original history explicitly marks `obsolete = yes` cannot be newly created. For actual continuation, it uses the E/F/G/H Class (MTG/Yarrow) or O/P/R Class (legacy/John Brown), which are active in the original and have a real OOB, and it also checks the original technology eligibility, the MIO and project completion. Progress manually set to near completion is used only to shorten the continuation check. It cannot serve as an original-game comparison for long-term production speed. In this round, 14 core ship design filter items and 10 naval data leaf nodes passed. The licensed same-number MIO takeover also passed a separate licensing filter. The scope is in the current status.

The v140 working tree wires in the original `allow_without_tech` default of no, with deferred creation. A pending entry keeps the original hull version, parent configuration, source order and team token. It creates the design and freezes the MIO at that time only when a natural research completion or a script-granted technology occurs. The snapshot is not retaken afterward. A retired pending entry is not revived. A pending design has no design snapshot, and it cannot be licensed or built early by name or numeric selector. Old v139 records are restored as already created, and no re-queuing is guessed. Subsequent daily test records for v140 through v141 for validation and fixtures are in the [current status](current-status.md). They were not re-run this time, and the original-game comparison remains limited.

Complete target 29 is not finished. Historical limits beyond the DLC and the full runtime `create_equipment_variant` effects still need to be connected to script state. The original numbering and update rules for duplicate names, the legacy player numeric version, the exact cost and resource rounding, and the repair IC/HP formula still lack live-game original evidence. Automatic return to port and allied-port repair have been connected through the v140 path described below. Exact rules, original-game comparison and the complete GUI module editing remain unfinished. The complete hourly naval combat for target 31, covering carrier aircraft, weather, organization, positioning and disengagement, and the real interleaving of each service, is listed separately as unfinished. This batch of historical designs and timing state does not stand in for it.

<a id="naval-name-groups-20261007"></a>

### Automatic ship names (v140; historical tests and remaining comparison are in the current status)

`common/units/names_ships` is read for the original country and ship type, `can_use`, prefixes, ordered and unique lists, linked numbering and fallback. When a formal build has a blank name, it uses the available group inherited by that design. If no group is specified, the first available group in stable sorted order is chosen. Existing ships (including sinking records), the project queue and accepted names are all avoided. A linked group occupies its corresponding numbers together, and `%d`/`%s` are generated as decimal and Roman numerals. The source list's fallback order is kept. When no group, list or fallback is available, it is explicitly rejected, and explicit player names remain usable. Missing data, duplicate groups, ordered numbers and illegal lists keep their diagnostics. A bad group must not be treated as a valid source.

2026-10-08 regression fix: in the original AST_STATES, AST_CITIES and AST_TRIBES, the HMAS and RNS prefixes are declared under non-communist and communist governments respectively. Conditional branches with the same ID are kept as alternative definitions for the same topic. At build time, the topic must have exactly one available branch. Unconditional duplicates and duplicate ordered numbers still produce errors, and when more than one branch is available at the same time, automatic naming is rejected. The prefixes share numbering. Old ships and accepted reserved names keep their original prefix, and a change of government cannot reuse their numbers.

An accepted `NavalNameReservation { owner, group, number, name }` is saved persistently and sorted by owner, group and number. Cancellation, sinking and transfer do not reuse numbers. Old saves only consult actual ship names and do not infer group identities that have been lost. An empty reservation is not added to the checksum. A non-empty one is rejected on a downgrade to v139. Corrupted owner, group, duplicate names and linked sequence numbers are explicitly rejected. The player JSON `navy_build` can omit name. The navy design query provides `next_ship_name`, and a preview does not consume a number. The core build and save, the leaf-node original load, and the fixtures for the player's real requests and checkpoint replay all passed in this batch's ordinary automatic regression. Original random draws, default group preference, and number release after cancellation still need comparison in the live game.

Original basis for returning to port and allied ports: NNavy's `REPAIR_AND_RETURN_PRIO_LOW/MEDIUM/HIGH` are .45／.65／.90, with combat counterparts .9／.6／.4. The per-call ship-loss ratio is .2 for all, and the single-ship dying strength is .2. These values do not prove the complete combat aggregation or disengagement formula. `MAX_NUM_HOURS_TO_WAIT_AT_ALLY_DOCKYARDS_FOR_REPAIRS=48` gives the upper bound for waiting at allied docks. `NAVY_ALLY_DOCKYARD_REPAIR_INFO` and `SHIPS_THAT_AR_BEING_REPAIRED_IN_ALLY_INFO` in `core_l_english.yml` state explicitly that a port's controller supplies its repair docks to allies, and that only the controller can change the port setting. `NAVY_REPAIR_POLICY_SPLIT_DESC` states explicitly that damaged ships can disengage, return to a nearby port, and rejoin their original task fleet once fully repaired. The current v140 connection is in the section below. These values are not used as evidence of a complete formula.

<a id="naval-hull-conversion-20261007"></a>

## Cross-hull carrier conversion allowed by the original game

On 2026-10-07, continuing target 29, the `can_convert_from` of the destination hull is read directly, and the same hull is no longer treated as the only legal rule in the original game. `common/units/equipment/ship_hull_carrier.txt` explicitly lists that `ship_hull_carrier_conversion_bb` can be converted from heavy 1–4 or super-heavy 1, and `ship_hull_carrier_conversion_ca` from cruiser 1–4 or panzerschiff. Being in the same class does not allow reverse conversion, nor conversion of a light ship into a carrier.

`ShipCatalog::can_convert_hull` checks the direction in both the catalog and at runtime. Unknown hulls and sources not listed are rejected. `refit_cost`, the actual `queue_ship_refit`, daily project eligibility and the runtime after completion all use this permission. The destination hull inherits the explicit list from its parent layer. The source must still match the exact ID in the list. Existing checks for technology and DLC, berthing, ownership, existing projects, dock limits, pause and cancellation, and the shared budget continue to constrain the actual operation.

The existing `hull` in a project is the destination hull. During the work, the real ship keeps its source hull, and only on completion is the hull, class, role, model and maximum HP of the same ShipId atomically replaced. Name, experience, fleet, port and the flagship marker are kept, and current HP is converted by the damage ratio. The actual number of ships does not increase. The existing v120 project fields and the ship's hull string are already enough to save and continue this state, so no new save schema is added.

The cost and the actual refit modifiers follow the source full design cost and module conversion path in [player designs](#naval-player-designs-20261007). **This does not prove the exact original cross-hull IC formula.** The complete combination and the HP and repair speed still lack live-game comparison. The cross-hull permission and this batch's actual player design connection are validated independently, and they cannot substitute for the remaining items of complete target 29.

The `naval_engineering_*` tests verify the real directed heavy/cruiser lists, atomic rejection of illegal targets, the cost convention, pausing, the same ShipId and damage ratio, the save of an active cross-hull project, and daily consistency after loading. The test execution status is determined by this batch's actual build output. This section does not claim that tests have been run or that the original game has accepted them merely because the source covers them.

<a id="naval-mio-20261007"></a>

## Naval MIO snapshot and manufacturers

For target 23, the naval connection uses `queue_named_ship_with_mio`, `queue_ship_refit_with_mio` and `set_naval_manufacturer`. The organization must belong to the country that actually holds it, must be currently enabled, and must cover the types added by the original's exact hull, archetype and ship type, and by the fitted modules. Manufacturers share the real task capacity with research and army production lines. A rejected operation completes all checks first. It pays no naval experience, occupies no ship, and creates no project. The design team consumes naval experience under the existing MIO design XP rules, and triggers the original design-assignment funding and callback. A manufacturer triggers an assignment or release callback on actual submission, cancellation, replacement or completion.

A work order freezes `design_org` and `equipment_bonus`, while the manufacturer's `manufacturer` is read daily from the current traits and policy. The frozen attributes affect the HP, weapons, speed, detection, deck capacity and other ShipStats of the ship once actually delivered or refitted. After completion, the ShipId keeps the same snapshot, which actual named combat reads. Traits unlocked later do not rewrite ships already under construction or delivered. The construction and refit cost includes the frozen `build_cost_ic`. A manufacturer additionally applies the live production cost and capacity. Resource consumption uses the frozen resources and the live resource_need, and any shortfall uses the live resource_penalty. The general conversion speed does not apply to ships. Real refits consume the national `refit_speed`. All orders still share the national dock balance after repairs.

Each day, `naval_work_day` returns one hundredth of the IC that the manufacturer actually invested. It is merged with the production and army-line IC and passed to `earn_mio_funds` once, keeping the single-day funding cap. When the remaining work to complete is less than a full day, funding is cut to the amount actually invested. The v137 work order and the completed-ship snapshot save these identities and values. v136 and older formats reject writing out non-empty new identities. An empty extension does not change the existing checksum. The historical `SNAV` ship layout is unchanged, and new content is saved separately by World.

When frozen or live resource modifiers reduce a resource demand to zero, the ship no longer inherits the shortage penalty that other lines in the same country apply to that resource. Actual resource requests, progress and manufacturer funding use the same eligibility. The regression keeps the case of another steel-short line in the same country, rather than comparing values only in a world without resource shortages.

v138 [player designs](#naval-player-designs-20261007) freeze the MIO and pay design XP at submission. Later builds of that model reuse the record and snapshot, and do not pay XP or design funds again. The old explicit work-order MIO API remains. **Boundaries and estimates:** the historical naval variant `design_team (mio:)` in the catalog has not yet imported its full source. The cross-hull cost combination, the minimum conversion resource difference, licensing, the dock energy, shortage and output modifier combination, and rounding still follow the explicitly stated engine conventions. Docks have no military-factory efficiency state, so no efficiency gain or cap is added to an efficiency ledger. The GUI does not yet have the selection controls added in this section. Background commands and the native JSON interface are exposed through the public integration.

`mio_naval_*` covers the atomic rejection of tasks, design XP, frozen equipment and live manufacturers, actual resource and dock progress, ship attributes after completion, save-and-continue and rejection of old writes. The test execution status follows this batch's build output. It has not been compared with the exact live-game cost or results of the original game.

<a id="naval-hourly-state-20261007"></a>

## Persistent hourly combat state

The current increment for target 31 saves the start and last settled hour of a sea-area battle, the IDs of the ships taking part on both sides, the reveal and hide clock for each submarine, the next firing time for each weapon, and the work not yet enough for one shot. Continuing the same engagement after the day, repeating the same hour does not repeat damage. Each hour both sides attack each other based on the current HP snapshot, and sinkings are settled immediately. A ship sunk in one hour does not fire in the next. New ships joining do not make the existing battle go through its start phase again. v137 saves and validates this state. Old writes with an active engagement are rejected. A historical empty section keeps the original layout and checksum.

The original public basis is `NNavy.CARRIER_ONLY_COMBAT_ACTIVATE_TIME=0`, `CAPITAL_ONLY_COMBAT_ACTIVATE_TIME=6`, `ALL_SHIPS_ACTIVATE_TIME=8`. `BASE_GUN_COOLDOWNS={1,4,1}` gives the hourly cooldowns for heavy guns, torpedoes and light guns. The definition arrays are loaded from the actual Lua. Depth charges temporarily use the light gun clock. This is an explicit estimate where no independent public value exists. Converting attack value into shot count, hits, penetration and damage is still estimated by the current `BattleRules`. This **is not a full reconstruction of original naval combat damage**, and daily damage divided by 24 is no longer used as an hourly rule.

Later damage cannot be generally described as "parameters not given by the original". The same file, lines 1606–1624, explicitly lists randomness=.5, strength factor=.6, organisation factor=1, torpedo critical chance=.1 with damage multiplier=2, ordinary critical chance=.05 with multiplier=5, and comments on reliability and penetration-related rules. The current legacy `damage_scale=1` does not connect these parameters. Organization, critical events and the full combination still need to be implemented and verified. The current gap therefore includes both the consumption of already public parameters and the verification of closed-source combinations.

The original `SUBMARINE_HIDE_TIMEOUT=8`, `SUBMARINE_REVEALED_TIMEOUT=12`, `SUBMARINE_BASE_STEALTH_VALUE=100`, `SUBMARINE_REVEAL_DETECTION_MULTIPLIER=.065`. The comments explicitly state the hourly passive exposure formula `avg_sub_detection*.065/max(100-sub_visibility,.1)`. When a torpedo fires, the numerator is further multiplied by `SUBMARINE_REVEAL_TORPEDO_FIRING_DETECTION_MULTIPLIER=1.1`. Each submarine uses its own stable draw, and the persistent clock determines eligibility as a depth-charge target. Currently the initial attacker and defender sides are assigned in stable coalition order. The combination of the exposure clock and the hide clock, the initiator of an encounter, and the join and disengagement rules still lack live-game comparison with the original.

`named_naval_combat_hour(hour)` provides the single-hour entry point. The daily compatibility call sequence runs 24 single-hour domain passes. Within a single hour, actual ship combat and mission mastery are prepared before losses. The sea area's combat source is paid only after the battle results are written back successfully. The remaining sea areas in the same hour pay the actual mission source, which avoids counting patrol and combat twice. v138 saves the mastery clock and prevents duplicate counting. **World still advances these hours in batches during the daily naval phase. The army's cross-day budget has not yet been safely split to interleave the services.** Day and hour entry points cannot be settled together. The old pure-function helper keeps the single-batch compatible API and does not replace the actual persistent state. Carrier aircraft, weather, air reconnaissance, organization, positioning and retreat, allied joint sea areas, and fully original results remain remaining work for 31. The real carrier aircraft inventory, wings, deck allocation and migration state will use a later save version. Aircraft will not be invented from the number of ships.

`naval_combat_*` covers the 0/6/8 phases, the 1/4/1 cooldowns, rejection of repeated hours, submarine clock expiry and deterministic refresh, actual World ongoing combat and save-and-continue, the historical empty layout, and rejection of illegal work. The record of current source coverage and actual execution results must be kept separate. These regressions do not equal complete 31 or original-game acceptance.

<a id="naval-repair-scheduler"></a>

## Naval repair pure scheduling API

The pure scheduling core was connected by the daily dock process in v120. The API itself does not modify World. The actual rules and shared budget are in the named dock projects section on this page.

<a id="naval-repair-scheduler-interface-delivered"></a>

### Interface delivered

`crates/navy/src/naval_repair_scheduler.rs::schedule_repairs(day, candidates, countries,
ports, rules) -> Result<RepairSchedule, Vec<InputError>>` uses the existing
`naval_ship_runtime::ShipId`. It takes immutable snapshots and performs no
World, runtime, ID allocation, filesystem, clock, RNG or save mutations.

- `RepairCandidate`: stable ship ID, holder country, home port, current/max HP,
  in-port/at-sea/sunk location and allowed/denied/unknown port access. The World
  adapter must derive actual eligibility; a home port alone does not establish
  that a ship is in port. Initially eligible ships should be named damaged
  reserves or members of a Hold fleet, matching the existing runtime boundary.
- `CountryBudget`: live operating dockyards plus a repair policy ceiling.
  The ceiling clamps to live availability rather than rejecting a policy after
  territory loss. Countries never borrow another country's unused dockyards.
- `PortBudget`: a single slot pool per province, shared across all countries.
  The adapter must supply live port capacity, not one copy per visiting owner.
- `ScheduleRules`: explicit positive dockyards/slots per daily ship quantum and
  an explicit finite HP fraction in `(0, 1]`. No defaults, define loading or
  purported vanilla conversion formula are provided.
- Output: ordered assignments, waiting reasons, country repair usage and the
  dockyards remaining for production, plus shared port usage/remainders.
  Assignments include HP before/max/after and both resource costs.

Validation completes before allocation. Duplicate ships, countries or ports,
unknown referenced budgets, zero ship IDs, invalid HP, contradictory sunk state
and invalid rules refuse the entire snapshot. Errors are distinct and ordered.
Every supplied candidate, including ineligible ones, must have a known owner and
any `Some(port)` must reference a supplied port pool (zero slots is valid).
Candidates must not contain anonymous hull batches disguised as named ships.

Allocation priority is ascending ShipId globally, not country/input order.
This is an explicit deterministic engineering choice, not vanilla priority or
fairness. Exhausted country capacity takes precedence over exhausted port slots
in the waiting report. Ineligible ships consume neither pool. A ship finishing
early still consumes one indivisible daily work quantum; the remaining sub-day
capacity is not reused. A rounding result that cannot increase HP consumes
nothing. Policy ceiling not used by actual assignments stays available for
production. Day is a label, not an internal same-day commit guard.

<a id="naval-repair-scheduler-original-data-evidence-and-formula-limits"></a>

### Original data evidence and formula limits

The installed data were inspected read-only at
`game-data`. These are local source
locations, not committed proprietary-data copies:

| File/location | Observed value or structure | Relevance/limit |
|---|---|---|
| `common/defines/00_defines.lua:745`, `NBuildings.NAVALBASE_REPAIR_MULT` | `0.05`; comment relates base level to repair strength and concurrent ships | Supports a port-level capacity source, but does not establish this core's dockyard-to-HP conversion. |
| Same file:1892, `NNavy.INITIAL_ALLOWED_DOCKYARD_RATIO_FOR_REPAIRS` | `0.25` | Source for an eventual default ceiling. Integer rounding, eligibility and exact service rates still need explicit adapter policy. |
| Same file:672, `NProduction.BASE_NAVAL_EQUIPMENT_CONVERSION_IC_COST_FACTOR` | `0.2` | Future refit hull cost floor; not used here. |
| Same file:674, `NProduction.MIN_NAVAL_EQUIPMENT_CONVERSION_RESOURCE_COST_FACTOR` | `0.2` | Future refit strategic-resource floor; not used here. |
| Same file:676, `NProduction.SHIP_REFIT_MAX_PROGRESS_TO_CANCEL` | `0.2` | Future refit cancellation/scuttling boundary; not used here. |
| Same file:677, `NProduction.SHIP_REFIT_DAMAGE_TO_PROGRESS_FACTOR` | `0.5` | Future damage/refit-progress conversion; not used here. |
| `common/units/equipment/modules/00_ship_modules.txt:103-136` | `can_convert_from` entries with `convert_cost_ic`, including category and specific-module sources | A later refit planner must preserve source-specific costs. Generic replacement cost alone is insufficient. |

Current `crates/navy/src/naval_ship_runtime.rs::RepairRules::default` uses one capability
unit per ship and repairs 5% of maximum HP per day. Its own documentation marks
the HP interpretation and dockyard contribution as an approximation.
`crates/core/src/sim/naval/naval_ships.rs::repair_named_ships` provides static base levels, not
national dockyards, and creates an independent pool for each `(owner, port)`.
Neither repair define above is currently loaded by `crates/core/src/defines.rs`.

This core only enforces caller budgets and explicit quanta. Test rules using
one dockyard, one slot and 5% HP are synthetic fixtures, not original-game
verification. Base-only/passive repair versus dockyard-funded extra repair is a
separate rules decision: zero-budget tests prove that this funded quantum path
does no work, not that vanilla allows no passive repair without dockyards.
Energy routing, carrier aircraft, auto-return, port selection and dynamic naval
base construction/damage are outside this slice.

<a id="naval-invasion"></a>

## Naval invasion basics

<a id="naval-invasion-原版依据"></a>

### Original basis

- `common/defines/00_defines.lua` `NNavy`: `NAVAL_INVASION_PREPARE_DAYS = 60`, `NAVAL_INVASION_PLAN_CAP = 1` (base cap on the number of simultaneous plans), `BASE_NAVAL_INVASION_DIVISION_CAP = 4` (base cap on divisions per plan).
- Hold space: the `lend_lease_cost` of each equipment prototype (the per-equipment convoy space field), with `NProduction.EQUIPMENT_BASE_LEND_LEASE_WEIGHT = 1.0` and `EQUIPMENT_LEND_LEASE_WEIGHT_FACTOR = 0.01`.
- `convoy_1` in `convoys.txt`: `naval_speed = 12`.
- Comment in `common/units/infantry.txt`: `can_exfiltrate_from_coast` means boarding without a port is possible (here all divisions are treated as boarding from the coast).

<a id="naval-invasion-实现"></a>

### Implementation

- **Commands**: `CreateNavalInvasion { owner, target, divisions }`, `ExecuteNavalInvasion { owner, plan }`, `CancelNavalInvasion`. CLI: `naval-invasion new PROVINCE DIVISION_LIST|list|go ID|cancel ID` (`list` also shows divisions at sea and idle transport ships).
- **Creating a plan** (`create_naval_invasion`): at least one division; each country may have at most 1 plan and each plan at most 4 divisions. The target must be a coastal land province controlled by the owner or an enemy. Each division must belong to the country, have strength, be located in a coastal province, and not be in another plan or at sea. Duplicate divisions count only once.
- **Transport capacity** (`convoys_for_template`, per the wiki since v141): a division requires ⌈Σ of the `weight` of its battalions and support companies (`common/units`; infantry 0.5, support companies 0.1) × (1 + `transport_capacity`)⌉ transport ships, minimum 1. For example, 4 infantry battalions plus an engineer company weigh 2.1 and need 3 ships. Only synthetic tests without unit data fall back to the old equipment-based weight estimate.
- **Preparation**: a new plan needs 60 days. Divisions cannot depart during preparation. Divisions killed during preparation leave the plan, and empty plans are deleted.
- **Save v82**: the naval landing plan vector and the voyage vector are appended after the airborne invasion plans. Old saves from v73–v81 still load (empty after loading). Writing a world with naval landing state to an old format is rejected. The fixed fixture length is 11056, the header is 82, and the trailing five empty vectors and fields.
- **Determinism**: plans and voyages are stored by ID. Preparation, crossing and landing all run in the serial stage.

<a id="naval-invasion-近似与未完成"></a>

### Approximations and unfinished items

- Transport ship demand takes the sum of unit `weight` values, following the wiki's "weight equals the number of transport ships needed" (before v141 it was approximated from `lend_lease_cost`).
- The historical implementation of the base values has been supplemented with technology and national spirit modifiers in [landing technologies and national spirits](#naval-invasion-modifiers-20261007). The exact original combination formula and the relation between legacy national capacity and the new caps still lack live-game comparison.

<a id="naval-invasion-modifiers-20261007"></a>

## Landing technologies and national spirits

v159 further consumes the original unit `amphibious` attack and defense values. For actual templates, line battalions take a weighted average, and support company modifiers are added to that average. This is published as `TemplateCombat.amphibious_attack/amphibious_defense`, so mixed marine formations no longer lose this value. The original `infantry.txt` marine attack +0.5 and `engineer.txt` engineer attack +0.15 now enter both the hourly `Side` and the beach combat for units still at sea. The current attack combination is `max(0,1+original landing penalty × national/transport technology loss scale + unit attack modifier)`, then multiplied by the original attack scale that follows landing progress. Defense adds the unit defense modifier to the existing national landing defense multiplier, then applies the 1.5→1.0 progress scale. **Mixed/support aggregation and its combination with national and technology modifiers remain engine derivations**. The old defense exemption for all-marine formations is also kept as an approximation. The original closed-source exact arithmetic has not been restored. Two new fixtures cover actual hourly combat and the original marine and engineer data. Both are **NOT_RUN** and will be compiled and tested together at the end.

**v140 implementation update; the later daily test records are in the [current status](current-status.md):** actual landing replaces re-pricing from total elapsed time each time with a saveable accumulated movement work. Speed changes only affect subsequent hours. The hourly Side and queries share the `amphibious_invasion`, `amphibious_invasion_defence` and `naval_invasion_penalty` currently in effect for the commanding general. Preparation separately consumes `invasion_preparation` and `naval_invasion_prep_speed`. A field marshal's ordinary traits are shared according to `FIELD_MARSHAL_ARMY_BONUS_RATIO`. Only corps-level modifiers are not shared. The explicit field_marshal effect is applied in full. The commander must actually be held by that country. Preparation previews, plan creation, daily work and the reconstruction of work for old saves all use the same path. Changing traits keeps the work already accumulated. Current free cross-corps selection uses the highest required work and the lowest work speed. The original aggregation still lacks live-game comparison. Defense interpolates progress using the original `AMPHIBIOUS_INVADE_DEFEND_LOW=1.5` and `HIGH=1.0`, so the default initial defense for non-marine units is 0.75. The all-marine exemption, the penalty combination and the preparation transport capacity still have explicit approximations. Province- and state-specific modifiers are still not connected. The notes below about elapsed re-pricing and the 0.5 initial defense describe the v137 historical implementation. The v140 code above takes precedence. Later daily test records exist, and exact comparison with the original and current v143 validation are still pending.

The delayed creation and naming connections in this batch are described in [historical designs](#naval-history-designs-20261007) and [automatic ship names](#naval-name-groups-20261007). Both await final unified validation.

Actual creation, preparation, departure, preview and hourly combat were connected on 2026-10-07. The save format follows the unified v137. The following distinguishes the original script values from the current engine combination rules. The relevant specialized tests in this batch have passed. The logs and the full remaining scope are in the validation section of the current status. A historical PASS cannot replace current validation.

The original sources are `common/defines/00_defines.lua` NNavy, `common/technologies/naval.txt`, `common/technologies/MTG_naval_Support.txt`, `common/ideas/denmark.txt`, and `documentation/modifiers_documentation.md`. The two technology trees are parsed independently. Only nodes actually researched by a country are summed. The hierarchy cannot be guessed from ID names, and the other unresearched tree must not be added in.

| Technology | Preparation days increment | Divisions per plan cap increment | Simultaneous plan cap increment | Other direct values |
| --- | --- | --- | --- | --- |
| `transport` | -30 | +2 | +2 | `transport_capacity=-0.33`, legacy `naval_invasion_capacity=100` (the file marks it TODO as a temporary legacy dependency) |
| `landing_craft` | -30 | +2 | +2 | `amphibious_invasion_defence=0.15` |
| `tank_landing_craft` | -15 | +8 | +4 | `amphibious_invasion=0.25`, `amphibious_invasion_defence=0.5` |
| `mtg_transport` | -10 | +2 | +1 | `transport_capacity=-0.33` |
| `mtg_landing_craft` | -10 | +4 | +3 | `amphibious_invasion_defence=0.15` |
| `mtg_tank_landing_craft` | -10 | +5 | +4 | `amphibious_invasion=0.25`, `amphibious_invasion_defence=0.5` |

**A9 original modifier list (2026-10-09):** scan the installed data's `common/technologies`, `common/ideas`, `common/characters` and `common/abilities`, and deduplicate by the actual assigned keys. Commented-out assignments and technology or ability IDs with the same name do not count as modifiers. `common/characters` has no direct assignments of these keys. Characters can gain modifiers through traits in `common/unit_leader/00_traits.txt`. Also check `common/doctrines`, `common/country_leader` and `common/units/hq_support.txt`, to avoid missing actual sources in these directories.

Verification completed in v165: the actual target-state `naval_invasion_prep_days` and `naval_invasion_planning_bonus_speed` now enter the real plan preparation and the `division_upkeep` planning growth. The planning helper returns only the extra target-state values, and country or general values are not stacked twice. An unknown expression only freezes new planning or preparation work for that plan. It keeps the old value, and normal world production continues. The five airborne target-state modifiers, HQ liaison, the actual general's field marshal status and abilities, landing organization, supply grace and transport AA, and the landing defense of the actual reconnaissance network states are all consumed through the same pre-check and production interface. The amphibious and paratrooper category attributes of the army and naval templates themselves are consumed through actual template aggregation. A9 is recorded as implemented and awaiting testing under the original plan's scope of "consuming each actual modifier list entry, plus hourly integration over the landing window". The complete convoy spotting and new target identity, and the closed-source scheduling of organization during sea transport, are not uniquely determined by these modifier assignments. They are an explicit gap in naval-wide evidence and are not claimed as reproduced. The new regression is **NOT_RUN**.

| Modifier key | Example sources in installed data | Current consumption |
| --- | --- | --- |
| `amphibious_invasion`, `amphibious_invasion_defence` | `naval.txt`, `MTG_naval_Support.txt`, `ideas/denmark.txt` | Landing progress, beach combat |
| `naval_invasion_prep_days`, `naval_invasion_prep_speed`, `invasion_preparation` | The two transport technology trees, `ideas/denmark.txt`, `abilities/generic_leader_abilities.txt` | Plan preparation work and live preview |
| `naval_invasion_division_cap`, `naval_invasion_plan_cap`, `naval_invasion_capacity` | The two transport technology trees, `ideas/denmark.txt` | Plan and division counts and the national capacity threshold; the capacity combination is still derived |
| `naval_invasion_penalty` | `ideas/comchina.txt`, `ideas/denmark.txt`, etc. | Beach combat penalty |
| `naval_invasion_planning_bonus_speed` | `ideas/british_raj.txt`, `ideas/japan.txt` | Planning bonus for landing plans |
| `paratrooper_weight_factor`, `paradrop_organization_factor`, `paratrooper_aa_defense` | Glider ability; the special forces doctrine also has sources | Transport demand, landing organization, independent transport AA loss |
| `extra_paratrooper_supply_grace` | `ideas/army_spirits.txt`; general traits and the special forces doctrine | Extra supply grace frozen at landing |

`common/units/hq_support.txt:531` in the supplementary directory defines the HQ air liaison `air_invasion_preparation=-0.05`. In v165, HQs that are actually deployed, have completed cooldown, are not withdrawn, and still have an assigned general and front line apply this modifier. Hourly integration of airborne preparation does not reprice existing work. The specified directories above contain no same-named prefix modifiers that directly assign values to target states. For real target states, v165 still reads dynamic modifier expressions and enable conditions. An unknown expression refuses takeoff or freezes new landing or preparation work, and completed work is saved. The network-state `amphibious_invasion_defence` reads the real target state and the acting country. It must not become a flat bonus for any country. Ship and amphibious equipment names match the prefix, but they are not the combat or preparation modifiers above. The new regression has not yet been run.

- `CountryMods` aggregates these keys. Sources include researched technologies, national spirits, existing national leader and advisor traits, and doctrine modifiers. New games, loading saves and spirit changes all go through the same rebuild entry point. The existing base of 60 days, 1 plan and 4 divisions still comes from defines.
- The divisions per plan and the national plan count add the corresponding increments to the original base values, round down, and are clamped to non-negative. Preparing plans and divisions at sea occupy national capacity. The current national capacity is taken as "live plan cap × live divisions-per-plan cap + legacy `naval_invasion_capacity`". **This rule for merging old and new capacity is an engine estimate.** The installed data gives no combination formula for the old and new fields, so it cannot be claimed that the original national capacity is reproduced exactly.
- The actual transport ship demand for a departure multiplies the unrounded equipment weight estimate by `max(0,1+transport_capacity)` and then rounds up, with a minimum of one ship. Previews and execution use the same owner helper. After departure, the transport ships already occupied are kept, and physical ships are not added or removed when spirits change later. The representative prototype weight estimate for the nine-slot original equipment is still an approximation, and it has not been changed to the actual model weight.
- Preparation must complete `max(0,60+naval_invasion_prep_days) × max(0,1+invasion_preparation)` base days of work. Each day adds `max(0,1+naval_invasion_prep_speed)` days of work. It saves precision to one thousandth of a day. Previews and execution recalculate the remaining days from the current modifiers. At zero speed, progress is explicitly stalled. Changing spirits or completing technology during preparation does not discard fractional-day progress already made. A plan that is already prepared stays ready. This multiplicative combination, the precision and the ready-state retention are engine rules, and there is no original-game day-by-day live evidence.
- `amphibious_invasion` acts on the hourly progress speed at the landing site. For landing losses other than all-marine landings, `loss_scale=max(0,1+naval_invasion_penalty-amphibious_invasion_defence×AMPHIBIOUS_INVADE_LANDING_PENALTY_DECREASE)` is used. The combat multiplier is `clamp(1+AMPHIBIOUS_LANDING_PENALTY×loss_scale,0,1)`. The original coefficient 3.5 has been read. A negative national spirit penalty and a positive technology defense both reduce the penalty. **The exact combination of coefficients and modifiers is an inference.** The file comment only describes penalty reduction relative to transport technology and gives no closed-source arithmetic formula. No original-game live comparison has been run.
- The authoritative pre-checks for creation and execution, the `query::naval_invasion` preview, the hourly `Side::new`, and the landing penalty for units still at sea all consume the live modifiers together. With zero modifiers by default, the original 48-hour progress, and the initial 0.1 attack and 0.75 defense for non-marine units, are kept. All-marine landings are still affected only by progress scaling. The v140 `LandingClock` saves movement work in millionths. `hours_batch` advances the clock at both ends of an interval using the old modifiers, so mid-course changes affect only subsequent hours. Old saves without accumulated points keep the old elapsed-time interpretation, and no past modifier history is fabricated.
- Divisions in landing-plan preparation accumulate actual `Division.planning` through the existing daily upkeep path. The dedicated base bonus reads NMilitary's `NAVAL_INVASION_PLANNING_BONUS_GAIN=0.02`. On top of the existing planning skill and initiative modifiers, it multiplies by `max(0,1+naval_invasion_planning_bonus_speed)` and `max(0,1-NAVAL_INVASION_PLANNING_BONUS_MALUS)`. The original malus is 0, and the comment specifies that it applies to the gain. It is not deducted a second time in combat. The general army planning bonus does not duplicate this. Once preparation is ready, planning can still accumulate up to the existing planning cap. Departure, daily landing settlement and hourly landing all keep the actual planning figure. Combat consumes it through the existing planning attack and breakthrough modifiers, and later decay follows the original planning decay rule.
- v137 writes `preparation_work:u64` after the existing `days_left` only within a non-empty `NavalInvasion` element. Empty vectors and older element layouts add no bytes. v136 and earlier save only the remaining days, and after loading they rebuild the whole day's work following restoration of research and spirits. Fractional progress from old saves is not fabricated. A downgrade write to v136 is rejected when progress is non-zero. A newly created plan with zero work can still be saved in the original old layout. No new GUI or AI strategy has been added.

`naval_invasion_*` covers the real dual technology trees and the Danish national spirits, read-only previews, consistent transport volume between creation and departure, atomic rejection on capacity, at-sea capacity reservation, changes to preparation fractions and modifiers, zero speed, the actual attributes in hourly combat, the landing planning bonus, retention through departure and landing, the v136 byte layout and migration, and continued preparation under v137. This section records only the scope of coverage. The test execution status is determined by this batch's build output. It does not cover complete original-game comparison, genuine old-save sources, or long-term multithreaded acceptance.

The above landing modifiers specific to the commanding general and field marshal are supported. Full capability scope, state-scoped modifiers for target states, landing organization and reconnaissance rules remain unfinished. These changes must not be treated as completing all naval rules.

<a id="naval-invasion-gui-20261006"></a>

## Landing plan GUI

<a id="naval-invasion-gui-20261006-入口与操作"></a>

### Entry and operation

Click the separate **Landing plan** in the navy overview. This is not the fleet's "support landing" mission. Fleet missions are used for sea control and support along the way. Army landing plans are created in this panel.

1. In "New landing plan", choose the departure port or coast. The list shows the coasts where your forces are currently located, the actual port level, and the number of available units. The underlying system allows departure from a coast without a port. The interface adds no port restriction and does not automatically move inland units to the coast. Use the existing movement command first.
2. Select your own units; multiple selection is allowed. Switching the departure coast lets you add units from a different coast. Units already assigned to another landing plan or at sea cannot be added again. Inland or invalid units show the reason. You can clear the selection and choose again.
3. Choose a target land coast from the paged list or on the map. The list can be filtered by controlling country. The creation target requires control by yourself or an engaged enemy, under the existing rules. An invalid map click keeps the selection. Esc exits map selection.
4. Review the preparation days, the unit and plan caps, the required and available transport ships, and the passage and sea-control checks. Then click "Submit landing plan". Creation eligibility and departure eligibility after preparation are shown separately. Transport ships, routes and sea-control obstacles are not presented as creation restrictions when they are not.
5. In "Plans and voyage status", check the remaining preparation time and the latest departure obstacle. "Execute departure" becomes available once preparation is complete and the actual eligibility is met. Before departure, "Cancel unlaunched plan" is available. After execution the plan disappears, and the right side shows the voyage ETA of the corresponding units, transport ship occupancy, or the beach waiting or landing progress.
6. "Return to navy" closes the panel. Esc exits the selector, the map selection and the landing panel one level at a time. When an event or peace popup arrives, the panel is collapsed so the existing popup can be handled normally.

<a id="naval-invasion-gui-20261006-接口与边界"></a>

### Interface and boundaries

- `crates/core/src/view/naval_invasion.rs` and `crates/core/src/query/naval_invasion.rs` provide the catalog, assessment, plan_assessment, overview and validate_command. `src/gpu/naval_invasion_ui.rs` only consumes these views. The App submits operations to the existing Command.
- Creation and execution share the authoritative pre-check with the original order and rules. Available transport ships subtract existing voyages, at-sea resupply and the day's trade occupancy. The route for the same departure province is queried only once. The World is not copied. The catalog and state refresh only when the published version updates. The draft pre-check refreshes only when the version or selection changes. It is not recomputed on hover frames, and no pathfinding is run for each candidate target.
- The existing base has no command to cancel a voyage already launched, and no permanent archive of plan success or failure. The interface has no such placeholder buttons or new save state. The current session can track units departed from this interface, and after the voyage record ends it shows "currently at target / other location / unit no longer exists". Later movement is not asserted to be a definitive historical landing result. Loading a save resets this session tracking, while existing active voyage and landing records can still be displayed.
- No airborne expansion, naval support rules, amphibious combat or other gameplay was added. No changes were made to historical save assertions or hashes.

<a id="amphibious-landing"></a>

## Landing modifiers

For the current rules, see [C5](navy.md#codex-c5-military) and [landing technologies and national spirits](#naval-invasion-modifiers-20261007). Garrisoned targets are connected to hourly landing combat. Progress uses the saveable actual accumulated hourly work, and the v159 amphibious values for mixed battalions and support companies are also consumed on this path. C4d only completed the landing modifiers of its time and does not represent the complete landing mechanism. The fixed C4d multipliers below are historical records. The current section and the code take precedence.

<a id="amphibious-landing-原版依据"></a>

### Original basis

In `NNavy` in `common/defines/00_defines.lua`: `AMPHIBIOUS_LANDING_PENALTY = -0.5` (landing penalty), `AMPHIBIOUS_INVADE_SPEED_BASE = 0.5` (hourly progress of the landing process), `AMPHIBIOUS_INVADE_MOVEMENT_COST = 24` (total progress cost, so the landing process takes 24 ÷ 0.5 = 48 hours), `AMPHIBIOUS_INVADE_ATTACK_LOW = 0.2` and `_HIGH = 1.0` (the attack modifier interpolates from 0.2 to 1.0 with landing progress). In `common/units/infantry.txt`: marine battalions have `marines = yes`. The file comment indicates this relates to the formation in which all non-support battalions of a division are marines.

<a id="amphibious-landing-实现"></a>

### Implementation

- **Landing record**: when a C4c division reaches its landing day, it leaves `Landing { division, land_hour, marines }`, stored by division ID. `marines` indicates whether all non-support battalions of the formation have `marines = yes` (`DivisionTemplate::marines_only`; support companies such as engineers are not counted). The daily settlement deletes records for divisions whose progress has reached 100% or that have died. Airborne drops do not produce landing records.
- **Progress**: from the arrival day, progress advances 0.5/24 per hour, reaching 1 after 48 hours. Combat calculates progress by game hour (the combat view adds `landings` and `hour`).
- **Combat modifiers** (`Side::new`): while progress is not full, the attack, armored attack and breakthrough of non-marine divisions are multiplied by the attack scale × 0.5, and defense × 0.5. Marine formations are affected only by the attack scale, not by the -0.5. Scale = 0.2 + 0.8 × progress. Once progress is full, it returns to 1.0. For example, for a non-marine division: attack is ×0.1 at the moment of landing, ×0.3 after 24 hours, and defense is always ×0.5.
- **Save v83**: landing vectors (division, landing hour, whether marine) are appended after the sea-landing state. Old saves from v73–v82 still load (empty after loading). Writing a world containing landing records to an old format is rejected. The fixed fixture length is 11060, the header is 83, and there are six trailing empty vectors or fields.
- **Command line**: `naval-invasion list` adds the progress and current attack and defense modifiers of landed divisions.

<a id="amphibious-landing-近似与未完成"></a>

### Approximations and unfinished items

- `AMPHIBIOUS_INVADE_DEFEND_LOW = 1.5` and `_HIGH = 1.0` are already used for progress interpolation of the landing side's defense. The default initial defense of ordinary infantry is 0.75. The meaning and combination of this still need live-game comparison with the original.
- The original marine `amphibious.attack=0.5` already offsets the base -0.5 attack penalty and applies to the mixed ratio. Additional support company modifiers are also consumed. The defense exemption for all-marine formations is still an old approximation. Transport technology, national modifiers, the commanding general or field marshal, and landing planning are now described in [landing technologies and national spirits](#naval-invasion-modifiers-20261007).
- The landing penalty only changes combat figures. There is no `amphibious` terrain movement modifier. There is no landing organization, `NAVAL_INVASION_SPOTTING_*`, or naval support (bombardment).
- Landing work is now saved and accumulated by actual hour. The ETA for the whole transport leg still uses day-level voyage state. The original hourly crossing and landing organization process has not been fully restored.

<a id="codex-c5-military"></a>

## C5: Organization protection, paradrop permission and sea landings

<a id="codex-c5-military-编制界面"></a>

### Organization interface

Organizations with an explicit battalion-slot layout no longer offer summary battalion-count increase and decrease buttons, and the internal increase and decrease interfaces refuse changes. This prevents saves from clearing special-forces battalions or mixed armor layouts. The interface shows the actual battalion types and quantities. Slot-by-slot editing is still done through the CLI. Name, support companies, priority and equipment policy can still be changed. Legacy summary organizations can still be increased and decreased. Pure special-forces organizations can be saved, while empty organizations and inconsistent layouts cannot.

Automated validation covers the interface data and hit areas. There has been no actual click acceptance on the Windows desktop.

<a id="codex-c5-military-伞降与重试"></a>

### Paradrop and retry

When a paradrop order is issued, the actual fighters, missions, efficiency and war relations are re-read. It does not rely on previously cached air-superiority results. The base, the target and every airspace along the route must all pass permission. Contributions from the home country and from allies fighting the relevant enemy countries are added together. Contributions from all engaged enemy countries are added together. Neutral countries are not counted. An air-superiority mission counts its effective sorties in full, and an interception mission counts half. The local original defines' `PARADROP_AIR_SUPERIORITY_RATIO` (default 0.7) controls the threshold.

The route from the transport base to the target uses the shortest lateral wrap-around straight line, as a pixel-coverage route. This is not the original flight-route algorithm. Passage is allowed when the enemy has no effective sorties, even if we also have none. This is an engine approximation. An invalid mapping rejects the order. When a rejection is due to insufficient air superiority, divisions, equipment and transport aircraft occupancy are not changed. Divisions currently crossing the sea cannot paradrop or establish an airborne plan at the same time.

`air-invasion go` removes only members that successfully took off. Valid members that did not take off remain in the prepared plan, and can be sent with `go` again after transports return or air superiority improves. Members who have died or no longer belong to the country are cleared. Members that succeeded are not sent again in the next round. An immediate `paradrop` and plans still use the same permission interface.

<a id="codex-c5-military-海上运输与守军登陆"></a>

### Sea transport and garrison landings

A division in transit keeps its departure province as a reference for returning. It is no longer counted as that province's garrison, and it does not take that province's land combat damage or land movement. It does not occupy land supply, does not conduct exercises, and does not accept reinforcements or automatic re-equipping. During transit, movement, release, reorganization and paradrop are rejected. Corps membership is still updated as a complete two-sided transaction.

After reaching an enemy-controlled target that has a garrison, the division keeps its transit status and takes part in the target's hourly combat. Land combat damage is used, with the target terrain, coastal fortress and amphibious modifiers applied. A division participating in that target lands only after it successfully gains control on behalf of itself or an ally. Other units from the same departure port do not teleport along with it. The hour after landing, it enters the ordinary land combat index.

Landing progress starts at midnight on the expected arrival day, and landing does not restart the window. A non-marine unit still fighting at sea keeps the base amphibious penalty even after the 48-hour progress has ended. Pure sea occupation with no garrison waits one hour. This is an engine approximation for a virtual attack source. Control attribution in multinational mixed attacks follows the existing stable selection, and does not represent full war-faction rules.

A crossing ends when organization is insufficient, transport ships fall to zero, the target becomes invalid, or the target becomes neutral. The return destination preferentially chooses the original coastal province if it is still controlled by this country or a non-hostile ally. Otherwise, it chooses the coastal province with a friendly naval base that is nearest to the original port. Ties are broken by province number. If there is no port to return to, the division is totally lost and the transport occupancy is released.

<a id="codex-c5-military-船损记账"></a>

### Ship loss accounting

Fleet raids reuse the existing `convoy_raid` proxy formula. They affect only crossings passing through their mission sea area and the unoccupied transport pool. The existing nationwide submarine raids remain a nationwide proxy. Each national transport-ship loss is deducted only once. It is allocated to the relevant crossings by division ID and by integer ratio, and reserved ships on other routes are not taken. The loss ratio reduces the current strength and organization of the division carried. Named equipment and independent equipment shortfalls are coordinated with casualties, and the national equipment stockpile or capture pool is no longer deducted additionally. Pausing reinforcements does not clear existing equipment shortfalls.

Sea areas come from the current straight-line pixel route and the coastal sea areas of the departure and target. They are not a complete land-avoiding route. Damaging personnel and equipment by the ship-loss ratio is also an engine approximation, not the original per-ship or per-soldier probability. Without a crossing, the previous ship-loss rules and their side effects remain in place.

<a id="codex-c5-military-仍未完成"></a>

### Still unfinished

- Transport aircraft being shot down, disrupted paradrops, and airborne combat where drops land directly into a province with enemy forces.
- The navigability and sea-control thresholds are connected. Full reconnaissance, transport technology and general modifiers are still limited.
- [AI basic landing plans](ai.md#ai-naval-invasion) have since been connected. AI paradrops, a fuller landing strategy and GUI plan editing are still unfinished.
- All original landing modifiers, hourly transport loads and the complete special DLC rules.

<a id="ship-ledger"></a>

## Per-ship catalog, identity and simultaneous fire

<a id="ship-ledger-3-模組-api-摘要"></a>

### 3. Module API summary

<a id="31-naval_ship_catalog靜態資料"></a>

### 3.1 `naval_ship_catalog` (static data)

- `ShipCatalog::load(game_dir)`: reads `common/units/equipment/ship_hull_*.txt` (308 hull definitions: MTG hulls plus legacy hulls such as `battleship_1`), `common/units/equipment/modules/00_ship_modules.txt` (282 modules, skipping the file-level `limit` DLC gate keys), `common/units/*.txt` (7 ship-type classes: `battleship/…`, classified by `type`), and `create_equipment_variant` in `history/countries/*.txt` (772 named designs, with recursive scanning of DLC conditions).
- `ShipCatalog::resolve(owner, hull, version: Option<&str>, dlc: &dyn DlcEligibility) -> Result<ResolvedDesign, Vec<DesignIssue>>`: the hull inheritance chain (`parent`→`archetype`, first-set wins, same semantics as `equipment.rs`), plus module fitting (`add_stats` summed, `add_average_stats` averaged, `multiply_stats` multiplied), plus named variants. Variant lookup first tries the exact (owner, hull, name), then falls back to a lookup within the same hull family (archetype). This handles the original's cross-name references, where a legacy OOB refers to an MTG hull-name variant. When the legacy dictionary has several definitions, the last one whose eligibility holds is used. This policy is kept for old saves and the standalone API, and does not prove the real historical parent-version execution order. The v139 World uses the initial historical record frozen after the replay described in the section above.
- `parse_naval_oob(src)` / `load_naval_oob_file(path)`: a `fleet → task_force → ship` tree, including the synthetic container for ships outside fleets and the `add_equipment_production` count.
- `find_naval_oob_refs(country_dir) -> Vec<OobRef>`: recursively collects all `set_naval_oob` entries in each country's history file, **recording each one's `has_dlc` condition** (supports `not`/`NOT`, conjunction of multiple conditions, and `if`/`IF` with `else`/`ELSE`). Unmodeled limit markers are recorded as `unknown`. When `OobRef::active(&dlc)` is False or Unknown, the reference must not be loaded (fail closed).
- `role_of(class, hull)`: maps the class `type` to `ShipRole::{Capital, Screen, Submarine, Other}`. An unknown definition returns `None` and is not guessed.

<a id="32-naval_ship_runtime執行期狀態"></a>

### 3.2 `naval_ship_runtime` (runtime state)

- Identity: `ShipId(u64)` / `FleetId(u64)` increase monotonically and are never reused. Data identity (`hull` + `variant=(design source country, version_name)`) is kept separate from display name (`name`, which may repeat and may be empty). Foreign design source countries are stored separately from holding countries.
- `ShipInstance`: owner (engine country id), class, role, hp/hp_max, `status ∈ {Available, Repairing, Sunk}`, `fleet: Option<FleetId>` (None = the country's reserve pool; each ship belongs to at most one fleet), home_port, experience, pride, sunk_day.
- `register(ShipDraft)`: structural validation happens before an ID is issued, so a failure consumes no ID. Also `create_fleet` and `peek_next_fleet_id`.
- Transfer plan `TransferPlan{owner, steps: Vec<TransferStep>}` (`CreateFleet` = split off a target, `ToFleet`, `ToReserve`): `validate_transfer` / `apply_transfer` are all-or-nothing. Unknown ships or fleets, cross-country transfers, sunk ships, duplicates within the plan, no-op operations, and stale fleet IDs are all rejected, and the **snapshot bytes remain unchanged** (verified by tests).
- `mark_sunk(&[SinkRequest], day)`: a ship is sunk only once. A duplicate or mixed batch rejects the whole batch. The ship is removed from its fleet and all active sets, and the record is kept (sinking day, sinking country).
- `apply_combat_outcomes(&[(ShipId, hp_after)], day)`: values only decrease, are clamped at 0, and a ship reaching 0 is sunk. The batch is all-or-nothing. **This is the only entry point for writing combat-module results back.**
- Repair: `plan_repair(owner, day, candidates, env: &dyn RepairEnvironment, rules: &RepairRules)` plus `apply_repair`. Capacity values and port eligibility are supplied by the caller's adapter (`Tristate::Unknown` is never allowed through). Candidates are allocated in ShipId order (independent of input order). Allocation stops when capacity is exhausted, and support smaller than one unit is distributed proportionally. Ships with no port, at sea, sunk or undamaged are listed with explicit skip reasons. A fully repaired ship returns to `Available` and does not exceed hp_max.
- Aggregation: `fleet_counts`, `country_counts` and `sunk_counts` are always derived from ship instances. `LegacyBatches` (anonymous aggregates) and instance statistics are presented through `country_forces` in two clearly labeled fields, and they are **never silently merged**.
- Snapshot: `snapshot()` / `restore(bytes)` (the module's own binary format `GLM2NAVY` v1, with byte-level canonical re-encoding equality). Before a restore, a full structural validation runs (dangling references, double ownership, illegal hp, sinking contradictions, an ID generator behind the data, truncation, trailing data, a wrong magic number or a version mismatch → `Err`, rejecting the whole thing). `validate()` is public for integration self-checks.

### 3.3 `naval_ship_combat` (pure-function combat)

- `CombatShip::from_instance(instance, catalog, tag_of, dlc)`: resolves a combat snapshot from the runtime ship and the catalog (the design source country comes from the variant, and purchased ships use the original design values).
- `resolve_naval_battle(ctx: &BattleContext{zone, day, seed}, side_a, side_b, rules: &BattleRules, subs_detected: [bool; 2]) -> BattleReport` is a pure function:
  1. Both sides' snapshots are sorted globally by ShipId internally. **Input order, swapping left and right, and rerunning do not change the result.** The same seed and the same set produce a byte-identical report.
  2. Screen efficiency = screens / (capitals × `screens_per_capital`), clamped to [0,1].
  3. Target pools: heavy guns target capital ships (falling back to destroyers when none exist, with a penalty parameter). Light guns target screening ships (falling back to capital ships). Torpedoes mainly target screening ships, with capital ships weighted by `1−screen efficiency` (unreachable under full screening). Depth charges target submarines, and **only when the caller asserts they have been detected**.
  4. Hit chance = max(`COMBAT_BASE_HIT_CHANCE` × min((hull hit area ÷ weapon hit area)², 1) − evasion, `COMBAT_MIN_HIT_CHANCE`). Hull hit area = 100 × visibility × class factor ÷ (0.5 × speed + 20) (wiki formula, v141). Damage = attack value × `COMBAT_DAMAGE_TO_STR_FACTOR` (0.6) × penetration table (`NAVY_PIERCING_THRESHOLDS`: penetration ÷ armor ≥2, 1, 0.75, 0.5, 0.1, 0 map to 1, 1, 0.7, 0.4, 0.3, 0.1) × random factor (1 − `COMBAT_DAMAGE_RANDOMNESS`) to 1 × critical hits (guns 5% × the penetration table's critical value, with the multiplier 1 to 5 times according to the target's reliability; torpedoes 10%, 2 times). Torpedoes and depth charges ignore armor.
  5. After all fire is computed from the snapshot, results are settled once: HP is reduced to zero at most, sinking happens exactly once, and `killed_by` records the largest damage source (ties are broken by weapon class order and then the attacker ID, in stable order). The battle report includes per-target aggregated `Hit`, `SideOutcome` for both sides, `screening`, and `sunk`.
- `group_into_sides(all, at_war)`: helper for grouping allies and enemies in multinational sea areas.
- Random source: an embedded splitmix64. The seed is supplied by the caller and mixed with zone and day.

<a id="ship-ledger-4-規則來源與近似重要"></a>

### 4. Rule sources and approximations (important)

**Original data sources** (all in the local `game-data/`):

| Data | Path | Use |
|---|---|---|
| Hull and variant attributes | `common/units/equipment/ship_hull_{light,cruiser,heavy,carrier,submarine}.txt` | HP (`max_strength`), speed, detection, visibility, resources, `default_modules` |
| Module attributes | `common/units/equipment/modules/00_ship_modules.txt` | `add_stats` and similar for gun, torpedo, sonar and armor modules |
| Ship type classes | `common/units/{battleship,destroyer,submarine,…}.txt` | `type` classification, `hit_profile_mult`, `max_organisation` |
| Named designs | `create_equipment_variant` in `history/countries/TAG - Name.txt` | Resolution target for OOB `version_name`, DLC conditions |
| Naval OOB | `history/units/*naval*.txt` | Fleets, ship names, `definition`, equipment references, experience |
| Combat defines | `common/defines/00_defines.lua` | `COMBAT_BASE_HIT_CHANCE=0.1`, `COMBAT_MIN_HIT_CHANCE=0.005`, `GUN_HIT_PROFILES={70,100,45}`, `HIT_PROFILE_MULT=100`, `HIT_PROFILE_SPEED_FACTOR=0.5`, `HIT_PROFILE_SPEED_BASE=20`, `BEST_CAPITALS_TO_SCREENS_RATIO=0.25`, `COMBAT_EVASION_TO_HIT_CHANCE=0.007` (+ torpedo ×10), `DEPTH_CHARGES_HIT_CHANCE_MULT=1.1`, `DEPTH_CHARGES_DAMAGE_MULT=0.7` |
| Repair defines | Same as above | `NAVALBASE_REPAIR_MULT=0.05` (repairs one ship per level, 5% strength per day) |

**Clearly marked approximations** (the original files do not give the formula structure. All are injectable `BattleRules` parameters, and the default values are only reasonable starting points):

- `shots_per_attack_point` (number of shots per exchange of fire) and `light_vs_capital_penalty`. Hit chance, damage, penetration and critical hits have used the original definitions and wiki formulas described in item 4 above since v141 (actual combat goes through `BattleRules::from_defines`). The +40% hit bonus from screening and positioning are still not modeled. The wiki's submarine exposure values (3.5%, 16/20 hours) do not match the local definitions. The definitions mark them as deprecated, and the engine follows the newer formula given in the definition comments.
- The multiplication base for the module `multiply_stats` (using the sum of "base + additive").
- Repair: 5% of `hp_max` per day, and one unit of capacity repairs one ship. Both are read directly from the `NAVALBASE_REPAIR_MULT` comment. The dockyard contribution has no separate formula, and is absorbed by the caller's capacity figure.

**Not modeled** (listed explicitly, not presented as complete): organization damage (`max_organisation` is loaded but unused), carrier aircraft combat, mines, weather, full detection and disengagement, and the details of `MIN_HIT_PROFILE_MULT` in `hit_profile`. Legacy `upgrades` are connected to historical and player designs and to the real ship attributes. The frozen initial historical `design_team (mio:)` and its runtime semantics that are not yet covered are described in [historical design execution flow](#naval-history-designs-20261007). The player MIO connection is described in [naval design snapshot and manufacturers](#naval-mio-20261007). The old pure-function calls keep the caller detection API, while actual named navy uses the hourly state.

<a id="ship-ledger-6-未解析分支誠實清單不以忽略後的成功數冒充全量支持"></a>

### 6. Unresolved branches (honest list; ignored-success counts are not passed off as full support)

1. **CAN "Saguenay Class" on `ship_hull_light_1` ×7** (with MTG on): no variant definition exists in the full data (a dangling original reference of the same type as `Kuma Class`). Diagnosed and skipped.
2. **Worlds without MTG**: the JAP legacy OOB "Kuma Class" (`light_cruiser_1`) is likewise a dangling reference. The GER legacy OOB "Deutschland Class" (`heavy_cruiser_1`) and "Königsberg Class" exist only in the DDR country file and scripted effects (a cross-country definition that this layer does not adopt; the discipline that keeps holder country and design source country separate takes priority). Related ships are diagnosed and skipped one by one in this simulated state.
3. **Nameless ships**: the original OOB allows a `ship` entry without `name` (the game names it from the `names_ships` roster). This layer allows registration with an empty display name (identity comes from ShipId). Roster naming is not modeled and is listed for the next batch.
4. `add_equipment_production` (shipbuilding orders): parsed and counted, but not modeled (the work order explicitly excludes shipbuilding from this batch).
5. `convoys`, carrier aircraft, minefields and minesweeping, and lend-lease transfer of ships: not done (outside the work order's scope).

<a id="port-strikes"></a>

## Port strikes

`crates/core/src/sim/port_strike.rs` (v141): a new air mission, "port strike" (`AirMission::PortStrike`; in player JSON it is `port_strike`).

- **Eligible wings**: close-support wings. The engine places close support, naval bombers and tactical bombers all in this category.
- **Targets**: docked ships at ports in states within the mission air zone that belong to countries at war with us. A ship counts as docked if any of the following holds:
  - it is under repair;
  - it is being refitted;
  - it is in the reserve pool (belongs to no fleet);
  - its fleet is under a standby order (`Hold`).
  - Each day one state is selected in rotation from among the states that have targets and are within the wing's range.
- **Sorties**:
  - As with logistics strikes, the aircraft sortied are calculated, including night and efficiency.
  - The state's anti-air fire inflicts losses first (`state_aa_strike_losses`).
  - The sortie cap is `NAir.NAVAL_STRIKE_BASE_STR_TO_PLANES_RATIO` (0.03) × the sum of the hull values of the docked ships, rounded up.
- **Damage**:
  - Hit ratio = `naval_strike_targetting` ÷ 10 × `NAVAL_STRIKE_TARGETTING_TO_AMOUNT` (0.3), capped at 100% (wiki).
  - Hull damage = number of aircraft × hit ratio × `naval_strike_attack` × `NAVAL_STRIKE_DAMAGE_TO_STR` (1.0).
  - Expected damage is distributed by target weight: maximum hull value × ship-class factor (`NAVAL_COMBAT_AIR_*_TARGET_SCALE`: submarines and escorts 10, capital ships 50, carriers 200) × (1 + 5 × proportion of hull already damaged) × (1 + 5 × the degree to which anti-air is below 5). The original picks one ship per wing at random, weighted; here the expected value is distributed instead.
  - A ship being refitted has its refit progress reduced instead, using `apply_named_naval_port_damage` (`SHIP_REFIT_DAMAGE_TO_PROGRESS_FACTOR`).
- **Aircraft values**: named models use the `port_strike` mission values from the design file. Aircraft without a model use the airframe base values of 1 and 1 (an engine estimate).
- **Not modeled or pending verification**: damage to port buildings (`PORT_STRIKE_DAMAGE_FACTOR`), organization damage, anonymous fleet counts (only named ships are struck), and AI issuing port strikes. Ship anti-air now shoots down the aircraft actually sortied, using the engine estimate described below in this section. However, the exact original hit formula and live-game comparison are still missing.
- **Saves**: mission code 7. Saveable from v141 onward. Older formats refuse writes.

Validation (written, to be run in one unified pass at the user's request):
- Synthetic tests: docked-ship determination, mission rules, sortie cap and damage distribution, v141 round trip and write refusal.
- Real-data tests: checking against the defined values.

<a id="naval-player-engagement"></a>

## Player engagement control, combat readiness and submarine disengagement (engine rule, v212)

Named task forces with physical ShipIds can set an engagement aggressiveness from 0 to 4: never initiate combat, low, medium, high, or always engage. The multipliers are read from `NNavy.AGGRESSION_SETTINGS_VALUES`. The default is medium. Anonymous legacy fleets without per-ship identities offer no fake valid options. An explicitly saved setting takes priority over the player or AI default. Converting a human country does not reset it. Different friendly fleets on the same side still take the highest aggressiveness. A value of zero never initiates new combat. When attacked by the enemy, the fleet still takes part in defense, and existing combat continues under the disengagement rules.

The player JSON action is `fleet_aggression`, with parameters `fleet_id` and `level`. The `navy` query returns `fleet_engagement_policy`, which includes the level, the multiplier, whether it can be set, the reason for refusal if it cannot, and whether the fleet can currently join new combat. The GUI fleet policy menu offers five options alongside the existing repair priority and detachment return-to-port options. The text CLI uses `navy aggression FLEET LEVEL`, and the `navy` list shows the current level. All entry points share the checks for survival, ownership, named identity and the refit detachment lock. An illegal setting does not change any state.

The joining threshold for patrol and strike groups reads `MIN_REPAIR_FOR_JOINING_COMBATS`, selecting 0, 0.5, 0.7 or 0.9 according to the existing repair priority. The fifth AI-managed entry is still kept in the loaded array, but the existing player repair policy supports only 0 to 3. The engine rule requires that each usable physical ship in the task force meet both its HP / maximum HP and its organization / maximum organization thresholds. New combat is evaluated for initiation strength, aggressiveness and search using only the friendly fleets that meet the threshold. Compliant allies do not drag non-compliant fleets into an offensive. When the enemy attacks, damaged fleets can still defend. The threshold also limits joining existing combat, but it does not remove ships already in the battle. Other missions follow the existing admission rules.

Submarines on commerce-raiding missions additionally read `SUBMARINE_ESCAPE_RATIOS` (1000, 3, 1, 0.5, 0.1), selected according to their fleet's engagement level. When "the number of anti-submarine platforms with a positive `sub_attack` in legal observations × the ratio ≥ the number of active submarines on our side", and at least one still-valid anti-submarine platform observation exists, the submarines enter the existing disengagement check. Platforms that have not been detected and ships known to have no anti-submarine capability are not counted. Enemy deaths that were not observed do not magically update memory. This is a listed engine count rule. It still observes the minimum combat hours, the hourly disengagement probability and the speed accumulation. After success, the submarines return to port along the actual route and do not exit by teleport.

v212 saves each fleet's ID, owning country and level, and rejects invalid, duplicate or out-of-range policies. When a fleet is removed, ownership is cleaned up or a country is reset, invalid settings are removed. Tests cover rejection without side effects, the five GUI levels, JSON and CLI, saving and loading the policy and replaying the receipt, durability and organization thresholds, the actual admission to combat, and the connection from the submarine ratio to hourly disengagement. Execution results are governed by the [current status](current-status.md). Cases not yet run must not be treated as passed.

<a id="naval-information-assessment"></a>

## Convoy strength and intelligence uncertainty (engine rule, v213)

The retreat assessment for both initiating and ongoing combat now shares `naval_engagement_will_at`, which explicitly takes the real sea area and the military hour. Enemy inputs come only from this country's observations or from observations legally shared at the time. Decisions do not scan the actual enemy side's ShipIds, counts, equipment or HP to fill in values.

When search or air reconnaissance actually obtains new observations, the firepower, HP, armor, penetration and anti-submarine capability of the ships detected in that event are frozen. General fleet contact does not reveal submarines that were not independently discovered. When an observation is not updated, secret damage, refits, reinforcements or deaths are not re-read. The report decays the quality of the original search or air source over 4 and 12 hours. If no legal intelligence exists, it returns Unknown and is not treated as zero enemy strength. Shared eligibility uses the current faction and direct superior-subordinate relationships. Peace or public-country resets and natural expiry clear memory, and no future data is used.

The local NNavy `INTEL_LEVEL_LOW_STRENGTH_ESTIMATE_HALF_RANGE_PERCENTAGE=20` and `...MEDIUM...=10` are loaded as percentages. For low and medium quality, the conservative upper bounds for the composite strength of a snapshot are ×1.2 and ×1.1. Exact quality is ×1. Multiple observations are deduplicated by entity identity, with newer observations taking priority. For mixed quality, the larger half-range is used. Under normal settings, Unknown does not start combat proactively. An explicit "always engage" setting may accept unknown strength, but it must still pass the formal immediate-contact threshold. Unknown alone does not prove that our side has been overwhelmed. Existing HP, organization and known anti-submarine threats can still trigger retreat, and a retreat already in progress keeps its original clock.

For our own convoys, only the actually departed or configured shipping pools from the existing `convoy_engagement_roles`, and current sea-area exposure, are counted. Idle ships in the treasury are not counted. For enemy convoys, a ship-count observation is left only after actual combat contact. One cannot learn the enemy's whole-sea cargo traffic by seeing a single escort. Base attributes are read from the full `convoy_1` (locally light gun 0.25, HP 60, penetration 1). If a complete, parsable model is missing, combat power is not invented to fill the gap. `AGGRESSION_CONVOY_STRENGTH_FACTOR=0.3` multiplies the convoy's overall "firepower × durability", then adds the result to fleet strength. It does not multiply each component separately, which would give 0.09, and it does not create fake ShipIds. Sea-area exposure follows the existing route ledger. It is not new hour-by-hour navigation for each transport ship.

v213 saves the observation and capability snapshots at that time. Reads and writes check ordering, uniqueness, country, sea area and hour, and finite non-negative attributes. Historical enemy-ship memory does not require the current secret registry to remain the same. Synthetic cases cover Unknown, future and expired observations. Low and medium exact quality changing actual initiation and retreat. Unobserved secret changes. Real departed convoys and the 0.3 weight. Individual air-reconnaissance events. Anti-submarine detection. Hourly wrap-up for the day, and save/load continuation. Actual validation results are in the [current status](current-status.md).

<a id="physical-naval-support"></a>

## Physical naval support ships (engine rule)

This section describes the merged implementation. Validation progress and results are tracked in [current status](current-status.md). Data-dependent values below are read from installed data; no original executable was inspected.

A usable support actor is an actual funded support_ship or repair_ship equipment instance in a same-owner, actual named fleet with the recipient. Its live Available hull must share the fleet physical navigation cursor, be outside repair/transfer/refit/chase service and have positive HP. Anonymous aggregate ships never supply support. Port access is required on land; the four geographic stat modifiers apply only at an operational port actually controlled and held by the actor's country. At sea no home-port state is borrowed. Allied permitted ports allow base service but cannot lend their own geographic bonus to foreign vessels.

The native modifier_stat identifies naval_general_support or naval_repair_support capacity100/150. Readiness multiplies fitted capacity by current HP/maxHP and funded crew share. The native equipment manpower is paid once from actual current integer manpower at completion/admission. Missing crew is funded only when the entire required increment is affordable; unfunded crew contributes no support and reduces actual movement capacity; there is no negative pool and no invented regional claim. Captured/dead crew is lost, with no old-owner refund. A real same-owner refit may refund a decreased crew requirement or fund an increased requirement; official completion synchronizes this before save. Explicit captured-pending crew is a legal persistent state, contributes zero and must be funded by its current owner once.

The engine's capacity demand is the sum of eligible same-fleet combat ship fitted maximum HP. Capacity is multiplied by max(0,1+country value_factor+eligible geographic-state value_factor), divided by demand and clamped to [0,1]. Engine rule: each base repair value from the content is then multiplied by this ratio and max(0,1+country factor+eligible geographic-state factor). Country sources are aggregated once; the state ledger is not substituted for or applied twice to country totals. Missing/nonfinite base static source is an explicit visible refusal. Negative finite modifiers remain legal and bounded.

General support projects effective maximum/current organisation, actual hourly morale recovery and mission/refuel range. The persistent org book remains in base-class units. Projection preserves current/max proportion under source changes and never fills a deficit. All org writers operate in base units; zero-support damage/recovery arithmetic remains the prior path. New support hulls also impose their actual native sailing-range ceiling on the formation.

Repair support reduces only the excess multiplier of an actual combat critical hit. Lethal gun/chase/carrier-air reports are finalized atomically: surviving providers after the same report may rescue a live recipient once using a deterministic ship/hour/report-bound decision. A real reachable operational repair port with current yard admission is required. Success retains at most the native recovery HP fraction without healing above pre-hit HP, detaches into the actual repair voyage and schedules normal repair. Failure commits the original loss. Existing Sunk records never revive. Only the final outcome enters sunk records, losses, war-score and downstream organisation conversion. Mines and natural wear are not rescue rolls.

Natural sea wear is a new engine rule. Each actually observed interval freezes (1 − clamp(fitted reliability,0,1)) × ATTRITION_CHANCE and source attrition reduction, with ATTRITION_DAMAGE_STR/ORG and MOVING read from NNavy. A real active leg uses MOVING, stationary sea uses1, and port uses0. Wear settles at the end of every interval including hour24, before boundary callbacks; old work is not repriced by later technology, modifiers or ownership. The same live hull still pays its old frozen exposure if ownership commits at the boundary. It never synthesizes earlier work from a newly seen actor. Persistent micro-remainders pay integral HP and .001 org quanta; the ordinary org recovery clock remains independently owned. These are ship hull clocks, unrelated to truck/equipment wear.

The designer, yard build route, actual fleet editor, move/fuel/repair commands and owner-only queries use the physical identities. Queries show funded crew, capacities, exact source IDs, ratios, effective org and source/admission refusals. Native support classes' supply_consumption raw field is not a new autonomous global logistics cost in this package; existing IC/steel, native hull propulsion fuel and the explicit crew cost are the modeled costs.

Exact loaded special-project speed keys use the [complete direct STATE mechanism](direct-state-modifiers.md): their geographic state modifier enters the actual facility's staffed scientist/project work speed once, with unknown catalog IDs rejected.

NavalSupportRuntime is part of the current save220 format, without migration. Full Header roundtrip, reader refusal, saved continuation and 1/8-thread regressions accompany the implementation; their execution results are recorded in [current status](current-status.md).

Fitted source: support mechanism resolves the actual service recipe plus immutable equipment/MIO/reward snapshot once for manpower, capacity and reliability. Cached and uncached combat adapters share the same live support tail, applied once after ordinary stats assembly. Current crew and provider HP/state effects are never captured inside cached templates. Formal instant equipment-reward commits validate positive fitted support crew/capacity and synchronize the crew requirement before returning, so an immediate Header remains legal. Geographic port modifiers use the generic completed-building plus direct API once, under the same own-controller/holder guard. Moving exposure additionally requires permitted next edge, positive effective propulsion and all actual slowest fleet participants, with live combat/hold pauses excluded.
