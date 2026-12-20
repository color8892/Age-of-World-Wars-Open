# Air Force, Aerial Transport, and Paradrop

For historical batch validation and version migration records, see Air Validation History.

## Hourly flight and fuel settlement (2026-12-14)

The accident pass prepares a common aircraft ledger before forecasting losses. A batch needs at least 64 active wings, strictly increasing wing IDs, independent modifier reads and more than one worker. Each forecast uses the original wing, day, hour and model for its draw. Charges stay in wing order. The serial path handles smaller batches and dependent reads. See `air_accidents_match_serial_settlement_for_large_mixed_batches`.

Airport fuel planning can read separate wings concurrently. The shared budget, first refill, carrier reservation and day rollover still settle in order. The tests in `crates/core/tests/readiness_contracts/airport_fuel_tests.rs` compare repeated requests and the next day.

## End-of-day building damage (2026-12-14)

Fractional damage belongs to a working level at a specific site. Resistance activity and scorched earth can exhaust a site after the recruitment cleanup step. Day-end reconciliation drops its remainder after these changes and keeps every valid remainder at other sites. The save validator still rejects fractions tied to missing levels or invalid province and state pairs. See `end_of_day_building_loss_retires_only_the_exhausted_fraction_before_save`.

<a id="detection-modifiers"></a>

## Air Detection Modifiers (Engine Rules, 2026-10-26)

- **Mission Detection**: The count of wings on Interception and Air Superiority missions counted toward detection is multiplied by (1 + wing owner's `air_interception_detect_factor` / `air_superiority_detect_factor`).
- **Strategic Bomber Visibility**: The observing country's detection chance in the air zone is multiplied by (1 + the zone's enemy aircraft count-weighted `strategic_bomb_visibility`); only strategic bombers carry this value.

When all values are 0, the result is bit-for-bit identical to prior behavior.

<a id="air-engine-rules"></a>

## Air Engine Rules (2026-10-26, v210)

The following are engine rules designed in-house and do not claim vanilla equivalence.

<a id="carrier-transfer"></a>

- **Carrier Sortie Cycle**: In naval combat, carriers cycle every `CARRIER_HOURS_DELAY_AFTER_EACH_COMBAT` (3) hours, with launch, transit, strike, recovery, and turnaround sequentially taking 0 / 0 / 0 / 2 / 1 hours, officially formalized as an engine rule.
- **Carrier Ownership Transfer**: When an entire carrier is transferred to another nation (peace conference, civil war, capture), wings docked entirely on deck are transferred along with it, preserving model, source nation, and reliability batches; total aircraft counts for both nations are adjusted synchronously. Wings that still have aircraft airborne or in turnaround at the moment of transfer land or suffer losses according to existing rules.

<a id="air-loss-allocation"></a>

- **Loss Allocation**: For an aggregate loss `L` of anonymous air wings, losses are distributed proportionally to participating wings based on their sortie count in this engagement, rounded using the Largest Remainder Method (Hamilton method); in ties, lower wing IDs take precedence, with each wing capped at losing its own sortie count (`air_combat::proportional_split`). The named model path settles batch-by-batch per (wing, model) and is unaffected.

<a id="air-overlap"></a>

- **Interception Overlap Share**: `AirOwnerContacts::reach(zone, a, b)` represents the proportion of a's reachable area that b can also reach. In air combat, effective sorties of a against b = sorties × reach(a, b), used simultaneously for firepower allocation `share`, the 3x cap on visible enemy aircraft, and damage calculation; aircraft outside the overlap zone do not participate in combat. Once both sides make contact, the share is at least 25% (user decision, `AIR_MIN_OVERLAP_SHARE`), preventing vast air zones with distant bases from having virtually no air combat. Carrier cycles do not carry area data and have a ratio of 1.

<a id="air-weather"></a>

- **Weather Mapping**: Mud = light rain (`weather_rain_light`), monsoon rain = heavy rain, deep snow = blizzard, desert heat = sandstorm (`weather_sandstorm`; engine generates desert heat only in desert terrain during summer). The four keys `air_mission_efficiency`, `air_bombing_targetting`, `air_detection`, and `air_accidents` are unified via `Defines::air_weather`; mission efficiency, bombing targeting, detection, training, and carrier launches all read from the same source.
  - Accidents: probability is multiplied by (1 + area-weighted average of `air_accidents` within wing reachable range).
- **Accident Probability Unit**: `ACCIDENT_CHANCE_BASE` is treated as a percentage per vanilla comments, where 0.1 means 0.1%; all three accident calculations (land-based, carrier cycle) multiply by 0.01. Accidents are therefore far less frequent than previously.
- **CAS Shoot-down and Final Damage Cap**: Follows the current formula, officially formalized as an engine rule, no longer a pending guess.

<a id="air-war-score"></a>

- **Air and Naval War Score** (`air_war_score.rs`, following the `war_contribution` ledger):
  - Shoot-downs: Industrial cost of downed planes (actual cost for named models, archetype cost for anonymous models) × `WAR_SCORE_AIR_IC_LOSS_FACTOR` (0.08). Allocated among nations engaged with the victim nation in the same air zone based on firepower (sorties × attack).
  - Division AA Shoot-down of CAS: Candidate divisions' (including reserves) actual AA values accumulate by owner nation, retaining existing average AA and shoot-down formulas. After physical losses are successfully committed, the industrial cost of actual losses is distributed according to each country's expected AA loss share; shares lacking nationality or not at war with the victim are not shifted to others. Named planes use frozen costs of destroyed models; anonymous planes use archetype costs. Existing wing / model / hour high-water mark receipts consume losses and score simultaneously, including save replays; no new persistent fields.
  - Strategic Bombing: Actually destroyed building HP × `WAR_SCORE_STRATEGIC_BOMBING_FACTOR` (0.02), separately recorded in decayable `bombing_war_score`. On the 1st of each month, each entry deducts `WAR_SCORE_STRAT_BOMBING_DECAY_PER_CIVILIAN_FACTORY` (0.10) × bombed nation's civilian factory count, down to a minimum of 0, deducting an equal amount from total war score.
  - Sinking Ships: Crew manpower × `WAR_SCORE_GAIN_FOR_SUNK_SHIP_MANPOWER_FACTOR` (0.004) plus ship industrial cost × `…_PRODUCTION_COST_FACTOR` (0.05). In naval battles, awarded to the owner of the ship that sank it; if killer is unrecorded, split evenly among enemy nations present. Covers surface naval combat, pursuit, carrier strikes, and land-based naval strikes / port strikes. For land-based strikes, full war score is awarded to the final lethal attacking nation based on frozen equipment / MIO value only upon first observing a physical ship transition from afloat to sunk after successful settlement, following known naval killer rules; earlier non-lethal damage does not repeatedly claim full ship score. Refits only damaging refit progress, misses, invalid damage, resubmission windows, and already sunken targets yield zero sinking score.
  - Sinking Convoys: Each convoy × `WAR_SCORE_GAIN_FOR_SUNK_CONVOY` (0.05), awarded to raider.
  - Governments-in-exile convert these war scores into legitimacy as normal. During peace conferences, the bombing ledger is wiped alongside war score.
  - Kamikaze Attacks: Land-based kamikaze strikes retain actual damage and attacking nation in deterministic order by wing, model, and ship ID. Losses of physical planes are committed first in a scratch world, then shared ship damage / first-time sinking scores are settled per entry. The actual lethal nation receives the full ship score; earlier non-lethal attacks and subsequently sunk targets do not re-claim; carrier kamikaze follows existing carrier strike paths. Complete shoot-down by AA, pure damage, no target, un-sponsored, invalid damage, and damaging only refit progress generate zero sinking score; failures do not commit aircraft losses or completion receipts.
  - Submarine Search Visibility: Mixed naval combat / convoy escort only executes existing sinking claims against actual submarines with valid independent `ShipId` search records in the current sea zone. Ship IC and manpower are frozen prior to successful sinking and awarded to the claiming nation upon successful commit; sunken, expired / wrong-zone records, non-belligerents, and zero-sink requests yield no score. Air search provides visibility only; shared air intel does not transfer sinking score to the recon nation, nor does it spawn free damage. Sunken identity and mission receipts persist via existing ledgers and do not re-fire on save replay; no new persistent fields added.
- **Land-based Naval Strike**: Already checks and attacks enemy ships in the sea zone every hour according to its mission interval (`air_combat_interval`, default 8 hours), rather than daily settlement; Section 3 of the design remains unchanged.

<a id="air-volunteers"></a>

## Air Volunteers (Engine Rule, Save v228, 2026-11-14)

At-peace nations can lend entire air wings to nations at war. During the loan period, the wing's owner is reassigned to the borrower, flying missions, fighting, and suffering losses under the borrower's name; the secondment ledger records the lender and returns the wing upon recall. Implementation in `crates/core/src/sim/air/air_volunteers.rs`.

| Item | Rule |
| --- | --- |
| Eligibility | Same as army volunteers: both nations exist, lender at peace while borrower at war, ideology and world tension meet volunteer thresholds (or permitted by country rules); wings must be lender's own, not carrier-based, and not currently loaned |
| Cap | Concurrently loaned wings `1 + air_volunteer_cap` (rounded down); total loaned aircraft cannot exceed 20% of lender's aircraft (own plus currently loaned) |
| Transfer | Wing lands at the borrower's largest held air base (lowest state ID on tie), missions cleared; named aircraft records follow the wing; total aircraft counts of both nations adjust synchronously (same handoff routine as carrier transfers) |
| Tension | Each loaned wing increases world tension by the same amount as an army volunteer division |
| Recall | Command `OperationsCommand::RecallAirVolunteers`; daily check automatically recalls wing to lender's largest air base if lender enters war, borrower enters peace, or either nation ceases to exist |
| Losses | Destroyed wings leave ledger without compensation |
| Commands | `OperationsCommand::SendAirVolunteers { owner, target, wing }`; player entry points `air_volunteers_send` / `air_volunteers_recall` |

<a id="air-role-classes"></a>

**Aircraft Role Classification (2026-10-25 User Decision)**: The engine maintains only three combat pools: Fighter, Close Air Support (CAS), and Bomber. Vanilla tactical bombers (medium airframe + `medium_bomb_bay`, etc., type `tactical_bomber`) and naval bombers are treated as CAS: stockpiles, production categories, wing types, and opening OOB statistics are aligned. Only `strategic_bomber` counts as Bomber. Vanilla tactical bombers can also execute strategic bombing; this capability is approximated via the CAS category.

Carrier Capacity Rounding and Incremental Modifiers (v200): Assembled and frozen-bonus-applied carrier / submarine hangar sizes round toward zero first, then multiply by respective integer increments. Embarkation, replenishment, and display share capacity; capacity drops retain existing physical equipment. Full vanilla fixed-point precision, role dispatch, turnaround, and search remain to be audited.

## CAS against anti-air (engine rules, 2026-11-27)

The three CAS formulas below are engine rules. Their parameters are defines read from the local data (`NMilitary` anti-air targeting and attack, `NAir` CAS reduction factor and cap, `ENEMY_AIR_SUPERIORITY_DEFENSE` / `_STEEPNESS`, `AIR_COMBAT_FINAL_DAMAGE_*`); the formulas themselves are this engine's design. The user authorised filling these gaps on 2026-10-12; on 2026-11-27 they stopped being provisional guesses or static-audit reproductions and became the rules.

<a id="cas-aa-curve"></a>

### Damage reduction from anti-air

`reduction = clamp(factor × defense × AA^1.5 / (AA^1.5 + steepness), 0, cap)`, computed in f64. With the default defines (factor 2.5, defense 0.75, steepness 625, cap 0.75) the reduction is about 3 % at AA 5, 39 % at AA 30 and reaches the 75 % cap a little above AA 55. The shape follows the developer's published comparison of the new and old curves (`0.75 × AA^1.5 / (AA^1.5 + 625)`, see the sources below); the 55 % / 75 % calibration comes from the [1.17.4 announcement](https://store.steampowered.com/news/posts/?appgroupname=Hearts+of+Iron+IV%3A+Colonel+Edition&appids=394360&enddate=1771941585&feed=steam_community_announcements). The exponent is the engine constant `CAS_AA_CURVE_EXPONENT` in `crates/data/src/defines_cas_aa.rs`. Enemy candidate division AA is averaged; waiting reserves and frontline combat width are separated; strength and organisation share the payload reduction; both CAS execution paths use this curve. The reduction does not depend on the shoot-down chance.

<a id="cas-loss-model"></a>

### Shoot-downs and the final-damage cap

| Rule | Formula |
| --- | --- |
| Anti-air shoot-downs | Expected loss per CAS window = `N × target_chance × clamp(AA × attack_amount, 0, 1) / 2` (defaults 0.07 / 0.005), rounded with a deterministic draw keyed by hour, owner, wing and model. No per-plane roll and no minimum of one loss. |
| Final-damage cap | Only for a CAS or bomber group that was completely disrupted (completion ≤ 1e-9): its already-earned losses are capped at `N × SCALE × min(1, N / PLANES)^PLANES_FACTOR × combats` (defaults 0.015 / 50 / 0.1; `PLANES = 0` means a ratio of 1). It only limits losses; disruption alone creates no kills. |

The draws are this engine's own: counter-based and keyed as above, so results do not depend on thread count or call order. One window per hour, `combats` windows per day.

AA exposure is calculated by actually assigned flight / bombing attempts; nighttime payload reductions no longer reduce the exposure of physical aircraft. Shoot-downs sync physical batches, sources, crews, wings, and national stockpiles through the existing aircraft service ledger after window support resolution. Unknown `cas_damage_reduction` retains diagnostics and prevents ground damage, but does not render dispatched planes immune to AA; zero-damage windows award no CAS completion, XP, or lend-lease rewards. Fractional exposure may lose one physical plane via rounding; caps use ceil, further constrained by actual remaining batches.

Standard named, carrier, and legacy aggregate air combat each pass their computed true completion snapshots to the final-damage cap; carrier or allied escorts are not recomputed, nor is the cap reapplied across service branches. The latest AA window receipt is stored in v173, including zero losses; window retries do not re-roll or re-deduct.

Regression tests cover the curve's shape, cap and parameters, AA thresholds, coefficients, reserves and slots, shared sources, unknown protection, physical / crew handling, retry / save-load, and the final-damage count boundaries and window mappings.

<a id="regional-air-movement-20261011"></a>

## Regional Air Superiority Consumption on Army Marching (Engine Rule)

The 2026-10-01 local archive of [Air war](https://hoi4.paradoxwikis.com/Air_war) specifies a maximum speed penalty of -30%, where division-level AA can mitigate the air superiority penalty down to one-quarter of its original value. The define `NMilitary.ENEMY_AIR_SUPERIORITY_SPEED_IMPACT=-0.3` is loaded, but marching previously evaluated any enemy country's nationwide fighter stockpile/fuel and applied a fixed 20% slowdown. Now, the `World` hourly entry point passes `zone_air_superiority` frozen within the same batch, judges hostility based on the air zone of the division's current province and actual participating proxy countries, scales the define's speed impact via `max(2 × share - 1, 0)`, and mitigates the penalty using the published diminishing-returns AA curve of actual equipped AA. 100% enemy air superiority with zero AA yields -30%, while 60% yields -6%; other air zones, allies, non-belligerents, and unassessed air superiority generate no penalty. The legacy strategic redeployment branch adds no air penalty and preserves its independent movement rules; old internal test calls lacking regional assessments no longer guess air superiority from national stockpiles. Hourly entry points utilize existing named physical configurations `TemplateCombat` without introducing new World or save fields.

First-party supporting evidence: [Public reply from Paradox developer](https://www.reddit.com/r/hoi4/comments/1r1xqrs/no_compromise_no_surrender_1174_open_beta_client/) links to the [new and old AA curves chart](https://www.desmos.com/calculator/fx47hbr5bo), where the purple line explicitly shows `0.75 × AA^1.5 / (AA^1.5 + 625)`, matching comments in installed `NMilitary`, and the red line shows `0.7 × AA / (AA + 112)`. This evidence supports the connected air superiority mitigation curve, but **cannot prove it serves as the CAS damage reduction or shoot-down formula**; the same post explicitly stated it was not yet integrated everywhere at the time, requiring differentiation across game versions. Engine rule: this AA curve is applied to speed mitigation, following the wiki's description of both air superiority penalties. The marching zone takes the division's current air zone, rounded after floating-point multiplication; the railway branch keeps its own rules. CAS uses its own [engine curve](#cas-aa-curve).

<a id="land-air-modifiers-20261011"></a>

## National, Doctrine, and Terrain Modifiers for Land Combat Air Superiority (2026-10-11, In Implementation, Uncompiled)

Installed `modifiers_l_english.yml` explicitly distinguishes between `army_bonus_air_superiority_factor` (friendly air superiority impacting enemy divisions), `enemy_army_bonus_air_superiority_factor` (enemy air superiority impacting friendly divisions), and aircraft mission efficiency `air_superiority_efficiency`. The first two previously did not enter `CountryMods`; land combat utilized only regional shares and division-level AA. National modifier parsing is now supported, freezing both values prior to hourly team batches via existing original source adapters: ideas, doctrines/rewards, leaders/advisors, dynamic variables/enable conditions, and active decisions, independent of aggregated `CountryMods` to avoid double-counting doctrines. Unknown expressions retain `None` and log bounded diagnostics without assuming known zeros; air superiority penalties for that country pair pause while other resolvable country pairs calculate normally. This is an engine handling rule for unknown values, not vanilla stochastic behavior.

The terrain loader independently reads same-name recipient modifiers, deriving province-by-province arrays: native forest -0.10, hills -0.05, mountain -0.10, urban -0.50, jungle -0.25. Frontline divisions calculate defense/breakthrough using the combat province's terrain, provider modifiers from the air superiority holder, and recipient modifiers from the physical equipment holder; volunteer proxy belligerents only determine hostility without replacing home country sources. This modifier does not alter division attack values, direct CAS damage, mission efficiency, or current marching modifiers.

Providers separately multiply air superiority penalties by `1 + bonus`, supported by archived examples in [Air war](https://hoi4.paradoxwikis.com/Air_war); the directions of both national keys can be checked against vanilla [Modifiers](https://hoi4.paradoxwikis.com/Modifiers) ([Archived page](https://cooderatom.github.io/hoi4-zh-wiki/Modifiers.html)). The semantics of terrain mitigating enemy air superiority can be found in [Terrain](https://hoi4.paradoxwikis.com/Terrain) and installation files. The current combination is `max(1 + provider, 0) × max(1 + recipient + terrain, 0)`, further multiplied by share and existing AA mitigation; **multiplying across scopes while adding recipient and terrain is a combination interpretation supported by source directions, but proof of live 1.19.3 combination and clamping order is still lacking**. Regional assessments previously saved only the dominant nation; how allied mixed air superiority blends distinct national doctrines also remains to be audited. Complete vanilla formula equivalence cannot be claimed.

Independent HQ support gaps have also been corrected: `hq_air_liaison.deployed_leader_modifiers.cas_damage_reduction=0.05` previously failed to enter target protection values. It is now incorporated via existing deployment adapters alongside national / commander CAS modifiers to add actual support from the division's assigned HQ; this requires deployment readiness, withdrawal not started, a valid commander, HQ entity alive, and the division bound to the root frontline. Hourly entry points explicitly pass batch absolute hours; existing `hourly.rs` HQ readiness / withdrawal cutoffs segment batches rather than evaluating the entire day from midnight. Unready units or those outside the root frontline do not borrow other HQs. This key is a direct protection modifier and **does not connect or prove the division-level AA damage reduction curve**. This batch follows existing HQ deployment / strength semantics; communication and damage impact on overall support and complete vanilla order remain open for comparison.

Unit-specific `air_superiority_bonus_in_combat` for commanders/HQs has native values but was not integrated in this batch; national keys must not substitute for it. The three CAS items remain UNVERIFIED.

## Aerial Presence and Strike Responsibilities (2026-10-10)

Air entry points no longer use boolean parameters to select execution phases: `refresh_air_operation_presence` completes assessment, efficiency write-back, air superiority calculation, and submission of CAS / bomber presence; `refresh_air_presence_and_resolve_strikes` executes the same refresh before handing off to internal strike resolution. Local `AirOperationStrikeInputs` conveys four sorted strike tables and air zone / state counts obtained in the same evaluation, without entering `World` or save files. The presence entry point still constructs and discards original strike tables; this splits responsibilities without skipping underlying work.

Hourly entry points maintain the execution order of expiration filtering, post-refresh strikes, reconnaissance, clearing filters, updating time windows, accidents, carrier coordination, re-refreshing presence, and finally recording hours; original payment entry points and same-hour guards remain unchanged. This is a readability improvement without speed commitments; candidate consolidation measurements can be found in One-day Performance Audit. Full suite, multi-day, DLC, or final acceptance testing was not run in this batch.

## Single-batch Reconnaissance Input (2026-10-10)

Within a single read-only call, `recon_areas` pre-builds mission support and range inputs following original named batch order followed by anonymous batches. Missing targets, empty air zones, zero-batch counts, and unsupported missions remain excluded in advance; models, missions, bases, country modifiers, or immediate equipment bonuses are not cached across calls. Provinces are processed in ascending order; reachable aircraft continue summing as u64 by physical count, weighting by original `area * capable / wing.count.max(1)` order; there is no per-batch floating-point division borrowing coverage or count=0 early returns.

`AircraftBatchReach::reaches` has only been broadened in visibility to sibling modules within `sim`, leaving the function body unchanged; no external interfaces, persistent fields, or save versions were added. Two zero-hour regressions cross-check against original per-province, per-batch algorithms with independent f64 bitwise comparison, covering mixed models, mission constraints, precise range boundaries and out-of-bounds, empty display counts with non-empty physical batches, anonymous batches, land/sea without base/coordinates, and bonus/mapping shifts between two calls. This reduces duplicate parsing without guaranteeing whole-day speedups; limited measurements for air phase split/merge candidates are documented in One-day Performance Audit.

## Air Zone Province Lookup Index (2026-10-10)

`Static.prov_air_zone` preserves original province mappings using `AirZoneMapping`, building a reverse index upon the first air zone query. Provinces within each air zone are strictly sorted in ascending province ID order; all u16 air zone keys (including NONE and keys exceeding current air zone counts) are retained; consumer filtering for valid air zones, land/sea, area, range, weather, day/night, and control continues executing in real time. Initial construction is O(P log(Z + 1)), while subsequent queries locate the target air zone and traverse its provinces in O(log(Z + 1) + Pzone); index memory footprint is O(P + Z).

Any mutable `Vec` borrow invalidates the index beforehand, including index assignment, `Vec` methods, `AsMut`, and mutable iteration; the index rebuilds on the next query. `Clone` only duplicates the mapping, starting derived indexes in a cold state; multiple read-only threads share initial construction via `OnceLock`. Replacing the entire `Vec` requires `vec.into()`, altering Rust source types for public fields. The index does not enter World persistent state, saves, or checksums; loading continues using the `Static` mapping provided by installed data without altering save versions or air zone migration rules.

Historical reference: One-day Performance Audit.

<a id="aircraft-designer-data"></a>

## Aircraft Designer

`crates/data/src/aircraft_catalog.rs` (67 airframes, 94 modules), `aircraft_design_draft.rs` (drafts), and `aircraft_design_validation.rs` (commit validation) within the same package connect to `World` via `GateContext` in `crates/core/src/sim/air/aircraft_designs.rs`, supported by CLI and GUI; Core's original public module paths are preserved through re-exports. New v138 designs add immutable mission attribute records; legacy models retain existing calculations, detailed in Forward Design Semantics.

<a id="aircraft-designer-data-遊戲內規則"></a>

### In-Game Rules

| Item | Behavior |
| --- | --- |
| Eligibility | Airframe tech (`enable_equipments`), module tech (`enable_equipment_modules`), DLCs, conditional scripts at file / definition / slot levels, module count limits are all evaluated by World; unknown outcomes are universally treated as non-committable blockers. |
| Preview | `World::aircraft_preview`: Read-only. Lists structure, each gate, IC cost, resources, air XP cost, and all blocking reasons. Missing required slots or missing cost data constitute blockers, never defaulted to 0. |
| Commit | `EconomyCommand::CreateAircraftDesign` / `EconomyCommand::DeriveAircraftDesign` re-runs full validation before deducting Air XP and registering the model; any rejection leaves state unmodified. Model names cannot be empty or duplicate existing domestic models. Derivations only charge for altered slots and actual MIO changes. |
| Production Category | New designs are determined by `add_equipment_type` of the primary weapon slot's `type_override`, checking airframe `allowed_types`. Primary guns + auxiliary bombs remain Fighter, capable of executing CAS unlocked by modules; primary bombs designate CAS. Tactical / Strategic bombers share the Bomber physical ledger. Naval bombers, scout planes, and suicide craft lack complete execution paths; carrier airframe deck launches are not wired. |
| Production | Models enter national `equipment_designs`, sharing the production interface with tank models: production lines can select them, drawing IC and resource values from the design; designs wait for technology if the airframe is not yet researched. |
| Save Format | Models are saved with full configurations (airframe, modules, stats, IC, resources). New v138 models additionally persist primary weapon category, mission permissions, per-mission stats, parent design, paid XP, and thrust / single naval weapon rule snapshots. Loading reconstructs per corresponding legacy / new rules; mismatches in config, stats, costs, categories, or records are rejected. |

<a id="aircraft-designer-data-介面"></a>

### Interface

- **CLI**: `design-slots AIRFRAME` lists slots (required, allowed categories, defaults); `design preview AIRFRAME NAME SLOT MODULE ...` displays cost, resources, and all blocking reasons; `design new AIRFRAME NAME SLOT MODULE ...` creates a model. Aircraft models do not feature upgrades.
- **GUI**: Production panel adds the "Aircraft Designer". Left side displays the airframe list (locked ones are visible but unselectable), center displays slots where clicking selects modules (tech-locked ones are visible but unselectable), right side displays IC, stats, and resources, bottom displays XP cost or blocker reasons alongside the save button. Names are editable; Ctrl+A clears. Back or Esc discards drafts.

<a id="aircraft-designer-data-尚未完成"></a>

### Incomplete

New v138 model module mission permissions, mission stats, thrust / weight, range, and parent design XP are integrated into formal creation and consumption paths; still missing are design alias expansion for `duplicate_archetypes`, naval / scout / kamikaze missions, carrier deck sorties, and per-item live evidence from vanilla. Full Goal 28 is incomplete; new closed loops in this round cannot be treated as comprehensive vanilla aircraft functionality.

<a id="air-combat"></a>

## Air Combat Settlement, Escort, and Aircraft Stats (A2b)

Air zone engagements now follow an explainable chain: Combat Eligibility → Sortie Aircraft Count (Efficiency) → Representative Aircraft Stats → Target Allocation and Escort → Simultaneous Loss Settlement → National Totals and Wing Bookkeeping. Code: `crates/core/src/sim/air/air_combat.rs` (pure settlement), `crates/core/src/sim/air/air_navy.rs::air_combat` (collection and bookkeeping), `crates/core/src/aircraft_data.rs` (aircraft stats). This replaces the A1 quantitative proxy of "enemy fighters 2% + 1".

<a id="air-combat-1-参战资格与出勤数"></a>

### 1. Combat Eligibility and Sorties

- Once daily, after `cleanup_and_recruit` (end of day, adhering to original cadence). `step_air` accumulates daytime mission effects at dawn using the same efficiency, so daytime effects and end-of-day losses use the exact same batch of sortie aircraft; losses only impact the following day.
- Participation: Same target air zone, valid `target_zone`; Fighter on AirSuperiority / Interception, CAS on CloseAirSupport, StrategicBomber on StrategicBombing / LogisticsStrike; opponent alive and `wars.at_war`. Standby (mission `None`), unassigned targets, other air zones, reserve aircraft, and peace / allies do not participate.
- **Sortie Count**: `sortie_planes = count × mission_efficiency / 100`, rounded down to integer (`air_combat::sortie_planes`; effective count in `step_air` also uses this, keeping identical values). Efficiency already factors in airport overcrowding, fuel multipliers, and region recovery (A2a), and is **not multiplied a second time** in combat. Physical `count` and national totals are not overwritten into sortie counts; low efficiency only prevents planes from sorting without making them disappear.
- An engagement requires at least one side to have fighters present (generalizing A1's "no fighters no combat" to either side); bombers do not fight bombers. Bombers and CAS return fire when intercepted.
- Both nations in the same zone must also possess a positive intersection area of reachable provinces for valid, non-zero mission batches in the current window. Completely disjoint owner-pairs settle no air combat / disruption and yield no intel, wing / donor XP, ace kills, or mastery receipts; anonymous and named paths share gates frozen prior to loss settlement. This fixes zero-contact defects without redistributing planes by area. Owner-pairs with positive intersection retain existing quantities, target weights, rounding, and input order; mixed batches of the same owner settle internally under original aggregation without claiming resolution of per-batch partial overlap or escort redistribution.

<a id="air-combat-2-属性"></a>

### 2. Stats

Read from `common/units/equipment/*.txt`: `air_attack`, `air_defence`, `air_agility`, `maximum_speed`; modules in `modules/00_plane_modules.txt` provide `add_stats` / `multiply_stats` (add then multiply: `(base + Σadd) × (1 + Σmultiply)`, submodules overriding parent modules with identical keys). Anonymous representative models and pre-v138 named models retain existing loadouts; new models apply mission stats and public excess thrust agility bonuses, with `air_range` used for coverage and `reliability` for accidents. Army `Stats` are unchanged; aircraft fields utilize independent type `AirStats`.

The game contains two sets of aircraft definitions, determined by national starting tech:
- **Fixed Models**: `fighter_equipment_N`, `CAS_equipment_N`, `strat_bomber_equipment_N`, with stats written in definitions.
- **Modular Airframes**: `small_plane_airframe_N`, `small_plane_cas_airframe_N` (`duplicate_archetypes` copied from small airframes), `large_plane_airframe_N`, where attack is supplied by modules.

**Representative Models for Anonymous Batches (Approximation)**: Named wing batches use their own model stats; sourceless anonymous batches pick a "representative model" by country/role: among candidates unlocked by `enable_equipments` in researched technologies, pick the newest by `year` (alphabetical on tie); if none, pick the oldest candidate; if the role has no models in the dataset (synthetic world), pick neutral all-1 stats. Models failing parsing (inheritance cycles) are skipped and logged in diagnostics without guessing. Modular airframes assemble according to engine rules (not player designs):
- Default modules + best **researched** module (`enable_equipment_modules` unlocked; modules without tech gates are always available) per empty slot: fighter weapon slots select highest `air_attack` among `fighter_weapon`, strategic bomber special slots select defensive turrets, and all airframes pick highest `thrust` engines; CAS bombs / rockets do not add `air_attack`, resulting in modular CAS attack of 0.
- Anonymous representative loadouts are approximations; full player submissions check module count limits, costs, and new model per-mission weight / thrust, detailed in v138 rules below.
- No upgrades (`upgrades`) or XP bonuses. Anonymous representative models advance with technology and do not reflect physical equipment sources; named batches track actual models.

Example with installed data (1936 starting tech): German fighter `small_plane_airframe_1` (attack 40, defense 9, agility 36, speed 510); French `small_plane_airframe_0` (40/7/31/480); German strategic bomber selects fixed `strat_bomber_equipment_1` (50/25/5/400), French selects `large_plane_airframe_0` (7.5/30/20/180). Germany selects modular airframes for fighters and fixed models for bombers because it researched both tech lines (observation, root cause uninvestigated, outside current scope); when both coexist, newer is chosen.

<a id="air-combat-3-公式"></a>

### 3. Formulas

Let X's sortie planes be divided into fighters (AirSuperiority + Interception), CAS, and bombers; similarly for Y.

**Target Allocation and Escort** (Target weighting for side Y taking fire):
- Escort count `E = min(⌈Y strike aircraft / ESCORT_FACTOR⌉, Y air superiority fighters)`, where strike aircraft = CAS + bombers, `ESCORT_FACTOR = 2` (interpreted by this engine as one escort fighter covering two strike aircraft). Only air superiority fighters provide escort; interception fighters do not escort (selected rule for this batch, deduced on the basis that interception defends friendly airspace and does not accompany strike planes).
- Escort cover ratio `cover = min(1, E × ESCORT_FACTOR / strike aircraft)`.
- Target weights: Free fighters `F - E`; Escorts `E + strike aircraft × cover`; CAS `CAS × (1 - cover)`; Bombers `bombers × (1 - cover)`. The sum of weights constantly equals Y's total sorties; escorts absorb fire and take risks on behalf of strike craft.
- This batch only implements domestic escort, **not allied escort**: allied fighters will not protect your bombers, nor will they take hits for them (see tests).

**Damage** (Daily damage of X's attack group a against Y's target group g):
```
share            = Y sorties / Sum of all enemy sorties faced by X      (X's firepower split by enemy scale)
cap              = min(1, COMBAT_MULTIPLANE_CAP × Y visible sorties / (X sorties × share))   (wiki: active attackers capped at 3x visible enemies)
combats          = 24 / (2 × HOURS_DELAY_AFTER_EACH_COMBAT) = 3   (round trips, 3 rounds daily)
damage           = n_a × share × cap × air_attack_a × COMBAT_DAMAGE_STATS_MULTILPIER × COMBAT_DAMAGE_SCALE × combats
                   × (w_g / Σw_Y) × (1 − agility reduction + relative speed bonus + absolute speed bonus)
agility reduction= COMBAT_BETTER_AGILITY_DAMAGE_REDUCTION × max(min(defender agility / attacker agility, BIGGEST_AGILITY_FACTOR_DIFF) − 1, 0)
relative speed   = COMBAT_BETTER_SPEED_DAMAGE_INCREASE × max(min(attacker speed / defender speed, BIGGEST_SPEED_FACTOR_DIFF) − 1, 0)
absolute speed   = TOP_SPEED_DAMAGE_BONUS_FACTOR × min(attacker speed, AIR_WING_MAX_STATS_SPEED) / 100   (only when attacker is faster)
losses (continuous)= Σ max(damage × 0.01 / air_defence_g, 0.001)   (air_plane_hp_per_defence = 100)
```
Default parameters: 0.2, 1, 3, max speed difference 3.5, speed bonus 0.65, absolute speed 0.025, max agility difference 4.0, agility damage reduction 0.45, `HOURS_DELAY_AFTER_EACH_COMBAT=4`, `ESCORT_FACTOR=2`, all sourced from `NAir`. The combination of three addition/subtraction terms, 800 km/h cap on absolute speed, 0.01 shoot-down conversion with 0.001 minimum all originate from wiki air combat articles (since v141; previously multiplied terms, estimating 60 HP per defense). When the sum is negative, it is treated as zero damage.

**Detection**: Visible enemy aircraft = enemy sorties × detection (`air_detection` engaged_fraction: probability of detecting at least once within an 8-hour combat interval × detection efficiency). Detection only restricts attacking planes via the 3x cap above, no longer scaling down damage proportionally.

**Rounding**: Continuous loss `x` for each target group is calculated as `floor(x + h)`, where `h ∈ 0, 1)` is a deterministic hash derived from (day, zone, country, group); long-term expectation equals `x`, with no remainder storage, ensuring small wings do not lose a plane every day deterministically and results remain thread-count independent. Losses do not exceed the group's sortie count.

**Simultaneous Settlement and Ordering**: All losses in an air zone are calculated from pre-combat snapshots before being deducted together; input order does not alter outcomes (verified by tests). Wings deduct losses in `air_wings` order, with each wing capped at losing its sortie count; national totals `fighters` / `cas` / `bombers` deduct synchronously, `.max(0)`; empty wings are cleaned up. Reserve aircraft do not fight or suffer deductions.

<a id="air-combat-5-未完成"></a>

### 5. Incomplete

Radar / detection, state anti-air, and aces feature execution paths described in later sections; `TOP_SPEED_DAMAGE_BONUS_FACTOR` is included in absolute speed damage terms. v165 `ESCORT_SPEED/AGILITY/ATTACK_FACTOR`, `DISRUPTION_*`, and valid allied escort are linked to actual mission completion rates, as noted at the start of this document; `AIR_COMBAT_FINAL_DAMAGE_*` remains incomplete. New named CAS / bombing missions consume corresponding mission attributes, while legacy anonymous effects retain quantitative proxies; damage ratios and per-item comparisons to vanilla remain unverified engine approximations.

**A6 Define Audit** (`NAir` in installed `common/defines/00_defines.lua`):

| Parameter | Vanilla Value | Current Wiring and Boundaries |
| --- | --- | --- |
| `ACCIDENT_CHANCE_BASE`, `ACCIDENT_CHANCE_BALANCE_MULT`, `ACCIDENT_CHANCE_RELIABILITY_MULT`, `ACCIDENT_EFFECT_MULT`, `ACCIDENT_CHANCE_CARRIER_MULT` | 0.1, 0.10, 2.0, 0.007, 1.5 | Read by land and carrier flight accidents; sampling in daily settlement or carrier cycles remains an estimate. The original's note on BASE gives it as a percentage on a 0-100 scale; current code interprets 0.1 directly as probability; this unit ambiguity requires live verification before adjusting frequency |
| `AIR_WING_XP_TRAINING_MISSION_ACCIDENT_FACTOR` | 0.2 | Additional accident multiplier for air training missions; `TRAINING_ACCIDENT_*` belongs to `NNavy` naval training |
| `ESCORT_FACTOR`, `ESCORT_SPEED_FACTOR`, `ESCORT_AGILITY_FACTOR`, `ESCORT_ATTACK_FACTOR` | 2.0, 1.0, 1.0, 1.0 | First item used for escort coverage in domestic conventional air combat and allied transport escort; latter three are loaded, but lack closed-source stat combination formulas, avoiding pretending to be exact bonuses |
| `TOP_SPEED_DAMAGE_BONUS_FACTOR`, `AIR_WING_MAX_STATS_SPEED` | 0.025, 800 | Air-to-air absolute speed damage terms and relative speed terms are computed separately; the speed cap for absolute terms is read from vanilla defines, with non-default values verified by fixed points |
| `DISRUPTION_FACTOR`, `DISRUPTION_FACTOR_CARRIER`, `DISRUPTION_SPEED/AGILITY/ATTACK/DETECTION_FACTOR`, `DISRUPTION_DEFENCE_DEFENCE/SPEED/ATTACK_FACTOR` | 4.0, 6.0, 1.0 / 0.0 / 0.0 / 1.0, 0.5 / 1.0 / 0.5 | v165 normal / carrier / transport physical batch mission disruption; protection only reduces disruption, while permanent losses remain independent |
| `AIR_COMBAT_FINAL_DAMAGE_SCALE`, `AIR_COMBAT_FINAL_DAMAGE_PLANES`, `AIR_COMBAT_FINAL_DAMAGE_PLANES_FACTOR` | 0.015, 50, 0.1 | Loaded and connected to [provisional guess model; uses fully disrupted CAS / bomber groups as proxy, capping existing hit losses rather than capping losses across all aircraft. Independent vanilla aircraft states and combination formulas remain UNVERIFIED |

Values in the table are content data. How the engine combines them is an engine rule; per-aircraft static fire and escort hit distribution are not modelled.

<a id="air-combat-6-存档"></a>

### 6. Save Format

No new save fields or versions added. Aircraft data resides in read-only `EquipmentData.aircraft` (constructed with game data, not saved). National totals and wings output from combat settlement are already persistent fields.

<a id="air-efficiency"></a>

## Air Mission Efficiency and Region Reassignment Recovery (A2a)

<a id="air-efficiency-已核对的原版事实commondefines00_definesluandefinesnair"></a>

### Verified Vanilla Facts (`common/defines/00_defines.lua`, `NDefines.NAir`)

| Key | Value | Engine Usage |
| --- | --- | --- |
| `EFFICIENCY_REGION_CHANGE_PENALTY_FACTOR` | 0.9 | Proportion of efficiency lost upon changing region, starting at `1 - 0.9 = 10%` on change day |
| `EFFICIENCY_REGION_CHANGE_DAILY_GAIN_DEFAULT` | 1 | Daily recovery amount for unlisted types; also acts as fallback for Fighter / CAS / StrategicBomber |
| `…_GAIN_FIGHTER` / `…_GAIN_CAS` | 0.888 | Fighter, CAS |
| `…_GAIN_STRATEGIC_BOMBER` | 0.072 | StrategicBomber |
| `MISSION_EFFICIENCY_MULT_AT_LACK_OF_FUEL` | 0.25 | Fuel deficit multiplier (loaded previously, unchanged) |

`EFFICIENCY_REGION_CHANGE_BASE` read by legacy code **does not exist** in vanilla files, having remained locked at a hardcoded 0.5 default; it has now been switched to real keys. Tactical bombers, naval bombers, and maritime patrol aircraft recovery keys lack corresponding types in this engine and are not read.

<a id="air-efficiency-公式"></a>

### Formulas

```
region     = clamp(1 - penalty + gain_type * days_in_zone, 1 - penalty, 1)
efficiency % = round(airport overcrowding factor * fuel factor * region * 100), bounded in 5..100
```

Airport overcrowding, fuel multiplier, and the 5% minimum follow existing logic without changes. Fighter / CAS recover in just over one day (Day 0: 10%, Day 1: 99%, Day 2: 100%); Strategic Bombers require ~13 days (Day 0: 10%, Day 5: 46%, Day 12: 96%, Day 13: 100%). The old formula was `1 - 0.5 * 0.9^days` shared across all types, with unsourced constants.

<a id="air-efficiency-单位与近似推断需要原版运行对照"></a>

### Units and Approximations (Inferred, requires vanilla live comparison)

- The define is a per-day recovery amount that the original spreads over hourly steps. **Treating the value as a 0..1 daily recovery fraction** is inferred: if 0.072 were interpreted as percentage points, bombers would take over a thousand days to recover, which is absurd; 0.888 taking about one day for fighters is reasonable. Interpretations using ×24 or 0..100 were rejected.
- Recovery is linear, so taking daily steps in the engine matches hourly accumulation at day boundaries; intra-day averages and comment-specified 0.024 precision steps are not modeled.
- The engine reads `days_in_zone` at the start of `step_air` (Day 0 after changing region is 10%), then increments by one day.

<a id="air-efficiency-计时语义days_in_zone无新字段"></a>

### Timing Semantics (`days_in_zone`, no new fields)

| Operation | Behavior | Rationale |
| --- | --- | --- |
| Mission order points to **different** target air zone | Reset to 0 | Zone change, existing behavior |
| Repeated order to same zone, changing mission in same zone, no zone given | Retain | Duplicate commands should not reset progress |
| Rejected order (out of range, foreign wing) | Unchanged | Existing early return |
| Standby (mission `None` or no target zone) | Timer frozen, neither accumulates nor resets | Inferred: not flying in zone pauses recovery; resuming in same zone continues from prior progress |
| Re-enabled to new zone | Reset to 0 | Zone change |
| Rebase to **different** air base | Reset to 0 | Existing behavior preserved; inferred |
| Rebase to same air base | Unchanged | Previously erroneously reset to 0 |
| Invalid base | Rejected, unchanged | Existing early return |
| Aircraft count is 0 | Efficiency 0, no recovery | Empty wings will be pruned |

"Standby freezes, re-issuing to same base does not reset, rebasing resets" represents the approximation chosen for this batch, not confirmed vanilla rules.

<a id="air-efficiency-旧存档"></a>

### Legacy Saves

In legacy saves, `days_in_zone` defaulted to 90 (prior to v31) or the saved value; new `new_wing` and opening wings are also set to 90. 90 days exceeds the slowest aircraft recovery window (13 days), so existing fields **suffice** to express new rules without migration, new fields, or new save versions. Save/load during recovery is verified by tests.

<a id="air-efficiency-未完成"></a>

### Incomplete

Radar, vanilla 0.024 efficiency step, additional aircraft types, and complete intra-day averages remain un-replicated. The 5..100 boundary of readiness is merely the readiness stage; coverage/weather can still reduce actual effective sorties to 0. Escort, per-model stats, damage, and limited weather have subsequent implementations.

<a id="air-coverage-night"></a>

## Air Range Coverage, Weather, and Night Operations

This path is based on `e8563fbfcd06237b02c774d9bcccaf7da1ec7201`. Existing mission efficiency accounts for base crowding, fuel deficits, and region reassignment recovery; this round adds range area coverage, weather, and day/night effects, while fixing a land combat bypass where missing CAS fell back to national stockpiles. No new persistent fields added, and save version remains at base v117; reviewable separately from other upgrade paths.

<a id="air-coverage-night-共用評估與有效性"></a>

### Shared Assessment and Effectiveness

`World::air_mission_assessment` is a read-only derived assessment. `step_air` evaluates all wings before incrementing recovery days, writing efficiency into existing `AirWing::mission_efficiency`; air combat (anonymous and named models), CAS, air superiority, bombing, and logistics strikes all use these sorties on that day. The GUI list of selected wings and CLI `air` display the current preview: coverage, weather, night ratio, average night effect, efficiency, sorties, and blocking reasons. CLI retains cached efficiency from the previous daily step while explicitly marking current previews, since recovery, fuel, or bases may have shifted.

Wings with zero aircraft, on standby, without targets, with wrong mission types, unavailable bases, invalid air zones, or zero range coverage do not sortie. Human and AI commands share `air_mission_order_error`; re-assigning existing targets also verifies range, preventing bypasses using old orders. Rejected orders leave state unchanged. Duplicate valid orders do not reset days; changing missions in the same zone retains recovery; rebasing to a different base resets recovery. Canceling immediately halts sorties; if an old target becomes unreachable after rebasing, visible assignments remain but efficiency drops to zero, recovering once returned to a valid base.

<a id="air-coverage-night-航程與目標"></a>

### Range and Targets

Existing static role helpers continue using Fighter/CAS 700 km and StrategicBomber 1000 km as anonymous base approximations; named aircraft range, carrier starting points, and recon planes possess subsequent actual stat paths. v159 transport planes no longer borrow this fixed distance: existing anonymous transport stockpiles use `air_range` of researched representative models; actual models lacking attributes do not borrow fixed distances from other roles. Coverage equals `pixel_count` area of reachable provinces in the zone divided by total zone area; provinces are determined by center coordinates, wrapping horizontally, with circle boundaries included in range. This samples province centers rather than exact polygon intersections of vanilla regions. Zero-area or invalid indices are not considered reachable.

`readiness = clamp(base × fuel × region_recovery, 0.05, 1)`; `efficiency = round(readiness × max(coverage, AIR_COVERAGE_FLOOR) × weather × 100)`; sorties round down to integer. The floor is described in [Coverage floor](#air-coverage-floor). The existing 5% floor on readiness efficiency is preserved, but coverage and weather can reduce sorties to zero; zero coverage will not be saved by the minimum threshold.

CAS only supports combat provinces reachable by wings on that mission; it does not draw from national CAS stockpiles. Hourly combat views only add immutable `air_wings` references, never writing wings during unit execution. Fuel and regional weather are applied to sorties and not multiplied again in CAS. Enemy fighter suppression only counts effective sorties reaching this province; existing fort modifiers remain intact.

Bombing and logistics strikes only target enemy states where at least one valid wing on that mission can reach the capital, counting only sorties capable of reaching that capital. State-level factory/railway damage remains state-level proxies; distance to every building or track segment within the state is not yet modeled. Paradrop and transport plane losses have not been expanded. Fuel consumption modeling via national stockpile proxies remains an existing approximation.

<a id="air-coverage-floor"></a>

### Coverage floor

Own design (2026-12), not a vanilla value. Coverage is the share of the zone's area inside the wing's range, but a wing only needs to reach its objective, not the whole zone: in a Historical long run to day 1,461 most wings that flew a mission had coverage between 0.02 and 0.6, which cut British sorties to about 13% of the planes and French to 5%. A wing that reaches any part of its zone now counts `AIR_COVERAGE_FLOOR = 0.5` as its coverage when efficiency is computed; a wing that reaches none of it is still blocked (`OutOfRange`). The reported `coverage` is unchanged. Applies to every country and to the player's wings alike.

Measured on the same Historical run (day 1,461, mean efficiency of wings on a mission): Britain 0.13 to 0.40, Japan 0.23 to 0.51, the Soviet Union 0.10 to 0.14, France 0.05 to 0.10. Germany read 0.28 and then 0.09, but its wings were reassigned to new zones every few days in both runs (average days in zone 1 at day 1,100 in the older run too), so the day-1,461 reading depends on where the reassignment cycle happened to be. Plane totals changed by under 1% and combat losses stayed in the tens over 1,400 days: the floor raises sorties but does not by itself create air combat.

<a id="air-allied-bases"></a>

### Allied airfields (own design, 2026-12)

A wing could only be based at an airfield its own country holds (or, for a government in exile, its host holds), so a country with no airfield near an allied front, such as Canada or Australia, kept its wings idle. A country not in exile also flies from the airfields of an ally at war with one of its own enemies: the two countries must be allies (same faction) and the airfield's holder must be at war with an enemy of the owner. The rule is the one hook `flies_from_host`, so rebasing, the airfield's fuel buffer, crowding (planes of every owner count against the base's 200 per level) and supply all follow it. When the alliance or the common war ends, the wing's base is no longer valid and it must be rebased; the AI does so itself ([rule](ai.md#air-refuge-base)).

The player's map orders (rebase a wing, deploy from the reserve) use the same check as the commands. The rebase prompt counts the usable airfields, own and allied, and a click on a state without one says what an allied airfield needs. The JSON `air` query lists the same bases.

<a id="air-loss-factor"></a>
<a id="air-attack-factor"></a>

### Attack factor (air losses)

Own design (2026-12), not a vanilla value. Every aircraft's `air_attack` stat is multiplied by `AIR_ATTACK_FACTOR = 100` where the aircraft stats are built (`crates/data/src/defines.rs`: the combined stats of `aircraft_data.rs`, the design totals of `aircraft_semantics.rs` and the preview of `aircraft_catalog_preview.rs`), so the anonymous and the named-model settlement, the designer and the stat tables all see the stronger planes. `NAir.COMBAT_DAMAGE_SCALE` stays at the game's value. Air-combat damage is proportional to the attack stat, so combat shoots down a hundred times as many planes as the game's numbers do; carrier battles read the same stat and gain too. Test worlds that build their own stats or `Defines` are not multiplied. Stats are frozen in saved aircraft designs, so the change bumped the save version (v234).

Why: in a Historical run to day 1,461 the world lost under 100 planes to combat in 1,400 days and about 12 in a 30-day sample of 14,678 planes on a mission (0.08% a month, `docs/air.md#air-coverage-floor` for the sortie side). Engagements are small (tens of sortie planes after efficiency), and the formula costs `damage x 0.2 / (defence x 100)` planes per window, so a 1,000-plane fight lost only 0.36% a day. At 100 a 1,000-plane fight loses about 36% a day, and a Historical run to day 1,461 ends with about 5% fewer planes than without the strike stats' change (33,024 against 34,725; German 3,206 against 3,445, British 2,194 against 2,368) and no side wiped out. The 100 was set on the owner's request; lower it first if a side collapses.

<a id="air-influence-factor"></a>

### Influence factor

Own design (2026-12). `NMilitary.ENEMY_AIR_SUPERIORITY_IMPACT` (-0.35, the defence penalty of divisions under enemy air superiority) and `ENEMY_AIR_SUPERIORITY_SPEED_IMPACT` (-0.3, the march speed penalty) are multiplied by `AIR_INFLUENCE_FACTOR = 1.5` when read (`crates/data/src/defines.rs`), giving -0.525 and -0.45 at full superiority with no anti-air. Anti-air mitigation and the 2 x share - 1 scaling are unchanged.

Measured at day 1,461 of a Historical run: only 6 of 304 air regions held divisions of two warring sides, and 10 of 3,145 divisions stood under enemy superiority, so most of the weakness of air influence lies in how few ground fronts exist rather than in the penalty itself. This factor makes each contested front matter more; it does not create new ones.

<a id="air-strike-factor"></a>

### Strike factor

Own design (2026-12). Damage that air strikes deal to ground and sea targets is raised by multiplying the stats of the planes with `AIR_STRIKE_STAT_FACTOR = 10`, where the aircraft stats are built, like the attack factor above: `air_ground_attack` (close air support and logistics strikes on trucks and trains), `air_bombing` (strategic bombing) and `naval_strike_attack` (naval and port strikes). The cap on the bombing stat, `AIR_WING_MAX_STATS_BOMBING`, is multiplied by the same factor when read, so the stat is not clamped back. Anti-air reduction, targeting, hit chances and the caps that bound one strike are unchanged, so the factor scales what a strike that connects does and not how often it connects. The vanilla damage defines are not multiplied. Test worlds that build their own stats or `Defines` are not multiplied.

<a id="air-coverage-night-天候與日夜近似"></a>

### Weather and Day/Night Approximations

From `common/modifiers/*.txt`, alphabetical order reads `weather_rain_heavy.air_mission_efficiency`, `weather_blizzard.air_mission_efficiency`, `night.air_attack_factor`, and `night.air_bombing_targetting`. Installed data values are -0.3, -0.3, -0.5, and -0.5 respectively; coefficients are added to 1 and clamped to 0–1. `NAir.CAS_NIGHT_ATTACK_FACTOR` is 0.1. Synthetic worlds use the same defaults; missing data retains defaults, while unparseable values fail.

Existing province weather uses a seasonal/terrain model lacking regional precipitation intensity: MonsoonRain maps to heavy rain, DeepSnow to blizzard; Mud and DesertHeat do not impersonate rain or sandstorms and do not apply additional air efficiency reductions. Weather coefficients of reachable provinces are averaged by area and applied. Complete vanilla formulas for weather probabilities, visibility, accidents, and bombing targeting have not been reproduced.

Local daytime runs from 06:00 (inclusive) to 18:00 (exclusive), shifted by integer time zones based on longitude; modulo across midnight. Each target province computes 24 hours individually with fixed 12-hour nights. Seasons, latitude, midnight sun, polar night, or precise sunrise/sunset are not replicated; map x=0 is an approximate time zone reference without claiming alignment with vanilla GMT.

Daily air combat damage multiplies 24-hour average night attack (default 75%), identical across anonymous and named batches. Bombing/logistics effective volume multiplies average bombing targeting (default 75%), serving as a sortie quantity proxy. CAS preserves hourly effects: 100% daytime, 10% nighttime; preview displays 55% daily average. Aerial supply does not apply combat night damage factors. Day/night does not deduct mission efficiency or physical aircraft counts a second time.

Provinces, wings, and files accumulate in deterministic order, avoiding HashMap floating-point summations; nighttime determinations contain no randomness. Saves continue storing cached efficiency, missions, bases, and recovery days, with derived assessments reconstructed from identical static data.

<a id="air-state-defense"></a>

## State Anti-Air, Radar, and Air Detection

Item 30 connects state anti-air and radar with existing air combat; the combinations below are engine rules driven by the content's coefficients; the following items are incomplete.

In `common/buildings/00_buildings.txt`, `anti_air_building` costs 2500, has `air_defence=1`, and a state cap of 5; `radar_station` costs 3375 with a state cap of 6. Opening setups read `anti_air_building` / `radar_station` from state history. Construction adds backend types AntiAir/Radar, reusing construction queues and control checks without consuming shared factory slots; demilitarized zones cannot build AA. Tech gates `enable_building={building=... level=...}` are preserved; initial limits start at 0 when tech gates exist, with researched tech taking highest unlocked levels up to source building caps. Captured / history levels do not vanish if the builder lacks technology. This batch introduces no GUI workflows or AI construction candidates.

Radar circles use vanilla `NBuildings.RADAR_RANGE_BASE=20`, `MIN=20`, `MAX=200`; comments explicitly specify map pixels, state center to province center, and **1–15 level interpolation**. The formula is `20 + 20 + (200 - 20) × (level - 1) / 14`, giving 40 pixels at level 1 and 220 at level 15; source buildings generally cap at level 6. State centers are weighted by province centers / pixel areas, unwrapping longitude across map seams; circles take unions without double-counting province coverage. Vanilla exact state center placement remains unacquired. Active stations held by self or allies provide detection, transferring to the occupying nation upon capture; intelligence is not maintained via permanent state ownership.

Daily air detection reads friendly control proportion of zone area, allied radar coverage, and valid flying search vs non-search aircraft. Vanilla chance coefficients are occupation 0.10, radar 0.5, aircraft 0.8 per 3000 planes, night -0.2, with non-search mission counts multiplied by `1 + NO_SEARCH_MISSION_DETECT_FACTOR` (default 0.5). Efficiency reads `DETECT_EFFICIENCY_BASE=0.1`, radar 0.7, random factor 0.1; random draws are deterministic across date / nation / zone, invariant across save reloads and thread counts. Heavy rain and blizzard follow mission weather mappings, reading static modifiers `weather_rain_heavy.air_detection=-0.2` and `weather_blizzard.air_detection=-0.3`, plus national `air_detection`. Day/night remains a fixed 12-hour darkness approximation, averaging clamped 0–1 day and night chances to prevent negative night values from wiping small daytime patrols. `chance × efficiency` serves as daily expected engagement ratio, applied to attack firepower across anonymous and named batches; physical aircraft, escort allocation, and loss caps are not scaled down again. This daily probability integration, weather modifier structure, allied search sharing, and deterministic draws are engine approximations; vanilla round-by-round search and detected wing counts remain unverified.

Each level of state AA reduces enemy air superiority in that zone by `NBuildings.ANTI_AIR_SUPERIORITY_MULT=5`; it does not manufacture friendly aircraft. Bombing damage volume multiplies `clamp(1 + AA strength × NAir.AA_INDUSTRY_AIR_DAMAGE_FACTOR, 0, 1)`, where source default is -0.12 (level 5 reduces by 60%). Static strength reads actual levels, source `air_defence`, and controller `static_anti_air_damage_factor`; hits also read `static_anti_air_hit_chance_factor`, with tech and ideas aggregating along national modifiers.

When strategic/logistics bombing reaches the selected state, static fire inflicts losses on physical sortie batches, synchronously deducted from wings, national bomber totals, and aircraft model ledgers, preserving reserves. Expected losses currently use `AA strength × ANTI_AIR_PLANE_DAMAGE_CHANCE(0.1) × ANTI_AIR_PLANE_DAMAGE_FACTOR(0.8) ÷ batch air_defence × sorties`, sampling fractional planes deterministically by wing / date / state / model and capped at actual sorties. Named batches are not averaged into representative models; complete batch failure will not cause partial plane deductions. This is an **estimated formula** supported by vanilla published coefficients, not a verified vanilla live hit/damage mechanism; flak-induced ace events are not wired and cannot borrow accident or fighter-kill on-actions.

v137 persists fixed-length level vectors for state AA and radar, rejecting invalid lengths and levels exceeding source caps. Zero-tables do not alter checksums, while non-zero tables are included in state order. The short specialized prefix `air_defense` covers tech and source caps, DMZs, control / allies, weather, actual deducted batches, search firepower / escort return fire, v137 / v136 / corrupted data, threads, and save continuity; vanilla data test cases are independently gated, not treating skips as acceptance evidence.

**Item 30 Incomplete**: Full closed loop of training missions and their XP / extra accidents; CAS enemy combat width limits and full strength / org air damage; strategic bombing building IC / HP damage budgets and complete target selection. CAS reads named `ground_attack`, and v151 bombing / logistics strikes read actual payloads, but discrete building thresholds and some anonymous proxies remain, see Current Payload Rules. Detection, static fire / escort damage, training accident frequency, and complete weather formulas still lack vanilla live evidence. v152 incorporates local training, wing XP / caps, and actual fuel consumption, with boundaries and pending rules detailed in Training; unified validation has not yet been executed.

<a id="transport-planes"></a>

## Transport Aircraft Basics

<a id="transport-planes-原版依据"></a>

### Vanilla Basis

- `common/units/equipment/quad_engine_airframe.txt`: `transport_plane_equipment` (type `air_transport`, `allow_mission_type = { paradrop air_supply }`), `build_cost_ic = 38`, aluminium 3, rubber 2, manpower 80, fuel consumption 1.0; `transport_plane_equipment_1/2/3` range 1000/1300/1800, speed 400/450/480, agility 10, defense 20 (`year` 1933/1940/1948).
- `history/units/*_air_*.txt`: `transport_plane_equipment_1 = { owner = "GER" amount = 80 }` (Germany starts with 80 planes; other nations per respective files).
- `NAir.EFFICIENCY_REGION_CHANGE_DAILY_GAIN_*` has no transport-specific key, falling back to `…_DEFAULT` (A2a).

<a id="transport-planes-实现"></a>

### Implementation

- **Equipment Type**: `EquipmentType::Transport = 9`, id `transport_plane` (aliases `transport`, `transport_plane_equipment[_N]`), cost 38 IC, resources from `transport_plane_equipment` archetype (aluminium 3, rubber 2); does not occupy division equipment stockpile slots; production lines via `produce transport N` / `add_equipment` scripts; GUI production panel air category adds transports.
- **National Stockpile**: `World::transports` (same pattern as `fighters` / `cas` / `bombers`). Opening takes air OOB file sums of `transport_plane_equipment*` (`OobData::transports`), defaulting to 0 for data lacking OOBs (synthetic worlds); completed production adds to stockpile.
- **Air Wings**: `AirWingType::Transport` (save code 3), default mission `None` (standby), can `air deploy STATE transport N`, rebase (own air bases), disband (aircraft return to reserve stockpile), replenished daily from reserves to wing size; occupies airfield capacity; opening distributes stockpile to airfields by wing size. v159 anonymous delivery range reads researched representative transport models: `transport_plane_equipment_1/2/3` are 1000 / 1300 / 1800 km, speed 400 / 450 / 480 km/h. v163 named transports enter `AircraftServiceLedger`, where existing player `AssignAircraftModels` command and CLI/GUI model selection can distribute physical batches; production, named entry, civil war transfer, and accidents share the ledger. Named batches use their own frozen stats, while anonymous legacy stockpiles vary with representative models without inventing identities. National `air_range_factor` scales both ranges. Missing ranges in actual catalogs reject sorties; only synthetic fixtures lacking equipment catalogs retain 1000 km / 400 km/h baselines.
- **Transport Interception**: Does not enter standard fighter / CAS / bomber engagement buckets; actual air supply and paradrop flights are separately intercepted by hostile fighters, deducting from wing and national stockpiles without firing back. Standby, reserve planes, and aircraft not undertaking that transport flight are not deducted.
- **Scripting**: `add_equipment = { type = transport_plane_equipment_N amount = N }` and `has_equipment = { type = transport amount = N }`.
- **CLI**: `equipment` adds a line for aircraft and train stockpiles (fighters / CAS / bombers / transports); `air` reserve line adds transports; `air deploy … transport`; `produce transport N`.
- **Save v78**: Stockpiles append after old payload (one i32 per nation); wing type code 3 and equipment type code 9 are valid only from v78 onwards. Legacy formats (v73–v77) remain readable, loading without transports; writing worlds with transports or transport wings to legacy formats is rejected. Fixed fixture: header 78, old payload unchanged, ending with empty deficit vectors plus all-zero transport stockpile.

<a id="transport-planes-近似与未完成"></a>

### Approximations and Incomplete

- Missions connected by C3/C4: paradrop eligibility and minimum capacity detailed in paradrop section, air supply efficiency and fuel consumption in air supply section; C5 adds route air superiority and plan retries.
- Standby wing region recovery timers freeze per A2a rules, so the 10% efficiency after rebasing will not recover until a mission is assigned.
- v163 named transport wings filter each model by actual target province; short-range batches cannot borrow long-range batch coverage or absorb their losses. Paradrop plans estimate flight time using the slowest batch reaching the drop point. Multi-destination air supply routes still use existing union approximations; anonymous legacy planes continue reading researched representative stats without assigned guessed models.
- Air supply and paradrop flights deduct fuel based on transport fuel consumption and mission defines; AI transport production and usage remain constrained.
- Legacy saves do not retroactively grant starting transports.

<a id="transport-interception"></a>

## Transport Interception and Transport Losses

Item 19 connects actual transport missions in `crates/core/src/sim/land/transport_planes.rs`. Air supply settles prior to daily supply distribution; paradrops settle prior to moving divisions and setting landing organization, where pure previews do not fly or deduct planes. Flight routes follow existing horizontal wrapping straight-line approximations, traversing all intersecting provinces and air zones; enemies must be alive, at war, executing air superiority / interception missions, possessing legal airfields, actual sorties, and capable of covering a province along the flight path. Neutral nations, allies, standby aircraft, invalid missions/bases, and fighters not covering the route do not intercept.

v163 transports and fighters read model defense, agility, and speed based on actual sortie batches; anonymous transports continue using researched representative models, preserving un-identified legacy stockpiles. Actual air supply recipient provinces / paradrop drop points filter out batches unable to reach or lacking mission eligibility, with total sortie budgets allocated via largest remainder method by flyable counts. Employs existing air combat damage coefficients, speed and agility formulas, aircraft defense HP calibrations, and fixed day/night effects; vanilla `NAir.INTERCEPTION_DISTANCE_SCALE=50` pixels linearly scales route contact distance, and `INTERCEPTION_DAMAGE_SCALE=0.3` constrains damage intensity. v165 disruption is independent of damage, calculated per public formulas at the start of this page.

**Route Contact, Risk Sharing, and AA Combinations are Engine Approximations, Not Live Audited Against Vanilla**: Each air zone segment uses contact multiplier `min(1, total route pixel distance / air zone count / distance_scale)`, with enemy firepower shared among the current transport flight and valid allied sortie targets, capped by a single multiplane cap across the entire flight. Batch damage divided by transport model defense and existing HP calibrations yields expected losses, with integer portions plus date / wing ID / model deterministic sampling, capped at actual sorties. Air superiority escorts only reduce disruption after deducting true model stat contributions; disruption uses an independent square-root completion formula, no longer proxying with expected shoot-downs. Drop point state AA settles batch-by-batch based on post-interception survivors and batch defense, with each plane counted toward losses at most once. True closed-source aircraft-by-aircraft hits and complete flight state machines remain un-replicated.

Planes are deducted only once: all air supply flights use the same pre-loss snapshot, submitting results sorted by wing ID, validating named/anonymous batch losses before updating model ledgers, wing counts, `transports`, fuel, and daily flight caches simultaneously, with reserve amounts preserved. Standard end-of-day air combat no longer deducts transports. Each wing saves transport results once daily (sorties, survivors, ppm disruption); duplicate supply calculations and save reloads will not re-shoot down the same flight; wings having flown supply flights cannot paradrop again that day even if switched back to standby. Effective air supply volume is `surviving sorties × (1 - disrupted ratio)`, with mission efficiency applied only once to takeoff counts.

Item 18 air lend-lease experience is awarded once in accepted fighter / CAS / bomber combat based on actual pre-loss sortie aircraft and aid donor share; no enemy planes, peace, standby, invalid flights, or rejected model groups yield no rewards. Named and anonymous paths settle rewards uniformly, with destroyed wings counted per actual sorties. Current air combat lacks national air experience baselines, borrowing the product of vanilla `NAir.FIELD_EXPERIENCE_SCALE=0.0004`, `FIELD_EXPERIENCE_FACTOR=0.7`, and `LEND_LEASED_EQUIPMENT_EXPERIENCE_GAIN=0.5` to estimate daily yield per plane; 100 planes entirely donated yield ~0.014 XP, with fractions preserved for future battles. Round-by-round combat XP baselines are not live verified. Standalone transport interception does not award donor air XP, and transports do not enter this reward path.

v136 appends `transport_sorties` in the transport save section. Loading validates sorted unique date / wing ID, owner, non-zero sorties, survivors not exceeding sorties, and disruption ranges; empty tables do not alter checksums. Records are cleared daily by transport settlement, and country reconstruction clears records for that nation.

v163 reuses original `aircraft_service` save section and checksum: `ServiceRole::Transport` adds new code 4, leaving old codes 0–3 unchanged; no new `TransportSortie` fields.

Short specialized tests cover enemy and transport mission eligibility, aircraft and reserve conservation, supply drops from disrupted surviving planes, no duplicate losses on the same day, escorts, low sortie rates, wing order determinism, pre-landing paradrop failure / disrupted cargo damage, and v136 save continuity / rejection / corrupted data. Real data test cases verify the defines above, transport stats, and actually deduct transports between vanilla maps, tech, and valid bilateral airfields; short tests amplify damage to hit, not proving default loss frequencies match vanilla.

<a id="air-supply"></a>

## Aerial Supply

<a id="air-supply-原版依据"></a>

### Vanilla Basis

- `quad_engine_airframe.txt`: `transport_plane_equipment` has `allow_mission_type = { paradrop air_supply }`.
- `common/defines/00_defines.lua`: `NCountry.AIR_SUPPLY_CONVERSION_SCALE = 0.01` (aircraft to air supply conversion), `AIR_SUPPLY_DROP_EXPIRATION_HOURS = 168`, `NAir.MIN_PLANE_COUNT_AIR_SUPPLY = 1`, `MISSION_FUEL_COSTS` air supply 1.0, `MISSION_COMMAND_POWER_COSTS` air supply 0.05 (per plane).
- Medal files reference `max_air_supply_to_region`, indicating target units are strategic (air) regions.

<a id="air-supply-实现"></a>

### Implementation

- **Missions**: `AirMission::AirSupply` (CLI: `air mission WING supply ZONE`; GUI transport wing mission list adds "Air Supply"). Only transport wings can fly air supply, and transport wings can only fly air supply or stop; other command combinations are invalid. Paradrop requires wings to be on standby, so wings flying air supply cannot be used for paradrops.
- **Named Model Admission**: Missions must map to primitive `air_supply` capability keys, then check `allow_mission_type` of assigned physical models. Initialized transports possess named profiles; missing this mapping must not judge them unsupported, nor can named assignments be cleared, foreign models borrowed, or anonymous wings reverted to bypass checks. Regressions trace from initialized physical equipment, mission commands, and command power to sorties, payloads, fuel, and daily deduplication after current save/load cycles.
- **Delivery Volume**: Without interception, each wing delivers `actual sorties × 0.01` supply points daily (stored in hundredths in the engine; 80 planes at full efficiency = 80). Sorties first consume real-time regional coverage, weather, national weather modifiers, airport crowding, and region recovery; manual / cached efficiency can only further reduce initial sorties; upon interception, saved surviving sorties deduct disrupted proportions, avoiding double-multiplying weather on the same flight. Fuel shortages constrain actual takeoff counts; recipient provinces must reside in the mission zone, within physical model range, and controlled by self or allies. If actual airport provinces are lost, or transport wings are occupied by paradrops/raids, flights cannot occur; state capital control does not equal airport control.
- **Priority and Allies**: Sorted by `province unmet deficit ÷ recipient divisions × SUPPLY_PRIO_FACTOR` (100), filling deficits from high to low; ties broken by province ID, wings by ID. Divisions of self, faction members, overlord, puppets, and fellow subjects can receive supply; losing allied status stops supply from the provider. This ordering is an engine approximation supported by published priority coefficients; whether vanilla considers distance or other weightings lacks live evidence.
- **168-Hour Duration**: Actual payloads are recorded in drop provinces, storing source wing, provider nation, drop hour, expiration hour, and supply volume. Dropped payloads do not move with divisions, nor do they vanish if the source wing halts, disbands, or is shot down; recalculations on the same day do not create second batches. Unused payloads remain in preferred provinces, supporting newly arriving divisions during their validity; expiring when `hour >= expires_hour`. Current transport phases drop at day boundaries, and vanilla 168h expirations also fall on day boundaries, accurately handled by supply recalculations.
- **Command Power**: Creating an air supply mission deducts full wing aircraft multiplied by vanilla mission array index 10 value 0.05 (per plane); insufficient power invalidates the command. Repeated commands or recalculations for the same active mission do not re-deduct points; restarting after stopping constitutes a new mission; implemented per the define's "mission creation cost" comment; live operational semantics of ongoing retention / release remain unverified.
- **Fuel**: Actual takeoffs multiply researched representative transport model `fuel_consumption` (vanilla 1) × immediate equipment bonuses × national `max(0, 1 + air_fuel_consumption_factor)` × mission array index 10 (1) × `NAir.FUEL_COST_MULT` (0.35), rounded up per flight, deducted once upon committing transport interception. Idle and reserve aircraft do not consume fuel; multiple wings share limited fuel by ID without overdrafting. Legacy wartime/peacetime transport fuel ratios have been removed to avoid double charging; vanilla multipliers for flight duration and airport fuel flow remain unproven.
- **Save v137**: Appends supply records sorted by drop hour / wing / province; save/load rejects invalid countries, provinces, sea provinces, non-positive supply, future drops, invalid lifespans, and duplicates. v136 and earlier read empty supply records without guessing unrecorded past drops; saves containing records reject writing to older formats. Original v80 mission code compatibility gates remain.

<a id="air-supply-近似与未完成"></a>

### Approximations and Incomplete

- 0.01 points per plane is the literal define value; whether vanilla multiplies transport stats or national modifiers is unspecified in files and not applied.
- Complete weighting of vanilla target selection, whether air supply payloads consume hourly, whether creation costs represent ongoing retention, and complete fuel flow / flight duration formulas are not live audited. Currently saved data represents effective supply capacity without claiming proof of vanilla internal supply models.
- Supply ultimately relies on shared province supply ratios, unable to account separately for neutral vs allied armies in the same province; lacking hard air superiority thresholds, enemy combat damage and disruption already reduce delivered supply.
- AI does not use air supply and lacks entry points outside GUI regional selection.

<a id="paradrop"></a>

## Paradrop

Current [C5](navy.md#codex-c5-military) includes route air superiority clearance and transit eligibility checks; Item 19 further settles transport interception and cargo damage prior to landing.

<a id="paradrop-原版依据"></a>

### Vanilla Basis

- `common/defines/00_defines.lua` `NAir`: `MIN_PLANE_COUNT_PARADROP = 50`, `BASE_UNIT_WEIGHT_IN_TRANSPORT_PLANES = 45`. Unit files give `weight` per battalion / company; `modifiers_l_english.yml` labels `paratrooper_weight_factor` as transport space multiplier. `generic_leader_abilities.txt` gliders provide weight -0.10, landing organization +2.0, AA defense +0.5, lasting 168h, costing 0.1 command power per battalion as an active ability; v160 connects actual payment / activation / expiration and true army / army-group scopes, see Army Active Abilities.
- `common/ideas/army_spirits.txt` `grand_battleplan_army_spirit` gives an extra 24 hours of paradrop supply grace; `common/unit_leader/00_traits.txt` leader trait `paratrooper` gives 240; special forces doctrine provides an additional 48. These are read along standard `SUPPLY_GRACE=72` hour units, with extra grace counting from actual landing hour.
- Vanilla mission array index 6 (`PARADROP`) has `MISSION_COMMAND_POWER_COSTS = 0.0`, `MISSION_FUEL_COSTS = 1.0`; air-wide `FUEL_COST_MULT = 0.35`, `PARADROP_EXPERIENCE_SCALE = 0.03`. Air supply's 0.05 cannot be applied to paradrops.
- `NMilitary`: `PARACHUTE_COMPLETE_ORG = 0.4` (landing org 40%), `PARACHUTE_ORG_REGAIN_PENALTY_DURATION = 120` (hours) with `_MULT = -0.8` (org recovery -80%), `PARADROP_PENALTY = -0.3`, `PARADROP_HOURS = 48` (combat penalty window).
- `common/units/*.txt`: `can_be_parachuted` for every battalion and support company; entire division can only paradrop if all subunits are paradrop-capable (paratrooper battalions, engineers, recon, field hospital, signal yes; infantry, artillery, anti-tank, anti-air, helicopter battalions no).
- Transport plane mission `paradrop` (`allow_mission_type` in `quad_engine_airframe.txt`).

<a id="paradrop-实现"></a>

### Implementation

- **Command**: `Command::Paradrop(ParadropCommand::Paradrop { owner, division, target })` (CLI: `paradrop DIVISION PROVINCE`; `paradrops` lists recent paradrops and busy wings). `World::paradrop_plan` indicates paradrop viability and wings utilized; invalid commands fail, with CLI reporting reasons.
- **Eligibility**: Division belongs to self and has manpower; every battalion and company in the template can paradrop (`DivisionTemplate::can_paradrop`, empty templates fail); target is a land province controlled by self or enemy. Enemy garrison is a land battle resolved after landing and cannot be judged an illegal target in advance. Previews validate actual takeoff fuel and command power; failures incur no deductions, losses, or wing occupations.
- **Transport Capacity**: v159 removes the legacy assumption of "all divisions fixed at 45 planes"; actual demand is `ceil(BASE_UNIT_WEIGHT_IN_TRANSPORT_PLANES × template battalion/company weight × max(0, 1 + paratrooper_weight_factor))`, modified by genuine national sources and active traits of assigned general / marshal. Three-battalion vanilla paratroopers weigh 1.5, requiring a base of 68 planes; a single battalion weighs 0.5, requiring 23, still bound by the independent threshold of `MIN_PLANE_COUNT_PARADROP` (50) flyable aircraft. **Multiplying weight with vanilla coefficients is a deduction**: vanilla provides weights, space factors, and coefficients without publishing closed-source formulas. Transports are drawn by wing ID order from friendly standby wings (no mission), unoccupied by paradrops / raids / daily flights, with available airfields, and targets within range of researched representative models. Target province weather, national weather modifiers, airport crowding, and region recovery constrain flyable counts; previews, flight assignments, and fuel share the same helper. Standby cached efficiency of zero will not permanently ground flights. Multiplying single drop point weather and readiness parameters is an explicit deduction.
- **Route and Air Superiority**: Starting points use actual airfield provinces and coordinates, checking traversed air zones via horizontally wrapping pixel supercover. Friendly and enemy fighters along the route must possess real bases, reach drop points, and have paid/payable fuel sorties; pure wing counts cannot create air superiority out of thin air. Friendly air superiority uses actual local sorties with half interception weight, consistent with existing proxies; route sampling, taking maximum regional values, and clearing when no enemy planes exist remain engine approximations.
- **Landing**: The division immediately relocates to the target province, with organization set to vanilla 40% multiplied by owner and actual commander's `max(0, 1 + paradrop_organization_factor)`, capped at full organization; existing movement and frontline missions are canceled, detaching from battle plans and resetting entrenchment/planning bonuses to zero; thereafter manually on standby. Commanders not held by the nation or captured cannot contribute modifiers.
- **Combat at Enemy Drop Points**: Enemy-controlled provinces initially retain control, saving pending-capture drop points and entering hourly land combat queues, resolving even when isolated from ground frontlines. Airborne divisions in the same province act as attackers, utilizing existing terrain, forts, width, tactics, supply, damage, experience, and occupation settlement; they do not mix into the defending side. Undefended enemy provinces transfer control during the combat phase; drop units whose organization drops below attack thresholds retreat or get wiped per existing encirclement rules. Pending capture states persist across saves, cleared upon capture, departure, or division destruction.
- **Mission Costs and Experience**: Fuel is consumed only by aircraft launched to meet the division's transport requirements, using researched representative transport stats × immediate bonuses × national fuel modifier × paradrop mission index 6 × air fuel multiplier; flights round up, with plan previews allocating and summing costs by flyable counts across wings. Default command power cost is zero; modifying array values validates/deducts accordingly. Vanilla comments on `MISSION_COMMAND_POWER_COSTS` define it as per-plane cost at creation, consumed by existing one-time deduction paths. National air XP is awarded based on actual takeoffs required × `PARADROP_EXPERIENCE_SCALE=.03` × unified mission multiplier `FIELD_EXPERIENCE_FACTOR=.7` × national air XP modifiers, constrained by branch caps with fractional remainders saved. Standby and uncommitted planes do not count; shoot-downs do not deduct from sorties flown; public search indices on [Air combat](https://hoi4.paradoxwikis.com/Air_combat) state national XP is computed from required planes, but indices are not version-locked to 1.19.3, lacking vanilla live tests. Pilot XP or fake regular combat wing flight logs are not generated.
- **Independent Transport AA**: v160 settles static AA separately against surviving transports following fighter interception when targeting real enemy-controlled drop points whose state capital is also enemy-controlled. Expected losses follow published parameter estimates `AA strength × ANTI_AIR_PLANE_DAMAGE_CHANCE × flak owner hit multiplier × ANTI_AIR_PLANE_DAMAGE_FACTOR × max(0, 1 − paratrooper_aa_defense) ÷ current transport air_defence × remaining airborne count`; AA strength includes buildings/damage and `static_anti_air_damage_factor`. v163 samples deterministically per named/anonymous batch defense and margins, with fighters and AA sharing a single physical deduction; idle/reserve planes remain safe, saving standalone `TransportSortie.aa_lost` summary receipts. AA defense from national sources, assigned commanders, and paid glider abilities only mitigates this source, never borrowing fighter disruption ratio `D`. **Engine rule**: transports take the same AA formula as bombers, with the listed parameters.
- **Cargo Damage**: Only aircraft fulfilling transport requirements fly; extra aircraft in wings suffer no losses on this flight. Physical losses from fighters and independent AA form shot-down cargo ratio `F`, while surviving fighter disruption forms `D`. v159 amplifies existing disruption at enemy-controlled drop points with enemy-controlled capitals via `D × (1 + AA strength × PARACHUTE_DISRUPTED_AA_PENALTY)`, capped at `1 - F`. **This conservation combination is a deduction**, damaging only disrupted cargo without shooting down additional aircraft. Retention rates approximate `1 - F - D + F/FAILED_DIV + D/DISRUPTED_DIV`. Vanilla equipment / manpower / strength failure divisors are 50 / 100 / 10, with disruption divisors 1.5 / 1.9 / 2.2; penalties multiply deterministic samples of `1 ± PARACHUTE_PENALTY_RANDOMNESS` (0.1) by date / division ID. Completely lost flights land with severe casualties, organization governed by vanilla 40% base and true organization modifiers.
- **Unit Representation Limits**: Vanilla computes three channels separately, but this engine expresses manpower and strength via `Division.strength`, adopting the lower manpower/strength retention rate; equipment cannot exceed reduced division requirements. Manpower changes automatically reduce equipment, charging only additional equipment-specific losses to prevent duplicate deductions; independent persistence of all three vanilla channels cannot be claimed.
- **Wing Occupation**: Wings are occupied based on round-trip distance from airfield to target and researched representative transport speed, lasting at least 1 day; during this period they cannot undertake paradrops or air supply. Staging/air supply does not forge carrier transport identities.
- **Extra Supply Grace**: Freezes `extra_paratrooper_supply_grace` from national sources, assigned generals, and marshals before detaching from the command chain, rounding up to non-negative hours as `drop_hour + extra`. The landing moment clears old supply deficits; hourly combat ignores supply penalties during this window, movement paths clear deficits, and base deficits protect existing `Division.supply_grace_left`. Expiration hours resume normal deficit/carried supply logic; subsequent spirit or commander shifts do not extend existing landing windows. **Protecting base grace first with extra windows is an engine deduction**; no fictitious supply cargo is added, nor is unexhausted carried supply reset to 72.
- **Recovery Penalty**: During `drop_hour <= hour < drop_hour + 120`, recovery is multiplied by 0.2 each hour before applying organization caps; losses are not mitigated, and end-of-day cleanup does not double-deduct recovery.
- **Combat Penalty**: During `drop_hour <= hour < drop_hour + 48`, division attack, defense, and breakthrough are multiplied by 0.7; normal combat values restore immediately at hour 48.
- **Save v79**: Appends paradrop records (division ID, date, org baseline) and wing occupations (wing ID, end day) sorted by ID after transport stockpiles. Legacy v73–v78 saves read normally (loading as empty); writing worlds with paradrop records to older formats is rejected. Fixed fixture length 11044, header 79, ending with two empty vectors.
- **Save v137**: Appends drop hour and pending-capture provinces to existing records; v136 migrates legacy dates to `day × 24` with no pending capture, without guessing unrecorded attacks. Non-default hours or pending records reject writing to older formats. Sorting, timestamps, organization, and land provinces are validated on read.
- **Save v159**: `ParaDrop.supply_grace_until_hour` records the frozen extra grace clock; legacy loads read zero without retroactively granting grace from spirits/generals upon loading. Non-zero states reject downgrading, and non-zero cutoff hours must exceed drop hours; expired organization / combat penalties retain records until extra grace expires, while deceased/invalid divisions are removed via cleanup. Checksum includes the clock when non-zero.
- **Save v160**: Transport flights append independent `aa_lost`, not exceeding total losses; legacy loads read zero, non-zero rejects downgrading, and zero fields preserve old checksums. Abilities and paradrop preparation clocks are detailed in respective sections.
- **Determinism**: Transport commits sort by wing ID; hourly combat and recovery read the same frozen record replica. Supply, hourly / pending capture states only increment checksums when non-empty / non-default.

<a id="paradrop-近似与未完成"></a>

### Approximations and Incomplete

- Transport space uses actual battalion/company weight, vanilla 45 factor, and owner/commander multipliers; the old assumption of fixed 45 per division has been repealed. The 50-plane flyable minimum is independently preserved; the weight combination is an engine rule.
- Paradrops complete instantaneously; fighter interception, standalone transport flak, conservative amplification of disrupted cargo, and `PARACHUTE_FAILED_*` / `PARACHUTE_DISRUPTED_*` are connected; route air superiority thresholds use `PARADROP_AIR_SUPERIORITY_RATIO`. Full hourly transit, segmental flak en route, drop/return cursors, and named transport batches remain incomplete.
- Weight, extra supply grace, landing organization, and standalone AA defense consume active scopes of nation, assigned commanders, and paid active abilities. Glider runtime is connected; cost aggregation / late-joiner strength, standalone transport AA hits, and defense mitigations await live auditing.
- Fuel duration / airfield fuel flow per flight, vanilla denominator of `PARADROP_EXPERIENCE_SCALE`, whether paradrops bypass land forts, and specific attributes covered by combat penalties are not live verified. Connecting published defines cannot be considered proof of exact formulas.
- Cannot paradrop onto neutral territory; post-landing cancellation, permanent success/failure history, and player-designated transport wings remain unmodeled.
- Player commands and GUI plans have entry points, but AI does not use paradrops; current work does not alter AI strategy or GUI workflows.
- Legacy saves do not grant starting transports; paradrops in old saves require deploying transport wings first.

Occupational semantics of creation command power, cargo internal models, priority weighting, fuel duration multipliers, and experience denominators require vanilla live comparison; Items 20/21 do not claim exact vanilla completion.

v159 introduces fourteen transport/paradrop fixtures (one reading vanilla general 240h trait) and one vanilla transport model range/speed fixture, covering weather single-limiting, bad weather atomic rejection, cross-wing physical and fuel allocation, standby caching, real airport loss of control, switching to air supply after occupation, national fuel consumption, friendly/enemy AA, actual weight and general/marshal scopes, frozen grace hour boundaries, retention cleanup, illegal clocks, and v159 save/legacy load/rejection; **NOT_RUN**. Other fixtures are listed in [Special Forces Capacity](land.md#special-forces-实现) and [Amphibious Landing](navy.md#amphibious-landing), not claiming passage of current candidate verification.

<a id="air-invasion"></a>

## Airborne Invasion Plans

<a id="air-invasion-原版依据"></a>

### Vanilla Basis

`NAir` in `common/defines/00_defines.lua`: `AIR_INVASION_PREPARE_DAYS = 7` (base days to prepare airborne invasion), `AIR_INVASION_PLAN_CAP = 1000` (max concurrent airborne invasions), `BASE_AIR_INVASION_DIVISION_CAP = 1000` (max divisions per airborne invasion). Landing outcomes and penalties follow C3's `PARACHUTE_*`, `PARADROP_*`.

<a id="air-invasion-实现"></a>

### Implementation

- **Commands**: `CreateAirInvasion { owner, target, divisions }`, `ExecuteAirInvasion { owner, plan }`, `CancelAirInvasion`; CLI: `air-invasion new PROVINCE DIVISIONS`, `air-invasion list`, `air-invasion go ID`, `air-invasion cancel ID`.
- **Create Plan** (`World::create_air_invasion`): At least one division; no more than 1000 divisions; no more than 1000 plans per country; target is a land province controlled by self or enemy; each division belongs to self, has manpower, can paradrop (same as C3), and is not in another plan; duplicate divisions count once. Plan ID is max existing ID + 1.
- **Preparation**: Vanilla base 7 days converts to hourly accumulated work; national, assigned general/marshal, and active ability `air_invasion_preparation` dictate subsequent speeds, without repricing past progress. Negative time modifiers convert to base hourly work via `1 / max(0, 1 + factor)`; mixed command scopes take the slowest valid member, an **engine combination deduction**. Hourly drivers segment by ability expiration, settling final valid intervals in old contexts before cleaning up expired abilities; duplicate settlements for the same hour add no work. Divisions dying or vanishing during preparation exit automatically; plans with zero divisions are deleted.
- **Launch** (`World::execute_air_invasion`): Plan must be fully prepared. Divisions paradrop sequentially by ID, each following C3's `paradrop_plan` (capacity, range, occupation); wings consumed by previous divisions are busy for subsequent ones; divisions lacking capacity or becoming ineligible remain in place.
- **Save v81**: Appends plan vector (ID, nation, target, division list, remaining preparation days) after paradrop records. Legacy v73–v80 saves read normally (loading with no plans); writing worlds with plans to older formats is rejected. Fixed fixture length 11048, header 81, ending with three empty vectors.
- **Save v160**: Plans append `AirPreparationClock { last_hour, work }`, where work is in millionths of base hours; clock presence rejects downgrading. Old countdowns migrate from completed full-day work without guessing fractional hours or recalculating past work with new abilities. Reading and command saving validate last hour / work caps, verifying completion flags match work; queries provide remaining days based on real-time effective speeds.
- Determinism: Plans stored by ID; preparation and execution are serial.

<a id="air-invasion-近似与未完成"></a>

### Approximations and Incomplete

- National / command chain `air_invasion_preparation` and accumulated work are connected; vanilla deployment sources for HQ air liaison lack real HQ runtime, avoiding pretending the -0.05 source is active. Combinations for mixed members and time modifiers are engine rules.
- A wing can only transport one division at a time; vanilla capacity distribution and multi-trip mechanics are unmodeled, requiring sufficient wings for large-scale operations.
- Targets are single provinces, allowing garrisoned enemy forces and initiating drop land combat; target areas and automated post-landing supply planning remain unimplemented.
- Execution only removes successful members, allowing unlaunched eligible members to retry; eligibility re-checks against real-time targets. GUI features plan entry points, but AI does not formulate or execute paradrops.
- `PARADROP_EXPERIENCE_SCALE` connects via surviving takeoffs, with vanilla denominators remaining explicit approximations, as detailed above.

<a id="paradrop-gui-20261006"></a>

## Paradrop Planning GUI

The standalone "Paradrop Plans" entry point in Air Overview connects to airborne invasion plans, distinct from transport air supply missions. Preserves peace / event v119, naval / light tank recon v120, and amphibious landing GUI work; adds no persistent state, remaining at save v120.

<a id="paradrop-gui-20261006-使用流程与资格"></a>

### Workflow and Eligibility

1. Filter by friendly division current locations, multi-selecting paradrop-capable divisions. All battalions and support companies must be paradrop-capable; divisions that are invalid, in naval transit, or in other plans display failure reasons. Changing locations allows appending or clearing selections.
2. Filter targets from paginated lists by controlling nation or click on the map. Creation requires land controlled by self or hostile enemies; invalid map clicks retain drafts. Enemy garrisons do not block drops, initiating hourly combat upon landing.
3. Review creation eligibility, preparation days, plan / division caps, and transport aircraft requirements. Displays transport wing bases, counts, standby / mission occupation, paradrop round-trip occupation, range, and route air superiority clearance; opens complete transport wing and per-division inspection lists.
4. Submission transitions to planning status, displaying remaining preparation time and up-to-date conditions. When preparation completes and at least one division can drop, "Launch Currently Available Units" becomes available. Execution reserves entire transport wings in division ID order, permitting partial drops; obstructed units remain in the plan for retries, while invalid members clean up via existing commands. Pending plans and remaining members can be canceled.
5. Successful drops land instantaneously, with the right pane displaying physical division positions, combat / org recovery penalty margins, and transport wing occupations; v159 additionally displays saved extra supply grace hours remaining. "Return to Air Force" exits; Esc steps back through lists, map selection, and panels. Event / peace popups collapse the paradrop panel.

Current location filters divisions without designating transport wing takeoff bases or moving units automatically. Underlying logic matches bases / range / air superiority by transport wing ID without requiring divisions and wings to share provinces or states; GUI makes this clear without adding artificial constraints.

Creation and execution conditions are displayed separately. v159 capacity uses actual battalion/company weight, vanilla `paradrop_plane_weight` factors, and owner/general transport space modifiers, retaining `paradrop_min_planes` flyable thresholds; combinations and approximations detailed in [Paradrop Implementation](#paradrop-实现). Transport wings must be friendly, idle, not in busy windows, with available airfields, and targets within range of researched representative transports; previewed available aircraft consume weather, airport crowding, and region recovery. Route air superiority reads bases, range, and fuel-payable fighter sorties along horizontally wrapping straight lines; cleared per existing rules when no enemy aircraft exist.

<a id="paradrop-gui-20261006-边界"></a>

### Boundaries

`crates/core/src/query/paradrop.rs` and `crates/core/src/view/paradrop.rs` supply catalogs, draft / plan eligibility, sequential capacity previews, and current status; `src/gpu/paradrop_ui.rs` consumes semantic views only, issuing existing Commands via App. Shared read-only validation retains original command order, rules, and CLI error text without duplicating World. Catalogs / status refresh on release version changes, draft eligibility refreshes on version or selection shifts, avoiding business state traversals during hover frames.

Underlying logic connects transport shoot-down / disruption, enemy drop combat, and hourly landing penalties in Items 19–21; these reuse existing commands without extending GUI workflows. Post-landing cancellation, permanent success/failure records, and player-designated transport wings remain unmodeled. Current session tracking supplements division status; loading saves clears session tracking and cannot be treated as permanent historical outcomes. Additional rules and approximations in [Paradrop](air.md#paradrop) and [C5](navy.md#codex-c5-military).

<a id="daily-branch-experience"></a>

## Daily Naval and Air Experience (v85)

Daily settlement reads naval and air experience sources and multipliers from national modifiers, including advisors, national spirits, doctrines, and extra modifiers aggregated into national summaries.

<a id="daily-branch-experience-規則"></a>

### Rules

- Navy uses `experience_gain_navy` and `experience_gain_navy_factor`; Air Force uses `experience_gain_air` and `experience_gain_air_factor`.
- Daily yield equals non-negative daily sources multiplied by non-negative "(1 + gain multiplier)". Deceased nations do not settle, non-finite values are ignored; negative sources or multipliers below -100% do not deduct existing XP.
- The experience pool continues storing in hundredths of a point; daily yield converts to millionths of a point, saving fractions under a hundredth in per-nation, per-branch balances accumulating forward. This is the engine's numerical scheme, unverified against vanilla fixed-point precision.
- Discards surplus fractions upon reaching vanilla define XP caps, preventing pre-storing capped gains. Scripted direct rewards do not apply daily gain multipliers.
- Removing sources halts new daily gains while preserving existing fractions; national modifiers recalculate via existing aggregation routines.

Example: daily naval XP 0.002 with +50% multiplier yields 0.03 XP after ten days; small gains do not vanish due to daily rounding.

<a id="daily-branch-experience-存檔"></a>

### Save Format

v85 appends fractional balances after v84 naval/air experience fields. Reading/writing validates vector lengths and balance ranges; fractions are included in checksums.

<a id="daily-branch-experience-範圍"></a>

### Scope

This batch completes daily sources with explicit modifier semantics. Naval and air combat and exercise experience remain unwired: naval combat currently lacks inputs like per-ship damage formulas, and air combat experience unit inputs require auditing. Designer payments and complete GUI experience workflows also retain gaps.

Based on local `game-data/documentation/modifiers_documentation.md`, vanilla modifiers in `common/ideas`, and `NMilitary` XP caps loaded in prior batches; vanilla EXE comparison was not run.

<a id="aircraft-validation"></a>

## Aircraft Design: Eligibility, Commit, and Cost Contracts

<a id="aircraft-validation-api-與不變條件"></a>

### API and Invariants

The catalog treats `module_slots = none` for both primitive airframes and duplicate archetypes as explicitly slotless, halting inheritance; drafts cannot be created for these types. Types without this declaration resolve along the inheritance chain without conflating missing with explicitly slotless.

Located entirely in `crates/data/src/aircraft_design_validation.rs`, read-only, free of `World` dependencies, with deterministic ordering (BTreeMap / ordered construction).

### GateContext (Gate Evaluation Adapter Trait)

| Method | World Interface (Wiring Spec) | `None` Semantics |
| --- | --- | --- |
| `has_dlc(name)` | `world.st.installed_dlcs.contains(name)` | Disallowed (same below) |
| `airframe_tech_unlocked(id)` | `World::design_type_unlocked(owner, id)` (`enable_equipments` data query, **no guessing tech from id prefix**) | Disallowed |
| `module_tech_unlocked(id)` | `TechData::module_unlocked(&world.researched[owner], id)` (gateless module = `Some(true)`) | Disallowed |
| `evaluate_trigger(script)` | `World::trigger(script, owner)` (existing tri-state: `None` = unmodeled conditions) | Disallowed |
| `air_experience_hundredths()` | `world.air_experience[c]` (hundredths) | Disallowed |
| `xp_rules()` | `st.defines.module_add_xp / module_replace_xp / module_convert_xp / module_remove_xp` (`EQUIPMENT_MODULE_*_XP_COST`) | Modules without explicit `xp_cost` are rejected |
| `design_name_taken(name)` | Check nation's model list (uniqueness rule identical to tank designer) | Disallowed |

Suggested World implementation: `struct AircraftGateAdapter<'a> { world: &'a World, owner: u16 }`, with each method delegating directly to the table functions above. **Unknown outcomes are universally treated as blockers, never permitted.**

### Read-Only Submission Preview

```rust
submit_preview(catalog, &AircraftDraft, &dyn GateContext) -> SubmissionPreview
```

- Structure: Reuses `catalog.validate_fit` (same rules as draft layer), preserving `errors` / `unresolved` / notes; airframe-level `incomplete` (e.g. archetype missing from catalog) acts as blocker.
- Gates (`gates: Vec<GateRecord>`, including Passed): File-level limit (`has_dlc = "By Blood Alone"` in `00_plane_modules.txt`), definition-level limit/allow, scalar `has_dlc`, `can_be_produced` (AND across full inheritance chain, archetypes apply to variants), slot-level limit/allow, airframe/module tech unlock, module definition gates. `Failed` / `Unknown` generate blockers (codes in `GateRecord::diag`).
- Full-Aircraft Constraints: `module_count_limit` (`module` / `category` targets) collected along inheritance chain (child-over-parent per target), checked against **fully installed configuration**—default modules and same module in two slots both count; unparseable comparators (vanilla only has `count < N`) fail-closed. Slot counts follow data: vanilla aircraft data lacks slot-level limit/allow (fixture covers this path).
- Cost: `production_cost_ic_hundredths` originates from catalog preview `build_cost_ic`; **missing data = blocker (`missing_cost`), not 0**; bounds follow engine `0 < cost < 100,000,000 IC` (`invalid_cost`).
- XP: `xp_entries` records costs and rationale per module; any ungrounded entry → `xp_undetermined` blocker, total cost `None`. Insufficient balance → `insufficient_xp`; unavailable balance → `xp_balance_unknown`.
- `committable` = no blockers. **StructurallyComplete ≠ committable.**

### Commit Plan

```rust
prepare_commit(catalog, &AircraftDraft, &dyn GateContext, name) -> Result<CommitPlan, CommitRefusal>
```

- **Re-executes full validation** (never trusts prior previews; "eligibility changes post-preview" captured by re-validation), adding name rules (empty name, duplicate name, unconfirmed duplicate).
- `CommitPlan` (stable payload): `airframe_id`, `name` (trimmed), `config` (final config default ∪ overrides minus empty, sorted by slot), `stat_preview`, `ic_cost_hundredths`, `resources` (airframe `resources` + Σ module `build_cost_resources`, following engine tank path), `xp_cost_hundredths`, `xp_entries`, `gates` (all Passed), `notes`, `unconfirmed`.
- Contains no official ID, performs no save writes; **pure function**: rejection deducts no XP, creates no model, alters no draft (tests verify bitwise draft immutability via `PartialEq`).

### XP Cost Rationale (Rejection Rules for Mandatory Item 3)

- Module explicit `xp_cost` (vanilla data, along module parent chain child-over-parent; `ResolvedModule.stats` new field provides source file).
- Modules without explicit costs: follow existing engine `EquipmentData::design_module_xp(None, plan, rules)` add rules, fallback takes `EQUIPMENT_MODULE_ADD_XP_COST` (vanilla `00_defines.lua` = 5; engine defines field loads same value). New models (no parent) charge every non-empty module as an add—consistent with engine tank "new design charges for all non-empty modules".
- v138 `preview_derived_aircraft_design` / `create_derived_aircraft_design` compares parent design final slots: unchanged is free; add / replace / same module root convert / remove follow vanilla defines 5 / 6 / 3 / 1 XP, with installed module explicit `xp_cost` taking priority. MIOs inheriting parent teams incur no new team fees, charging only when switching teams; detailed below.
- Uninterpretable `xp_cost` data (non-numeric, negative) → `xp_undetermined` with source noted.

<a id="aircraft-validation-既有-preview-數值依據必做-5"></a>

### Existing Preview Stat Rationale (Mandatory Item 5)

**Usable for Production and Combat** (existing engine formula `(base + Σadd) × (1 + Σmultiply)`, matching `aircraft_data` documentation):
`air_attack`, `air_defence`, `air_agility`, `maximum_speed`, `air_range`, `build_cost_ic` (= `production_cost_ic`), `fuel_consumption`, `naval_strike_attack`, `naval_strike_targetting` among keys appearing in `StatPreview.totals`. Real data cross-check: `small_plane_airframe_1` + `light_mg_2x` + `engine_2_1x` → speed 425 × 1.2 = 510, cost 20 (existing glm4 test).

`AircraftCatalog::preview` preserves pre-v138 arithmetic for legacy model reconstruction. Formal World commits switch to `semantics`, adding `thrust` / `weight`, `mission_type_stats`, `type_override`, module mutual exclusions, and mission permissions. Slot-restricted modifiers, `dismantle_costs`, full conversion costs of `can_convert_from`, and vanilla live stacking order for averages and modifiers remain unconfirmed. Resource totals and XP rules follow existing engine mechanics; live per-item comparison unperformed. `module_count_limit` is enforced at the commit layer.

<a id="aircraft-ledger"></a>

## Aircraft Model Ledger and Simultaneous Settlement

Tech-unlocked projections for representative models are managed by `AircraftData`: World hot paths retain immutable `Arc<TechData>`, reusing projections for identical catalogs and reconstructing upon replacing catalogs or `Arc::make_mut`; cache holds original Arc to avoid address reuse misidentifications. Public queries on arbitrary `&TechData` construct current projections on each call, covering in-place mutations. Research completion status is read during queries, excluded from static caches. Projections are transient, adding no save fields; runtime overhead of locks and Arcs is not yet measured as net gain.

<a id="aircraft-ledger-2-api"></a>

### 2. API

### 2.1 Ledger (`crate::aircraft_service_runtime`)

```rust
pub enum ServiceRole { Fighter, Cas, Bomber, Scout, Transport } // Transport does not enter standard air combat
pub struct ServiceStats { attack, defence, agility, speed: f32 }   // Corresponds to air_attack / air_defence / air_agility / maximum_speed
pub struct ModelSpec { role, creator: u16, stats, attack_stated: bool }  // creator = design country; holding country recorded in ledger entry
pub enum ModelIssue { MissingStat(&'static str), BadStat{..}, RoleUnsupported{equipment}, Source(String) }

pub trait ServiceModelSource {                            // Integration layer implemented with World (§6.2)
    fn resolve_model(&self, model: u32) -> Result<Option<ModelSpec>, ModelIssue>;
    fn role_total(&self, owner: u16, role: ServiceRole) -> Option<i64>;   // None = unknown → reject
    fn anonymous_stats(&self, owner: u16, role: ServiceRole) -> Option<ServiceStats>;  // Anonymous plane stats (representative model)
}

pub struct AircraftServiceLedger { /* stock: BTreeMap<u16, CountryStock>, wings: BTreeMap<u32, WingAssignment> */ }
impl AircraftServiceLedger {
    // Read
    fn wing_assignment(&self, wing: u32) -> Option<&WingAssignment>;
    fn named_stock(&self, owner: u16, model: u32) -> u32;
    fn anonymous_stock(&self, owner: u16, role: ServiceRole) -> u32;
    fn role_ledger_total(&self, src, owner, role) -> Result<i64, (u32, ModelIssue)>;
    fn check_invariants(&self, src) -> Result<(), String>;            // Debug assertions
    // Receipt (production / rewards; engine aggregates increment first, ledger records second)
    fn receive(&mut self, src, owner: u16, role, model: Option<u32>, count: u32) -> Result<(), ReceiveError>;
    // Assign / Withdraw (Stockpile ↔ Wing transfers, total ledger unchanged)
    fn assign(&mut self, src, owner, wing: u32, role, request: &[(Option<u32>, u32)]) -> Result<(), AssignError>;
    fn withdraw(&mut self, owner, wing, model: Option<u32>, count: u32) -> Result<(), WithdrawError>;
    // Replenish: preview (read-only, stockpile ascending model id → anonymous) + commit (full re-validation, expired plans rejected with specific reasons)
    fn replenish_preview(&self, src, owner, wing, up_to: u32) -> Result<ReplenishPlan, AssignError>;
    fn replenish_commit(&mut self, src, plan: &ReplenishPlan) -> Result<u32, AssignError>;
    // Loss write-back (targets actual sortie batches only; duplicate commits, overages, foreign/un-sortied batches rejected as a whole)
    fn apply_losses(&mut self, owner, wing, losses: &[(Option<u32>, u32)]) -> Result<(), LossError>;
    // Reconciliation after model-agnostic wing reduction (reconcile_forces, surrender); 0 = disband
    fn trim_wing(&mut self, owner, wing, to_count: u32) -> Result<(), TrimError>;
    // Sortie batches: divides wing sorties among model batches via largest remainder method, attaching individual stats
    fn wing_sortie_batches(&self, src, owner, wing, sortie_total: u32, efficiency: u8) -> Result<Vec<SortieBatch>, SortieError>;
    // Persistence
    fn snapshot(&self) -> ServiceSnapshot;
    fn restore(snapshot: ServiceSnapshot) -> Result<Self, RestoreError>;
}
pub struct SortieBatch { model: Option<u32>, role, planes: u32, stats: ServiceStats, attack_stated: bool }
```

Batch Identity = (wing id, model): at most one batch per model per wing + at most one anonymous batch, requiring no batch ID generator. All mutation operations fully validate prior to write; any Err leaves state unchanged.

Completely anonymous roles in legacy saves adopt lazy partitioning; regular synchronization processes only existing ledger roles. Actual state AA attacks or flight accidents with known reliability activate that role in transient ledgers, deducting losses per actual sortie batch; missing legacy wing ledger entries must not cause flak or accidents to be skipped. This establishes anonymous physical partitions without assigning named models or new sources. Anonymous wings without available reliability do not roll accidents or create guessed model partitions.

### 2.2 Settlement (`crate::sim::air_combat`, all `pub(super)`)

```rust
pub(super) enum GroupRole { AirSuperiority, Interception, CloseAirSupport, Bomber }
pub(super) fn GroupRole::of(wing_type: AirWingType, mission: AirMission) -> Option<GroupRole>;  // Sortie eligibility mapping
pub(super) struct ModelGroup { role: GroupRole, planes: u32, stats: AirStats }
pub(super) struct SideGroups { owner: u16, groups: Vec<ModelGroup> }
pub(super) struct GroupLosses { owner: u16, losses: Vec<u32> }   // Aligns bit-for-bit with input groups for that side
pub(super) fn settle_groups_with_detection(zone, day, sides: &[SideGroups], at_war, d: &Defines, detected) -> Vec<GroupLosses>;
```

`settle_groups` generalizes `settle`: target weighting (four buckets: free fighters / escorts / CAS / bombers), escort ratio, multiplane cap, speed / agility coefficients, simultaneous snapshot settlement, and dithered rounding all follow `docs/air.md#air-combat`; differences are limited to (a) escorts drawn sequentially from air superiority groups in input order (identical to legacy when single group), (b) each group in each bucket rounded independently (single-day integer may differ by 1 plane, continuous loss rates and averages unchanged, verified by degenerate equivalence tests). **Each model group participates in target allocation and damage with its own stats without averaging**—agility coefficients are non-linear, producing vastly different results when averaged (test `air_combat_settle_groups_keeps_each_models_attributes_instead_of_averaging`: average model loses 0.036 planes daily, per-model settlement loses 0.99 planes).

`planes` passed in represents sorties already factored by efficiency (product of `sortie_planes`); settlement internally **never multiplies efficiency / fuel a second time**. Production settlement uses `settle_with_detection` / `settle_groups_with_detection` applying national derived detection ratios to attacking firepower; legacy `settle` / `settle_groups` remain in tests for formula calibration with detection ratio = 1.

<a id="aircraft-ledger-3-規則來源與近似"></a>

### 3. Rule Sources and Approximations

| Item | Source |
| --- | --- |
| Four stats, `(base + Σadd) × (1 + Σmultiply)` | `common/units/equipment/plane_airframes.txt`, `x_plane_airframes.txt`, `modules/00_plane_modules.txt`, written to `EquipmentDesign.plan.stats` via existing `aircraft_catalog` preview and `World::create_aircraft_design`; ledger adapter reads frozen record only, **never auto-upgrades legacy models with tech** |
| Legal Zero Attack vs Missing Fields | Missing `air_attack` = zero air combat firepower (bomb / rocket CAS), `attack_stated=false`, attack 0, following existing `aircraft_data.rs` rules and `settle` zero attack skips; missing `air_defence` / `air_agility` / `maximum_speed` = `ModelIssue::MissingStat`, **rejected from assignment, no defaults** |
| Combat Formulas and NAir Defines | Follows `docs/air.md#air-combat` (`ESCORT_FACTOR=2`, `COMBAT_MULTIPLANE_CAP=3`, `HOURS_DELAY_AFTER_EACH_COMBAT=4`, etc.); no new formulas in this batch |
| Sortie Allocation (Approximation) | Vanilla offers no per-wing model bookkeeping to follow. Largest remainder method: each batch `floor(count × efficiency / 100)`, remainders (≤ batch count - 1) awarded to largest remainders, ties broken by ascending model ID, anonymous last; batch sum strictly equals wing `sortie_planes` |
| Escort Selection Order (Approximation) | Multiple air superiority groups draw sequentially in input order until filled; single group yields identical value to old `escorts_assigned` |
| Trim Order (Approximation) | When engine reduces wing size without knowing models: anonymous batches yield first, then ascending model ID |
| Role Scope | Physical ledger for Fighter / CAS / Bomber / Scout / Transport; Transport only participates in actual air supply and paradrop flights, not entering standard air combat |

## Remaining Boundaries of Model Ledger and Designer

Named batches utilize their respective non-linear stats without merging into averaged stats; independent rounding per bucket may differ by 1 plane from legacy aggregate models, without claiming bitwise parity. Anonymous batches follow tech representative models without acquiring new module permissions. Structural completeness does not equal committability; unknown gates, missing IC, or missing required stats must be rejected. New v138 models possess formal consumption paths for derived XP, MIO snapshots, missions, and range; `duplicate_archetypes`, carrier, and full role missions remain incomplete. Public thrust agility multipliers are applied, but stacking order and vanilla outcomes await live comparison.

<a id="air-aces"></a>

## Ace Pilots

`crates/core/src/sim/air/aces.rs` (v132) and `crates/core/src/aces.rs` (data): Aces operate alongside a domestic air wing, boosting its air combat stats.

- **Types**: Nine types in `common/aces/00_aces.txt` (good, unique, genius across fighters, bombers, and support craft), each with applicable aircraft, `chance` weights, and `effect`. Aircraft map to engine wings: `fighter` / `heavy_fighter` / `interceptor` to Fighter, `cas` / `tactical_bomber` / `naval_bomber` to Close Air Support, and `strategic_bomber` to Bomber.
- **Assignment**: Effect `add_ace = { name surname callsign type }` (62 instances in vanilla focuses and events). The ace joins the nation's largest ace-less wing of that aircraft type; if none, remains on standby. When wings vanish or transfer ownership, aces are reassigned daily to another vacant wing of the same type.
- **Bonuses**: Type's `air_attack_factor`, `air_agility_factor`, `air_maximum_speed_factor` × `NAir.ACE_WING_SIZE` (100) ÷ wing plane count (capped at `ACE_WING_SIZE_MAX_BONUS` 2) × (1 + `ace_effectiveness_factor` + `air_ace_bonuses_factor`). Named model combat applies per wing; legacy anonymous settlement applies weighted bonuses to the side's representative stats based on aircraft proportions in ace-led wings. Sides without aces have unchanged stats (bitwise identical). Other keys like ground attack, bombing, range, and naval strike lack combat counterparts and are unapplied.
- **Generation**: After daily air combat in zones with downed planes, ace-less wings shooting down enemy planes have a chance to generate an ace: (`ACE_EARN_CHANCE_BASE` 0.01 + `ACE_EARN_CHANCE_PLANES_MULT` 0.005 × wing's proportional kills)% × (1 + `air_ace_generation_chance_factor`). Types roll via `chance` weights; names draw from domestic `common/names`, without callsigns. Triggers `on_ace_promoted`.
- **Killed in Action**: When wings with aces suffer losses, the death probability per lost plane is (`ACE_DEATH_CHANCE_BASE` 0.005 + `ACE_DEATH_CHANCE_PLANES_MULT` 0.001 × losses)%. If enemy aces are present in the zone, it counts as shot down by an ace with `ACE_DEATH_BY_OTHER_ACE_CHANCE` (1.0) probability, triggering `on_ace_killed_by_ace` / `on_ace_killed_other_ace`; otherwise triggers `on_ace_killed` and the enemy's `on_non_ace_killed_other_ace`.
- **Probabilities**: Draws utilize deterministic RNG derived from date and ID, ensuring multi-threaded consistency and replayability. The original define's note that this chance is checked in two successive draws is read here as a single percentage roll (engine estimate).
- **Accidental Death**: After daily combat settlement and ace callbacks, valid flyable Fighter / CAS / Bomber batches are processed for accidents; standby, invalid bases/missions, unreachable zones, or zero sorties do not roll accidents. Named planes use design `reliability`, while anonymous planes use researched representative model equipment reliability; skipped when reliability is unavailable without inventing identities. Accidents destroy physical batches and synchronously deduct wing, national total, and model ledgers without returning to stockpiles, enemy kills, or ace generation. If the wing has an ace, it follows the loss-based ace death rules above using independent date/ace ID sampling; the ace is removed before firing `on_ace_killed_on_accident`, with FROM temporarily assigned to owner country.
- **Accident Formulas (Vanilla Defines and Wiki, A6 Revision)**: `ACCIDENT_CHANCE_BASE` (0.1) × `ACCIDENT_CHANCE_BALANCE_MULT` (0.1) × accident modifiers × (1 - reliability) × `ACCIDENT_CHANCE_RELIABILITY_MULT` (2), training missions × (1 + `AIR_WING_XP_TRAINING_MISSION_ACCIDENT_FACTOR` 0.2), carrier missions × `ACCIDENT_CHANCE_CARRIER_MULT` (1.5). Vanilla defines indicate higher balance factors increase accidents; previously omitted per wiki examples. Under daily settlement estimates, daily expected loss = 24 × hourly chance × `ACCIDENT_EFFECT_MULT` (0.007) / 2 × batch planes ÷ participating wings at same base, with integer portions plus stable fractional sampling; carrier cycles settle per actual cycle hours. At most once per hour, average accident scale 1/2, base wing splitting, and daily conversion remain engine approximations; weather modifiers are unmodeled.
- **Limitations**: The engine lacks an Ace scope; combat on_action FROM points to enemy nation, accident FROM points to owner nation. Air training mission accident multipliers are connected; `TRAINING_ACCIDENT_*` belongs to `NNavy` **naval** training accidents and cannot apply to planes. Transport accidents, full weather accident factors, female aces, ace promotion to general, and interface remain unmodeled.
- **Save Format**: v132 persists aces (ID, nation, name, callsign, type, wing). Excluded from checksums when no aces exist.

Validation: Synthetic tests cover assignment to largest idle wings, bonuses scaled by wing size and modifiers, standby and reassignment, combat generation and death (shot down by ace), and v132 round-trips; real data tests verify definition values, nine ace types, and German focus aces joining their largest fighter wings.

Item 10 short specialized tests cover forced accidents and unique death callbacks, standby / invalid targets and bases / unknown reliability suffering no losses, accident modifier halts, reliability mitigating losses, and determinism. Real data checks four accident defines and vanilla accident on_actions, using real named fighter designs to verify physical batch deductions, stockpile conservation, and save continuation; elevated test accident parameters ensure hits in short runs, not representing vanilla live frequencies. Accidents introduce no new persistent fields.

## CAS evidence before 2026-11-27

Earlier batches read the original's CAS equipment ordering, shared random state, an 8-hour divisor and the consumers of the `AIR_COMBAT_FINAL_DAMAGE_*` defines statically, to decide whether the engine's model matched. Under the rule-source principle that is no longer a goal: the [CAS rules](#cas-loss-model) are the engine's own, with their own deterministic draws and cadence. The old evidence stays in `target/validation/cas-equipment-identity-v197/`, `cas-loss-contract-v197/`, `cas-cadence-followup-v197/` and `final-damage-native-v197/` as history only.
