<a id="陸軍編制與陸戰"></a>

# Army, Organisation and Land Warfare

Test counts, checksums and validation scope for historical batches are in army validation history.

This document keeps the candidate and validation records of each version. A NOT_RUN in a historical section does not mean the code is missing today. The effects of leader sickness, paid quinine and a deployed HQ hospital already have formal consumption paths; this round completes the HQ editing entry and the research conditions. For the concentrated validation status, see [current status](current-status.md). Native national-focus acquisition and desktop interaction must still be accepted separately.

<a id="ability-modifiers"></a>

<a id="core-and-regain-modifiers"></a>

## Home-Base Combat and Organisation Recovery Modifiers (engine rule, 2026-11-08)

- `army_core_attack_factor`, `army_core_defence_factor`: when the province where combat takes place belongs to a core state of that country, the value is added to that country's attack/defence bonus (added at the same point as `army_attack_factor`). A province with no core, or with no modifier value, contributes zero and adds no lookup cost. Attackers, defenders and paradrop attacks share `CombatExtras::core_modifiers`.
- `army_morale_factor`, `army_org_regain`: the two are added to form `org_regain_factor`; the hourly organisation recovery is multiplied by `1 + value` (not below 0), applied after all other recovery terms. There is still no recovery during combat.
- `supply_combat_penalties_on_core_factor`: when fighting in a home core state, the out-of-supply combat penalty is scaled by `1 + value`.
- `extra_marine_supply_grace`: additional supply grace period for marines (in hours), extending the supply grace cap from 72 hours to `72 + value`.
- `special_forces_out_of_supply_factor`: scales the out-of-supply combat penalty for special forces by `1 + value`.

In addition, `navy_org_factor` (maximum ship organisation) and `navy_fuel_consumption_factor` (ship fuel consumption) are attached to `naval_max_organisation` and `naval_ship_raw_fuel_hour_with` respectively; see [navy.md](navy.md). `navy_capital_ship_defence_factor`, `navy_screen_defence_factor` and `navy_submarine_defence_factor` are added to the defence coefficient according to ship role (`apply_naval_country_stats`, also part of the search cache key). Tests: `sim/gap_modifier_tests.rs`.

<a id="軍團能力修正引擎規則2026-10-26"></a>

## Corps Ability Modifiers (engine rule, 2026-10-26)

The modifier keys used by these abilities are attached to the engine's existing mechanisms. The value is the sum of each ability's effective strength, weighted by scope (for the same ability, only the strongest effective scope is counted, once).

| Modifier key | Rule |
| --- | --- |
| `dont_lose_dig_in_on_attack` | Entrenchment is not cleared when attacking an enemy province; ordinary movement still clears it |
| `dig_in_speed` | Adds this many entrenchment points per day (the local documentation lists it as an integer), not exceeding the cap |
| `planning_decay_rate_factor` | The daily decay of the planning bonus is multiplied by (1 + value) |
| `org_loss_when_moving` | The hourly organisation loss while marching is multiplied by (1 + value) |
| `no_supply_grace`, one-off effect `supply_units` | For this many hours from activation, units in scope count as supplied; the longer of the two is used |
| `heat_attrition_factor` | The engine has no heat attrition; instead, the desert-heat penalty on organisation recovery is multiplied by (1 + value) |
| `attrition` | Province and occupation attrition for units in scope is multiplied by (1 + value) |
| `war_support_reduction_on_damage` | For every 1,000 strength lost by units in scope, the home country's war support falls by 0.1% × value; rounded per settlement batch |
| `sickness_chance` | Daily sickness-exposure modifier for units under an assigned real army leader. Quinine and effective HQ medical support reduce the terrain sickness exposure of the units they cover; see [leader sickness](#leader-sickness) |
| `max_planning`, `max_dig_in` | Adds this value to the planning cap; adds this many points to the entrenchment cap (same calculation as the intelligence network modifier of the same name) |
| `river = { attack = x }`, `river_crossing_factor` | When attacking across a river, attack is increased by x; the existing river-crossing attack penalty is multiplied by (1 + value) |
| `fort = { attack = x }` | When attacking a province with a fort, attack is increased by x |
| `fortification_damage`, `fortification_collateral_chance` | See [land combat damage to forts](#fort-damage) below |

**Abilities that can be activated**:
- An ability can be activated if every one of its modifiers has a consumer and it has no other one-off effect: ordinary abilities with a fixed duration that cannot be cancelled, and [cancellable, open-ended abilities](#toggle-abilities).
- Abilities that require a deployed HQ check the HQ when they are activated.

<a id="toggle-abilities"></a>

### Cancellable, Open-Ended Abilities (v215)

Probing attack, line breakthrough and defence in depth (`cancelable = yes`, `duration = -1`):
- **Activate**: when activated, command points are deducted once, as for an ordinary ability (per battalion × `cost`, including reduction modifiers).
- **Ongoing**: remains in effect for as long as it is switched on.
- **Upkeep**: every 24 hours, command points are deducted again according to the battalion count at that time; if they cannot be paid, or the commander is no longer valid, it closes automatically.
- **Deactivate**: via the close bar in the GUI ability panel, `ability_cancel:<ability>` in JSON/CLI, or the `CancelArmyAbility` command; no refund. After closing it follows its `cooldown`; with no cooldown it is removed immediately.
- **AI**: does not switch these on on its own.

<a id="fort-damage"></a>

### Land Combat Damages Forts (v215)

- When attacking a province with a fort, each attacking hour has a `LAND_COMBAT_FORT_DAMAGE_CHANCE` (local value 5%) chance of knocking out one fort level.
- The chance is multiplied by the attacker's strongest (1 + `fortification_damage`) × (1 + `fortification_collateral_chance`).
- At most one level can be knocked out per province per day: the day's chance is 1 − (1 − hourly chance)^(number of attacking hours), rolled once at the end of the day.
- The level knocked out is recorded as fort damage and uses the existing repair process (the same as damage from bombing and missiles).
- This rule applies to all attacks, not only siege artillery.

<a id="river-crossing"></a>

## River Crossings and Forts (engine rule, 2026-10-26)

The following are engine rules designed in-house; they do not claim to be equivalent to the original.

- **River data**: when the map is loaded, `map/rivers.bmp` is read (8-bit indexed colour; its dimensions must match `provinces.bmp`).
  - For each pair of boundary pixels between two adjacent provinces, if either pixel has a colour index below 254, that boundary counts as having a river, and the highest colour index is recorded (`MapData::river_edges`).
  - Colour indices from `RIVER_SMALL_START_INDEX`..`RIVER_SMALL_STOP_INDEX` count as small rivers; up to `RIVER_LARGE_STOP_INDEX` they count as large rivers.
  - Rebuilt from the map and not saved. Changing the map recalculates it. If the file is missing or its size does not match, the map is treated as having no rivers, and a notice is printed once.
- **River-crossing attack**: when attacking from A into B and the A–B boundary has a river, the attacker's attack is multiplied by (1 + `RIVER_CROSSING_PENALTY` (−0.3; −0.6 for a large river) + the attacking division's `river` attack bonus), with a floor of 0.
  - When any attacker crosses the river, the defending division is multiplied by (1 + its own `river` defence bonus).
- **River-crossing movement**: when passing a boundary with a river, speed is multiplied by (1 + `RIVER_CROSSING_SPEED_PENALTY` (−0.25; −0.5 for a large river) + the division's `river` movement bonus). Rail moves are not affected.
- **Forts**: when attacking a province with a land fort, attack is multiplied after the existing fort penalty by (1 + the attacking division's `fort` attack bonus); when the defender is in a fort province, its defence is multiplied by (1 + its own `fort` defence bonus).
- **Combining unit bonuses**: the `river` and `fort` blocks combine in the same way as landing bonuses: combat battalions are averaged, and support companies add directly. Only unit definitions are read; same-named blocks in technologies are not counted.
- **Supply across rivers**: when supply flows across a boundary with a river, that step's decay is multiplied by (1 + `SUPPLY_FLOW_PENALTY_CROSSING_RIVERS` (0.2)).

<a id="land-fire-allocation"></a>

## Land Fire Allocation (engine rule, 2026-10-25)

Every hour, in each battle, each attacking front-line division allocates its attacks among the enemy front-line divisions according to a "threat score". This replaces the earlier method, which summed all attacks and split the total evenly among the divisions:

- Effective attack `a = soft attack × (1 − target hardness) + hard attack × target hardness` (using the target's own hardness).
- Score `a × piercing modifier × (1 + 0.5 × (1 − target organisation ratio))`; when the target's armour is higher than the attacking division's piercing, the piercing modifier is 0.5.
- Attacks are allocated in proportion to score. A single target receives at most 60% of the division's attack; any excess is redistributed according to the scores of the remaining targets (split evenly if all are zero). With only one target, it receives everything.
- Tactic and damage bonuses are still applied in their original proportions. The defence/breakthrough absorption, hit, dice and piercing damage for each target afterwards follow the native defines path. Attacker attribution for peacetime combat credit now follows the actual allocation.

The three constants `land_target_armor_penalty` (0.5), `land_target_low_org_bonus` (0.5) and `land_target_focus_cap` (0.6) are engine rules (approved by the user on 2026-10-25) and have no native define. Results are accumulated in a fixed order and do not use random numbers.

<a id="super-heavy-support"></a>

## Super-Heavy Armour Support Companies and Stationary Supply Grace

In v163, bit 10 `super_heavy_armor` is appended to the existing `support_extra: u16`; the identities of the original bits 0–9 are unchanged. The limit of five support slots is unchanged, and the GUI's 14th option and the player's template/recruitment entry use the same identity. Legal support bits from v118–162 are still read at their original values; writing bit 10 back to an older version is explicitly rejected, and an old save is never inferred to contain a super-heavy company.

The original `common/units/super_heavy_armor.txt` specifies a support group, not regiment-level, width 0, 500 men, 20 `super_heavy_tank_chassis`, 180 days of training, organisation 10, HP 2, supply 0.4 and suppression 2.5; terrain modifiers such as −25% attack and −30% movement in forest are stacked per support company. The equipment attack/defence penalty lines are comments in the original file and cannot be treated as valid modifiers. `super_heavy_tank` in `common/technologies/armor.txt` and `super_heavy_tank_chassis` in `common/technologies/NSB_armor.txt` both declare that they unlock this company; actual enablement is decided by the loaded technologies and research state. The support identity takes part in template cost, width/combat/terrain, supply, fuel and the allocation of named tanks. Its 20-vehicle chassis uses the existing tank stockpile slots, but requires the named super-heavy chassis family; anonymous tanks or heavy tanks cannot substitute. Fuel comes from the models actually allocated; no fixed fuel constant is invented for the company itself.

Stationary divisions at full organisation previously skipped the hourly update whenever `supply>0`, and partial supply and grace time not yet fully used were also skipped. Now the fast path is taken only when the supply ratio is full, `supply_lack=0`, and the grace hours have reached the current `SUPPLY_GRACE` cap; in all other cases the original hourly formula consumes or recovers. `SUPPLY_GRACE` and `ARMY_MAX_SUPPLY_RATIO_GAIN_PER_HOUR` in the original `common/defines/00_defines.lua` determine the cap and the recovery rate when supply is short. No speculative trigger rule for the marines' extra grace has been introduced.

For the current version and validation scope, see [current status](current-status.md); each section states its rules, operation and explicit limits. A format version marks the migration starting point; historical test results are not treated as current acceptance.

- [Land combat: implemented battle rules](#land-combat)
- [Planning modifiers from country and doctrine](#planning-country-modifiers)
- Leader active abilities
- [Province supply consumption and equipment attrition](#province-consumption-attrition)
- [Doctrine mastery from unit sources](#unit-doctrine-mastery)
- [Army exercises: out-of-fuel experience rule](#army-exercise)
- [Army battalion types and support companies, vertical slice](#army-units-20261005)
- [Super-heavy armour support companies and stationary supply grace](#super-heavy-support)
- [Special forces and light infantry battalion basics](#special-forces)
- [More support companies](#support-companies)
- [Cell-by-cell line template layout](#template-layout)
- [Equipment-family line battalions](#line-battalions-families)
- [Battle capture and reserve reinforcement](#battle-capture-reserves)
- [Template armour classes](#armor-classes)
- [Self-propelled artillery and tank destroyers](#armor-roles)
- [Mixed armour family allocation](#mixed-armor)
- [Template designer battalion slots and equipment requirements](#gui-battalion-grid)
- [Template designer support companies](#gui-support-companies)
- [Tactics catalogue, selection, counters and modifiers](#land-tactics)
- [Military runtime integration](#military-runtime)
- [Light tank reconnaissance and historical models](#light-tank-recon)
- [Recruitment command rejection and colonial queues](#recruitment-command-transactions)

<a id="railway-guns"></a>

## Railway Guns (engine rule, save v228, 2026-11-14)

Railway guns are a separate division kind (`DivisionKind::RailwayGun`), not a range bonus. Like ordinary units, they enter the existing land-combat flow and are resolved with the same damage, organisation, terrain and supply rules. The values are self-designed; see `crates/core/src/sim/land/railway_guns.rs`.

| Item | Rule |
| --- | --- |
| Organisation | Placing `railway_gun` or `super_heavy_railway_gun` (data sub-units) in a template layout makes it a railway gun division; each gun needs 1 `railway_gun_equipment` (`super_heavy_railway_gun_equipment` for the heavy version), drawn from its own 17th army stockpile slot and production line |
| Combat values | Soft attack = the equipment's `railway_gun_attack` × 3 (standard gun 25 → 75); hard attack is half of soft attack; piercing 20; HP 40 per gun (60 for heavy), organisation 25, width 3 per gun, defence 10 per gun, no breakthrough and no armour |
| Range | Same as ordinary units: attacks adjacent enemy provinces from the province it is in |
| Movement | Can only move between provinces connected to the rail network at both ends, at train speed; it cannot move anywhere else |
| Modifier | `railway_gun_bombardment_factor` multiplies that country's railway gun soft and hard attack by `1 + value` |
| Target side | If either side has railway guns at the front in a battle, all of the other side's divisions get −10% defence and only half the entrenchment bonus; this does not stack with the number of guns, and it disappears in any hour without railway guns |
| Counter-play | In combat, railway guns are front-line units, and enemy CAS and attacks hit them like ordinary units; their defence and HP are both very low |
| Setup | After each move, 24 hours (`RAILWAY_GUN_SETUP_HOURS`) are needed before it can fire again; stored in the division data (save v228) |
| AI | When at war with at least 20 divisions, one gun is needed per 50 divisions (up to 5 guns). After research unlocks the model, one production line is opened; when finished guns are available, they are recruited with the ordinary create-template and recruit commands. Checked every 7 days; the player's country is not affected |

Not yet done: the residual penalty after bombardment stops (organisation already does not recover in combat, so a separate "halved recovery" was not implemented); the AI only recruits standard railway guns, not heavy ones.

<a id="front-segments"></a>

## Fronts Across a Corridor (engine rule, 2026-11-26)

A player front order spreads its divisions evenly along the owner's border with the enemy, and re-spreads them daily as the border moves. The border can fall apart into stretches that the owner's own land does not connect: an exclave such as East Prussia beyond the Polish corridor, or a pocket. Such a front is held stretch by stretch:

- The provinces the owner controls are split into connected stretches over the owner's own land.
- A division takes a place only on the stretch of border it can reach over its own land, spread along that stretch as before.
- A division that stands where no stretch is reachable (cut off, or on land it does not control) keeps the whole line, as before this rule.

Before this rule, one sorted line ran over both stretches. Divisions from the mainland were sent to the exclave's border and fought their way through enemy land, ending up out of supply. On the installed data the German player route against Poland (`cli::tests::real_data_route_germany_collapses_poland_through_the_line_shell`) lost every division this way by day 440; with the rule Poland capitulates on day 253. The synthetic regression is `front_holds_an_exclave_with_its_own_divisions_and_the_mainland_with_the_rest`. AI divisions do not use front orders and are unaffected.

<a id="recruitment-command-transactions"></a>

## Recruitment Command Rejection and Colonial Queues

The v140 working tree completes the [player JSON recruitment / template entry](player.md#player-recruitment-templates). It reuses the current technology, army XP, special forces cap, 5×5 column grid, up to five support types, and the manpower and equipment conversion rules; the remaining original units and the full template-group rules are still subject to the limits in each section. The new copy-template command keeps the full layout and the support and model priority/blacklist policy, and obtains a new stable ID. Old quantity-based templates are arranged only in the query draft; querying does not change historical positions or consume XP.

Before changing `recruit_manual` or creating a colonial template copy, the core `Recruit`/`RecruitColonial` completes the quantity, special forces cap and new-ID capacity/conflict checks. Rejections for zero quantity, a full queue or exceeding the special forces cap leave no copy and do not change the recruitment mode; over-quantity JSON is explicitly rejected, and the existing remaining-capacity truncation rule of the core/CLI is kept.

Continuous training groups include the template index, priority, deployment state and `colonial_from`. Increasing or decreasing only accepts the start of a complete group, and the CLI and player JSON use the same grouping method. Changing priority or location alone may select part of a group, but may not mix templates or colonial sources, and an out-of-range selection is no longer partially applied. New divisions inherit the source and settings, and reset the manpower, equipment and training progress already received. Cancelling or reducing first checks named-equipment refunds on a temporary stockpile, then checks the manpower additions for the suzerain and its vassals; any capacity overflow keeps the original queue and resources, so that vassal refunds are not discarded by saturating arithmetic.

<a id="land-combat"></a>

## Land combat: implemented battle rules

This document records the land-combat implementation and its approximations.
Current coverage gaps are maintained in the [parity report](data.md#historical-inventory).

Replaces the province "pressure" model with the battle rules, computed so
that it runs in parallel and gives the same result for any thread count.

<a id="land-combat-rules-from-commondefines00_defineslua-nmilitary"></a>

### Rules (from `common/defines/00_defines.lua`, NMilitary)

The constants below are read into `Defines` (`crates/core/src/defines.rs`); the numbers
shown are the defaults used when a key is missing. `aoww defines` shows
what an installation actually provides.

- A battle happens in a defending province. Defenders are the controller's
  divisions there; attackers are enemy divisions in neighbouring provinces
  that target it. Each division's combat width comes from its sub-units.
  The frontage is the terrain's `combat_width`, plus `combat_support_width`
  for each extra attacking direction. Divisions beyond the frontage wait in
  reserve and do not fight.
- Every hour, each fighting division makes
  `soft_attack * (1 - enemy_hardness) + hard_attack * enemy_hardness` attacks,
  spread over the enemy's fighting divisions.
- A target absorbs attacks up to its defence (as a defender) or its
  breakthrough (as an attacker). Absorbed attacks miss
  `BASE_CHANCE_TO_AVOID_HIT` (90) percent of the time; the rest miss
  `CHANCE_TO_AVOID_HIT_AT_NO_DEF` (60) percent of the time.
- A hit deals strength damage `LAND_COMBAT_STR_DICE_SIZE` (2) and
  organisation damage `LAND_COMBAT_ORG_DICE_SIZE` (4), times
  `LAND_COMBAT_STR_DAMAGE_MODIFIER` (0.060) and
  `LAND_COMBAT_ORG_DAMAGE_MODIFIER` (0.053). The engine uses the dice's
  expected value ((n + 1) / 2) instead of rolling.
- Native `PIERCING_THRESHOLDS` / `PIERCING_THRESHOLD_DAMAGE_VALUES` now scale
  strength and organisation damage: piercing/armour ratios at least
  1.0 / 0.75 / 0.5 / 0 receive 1.0 / 0.8 / 0.65 / 0.5 damage. These bands
  replace binary deflection; they do not multiply the legacy 0.5 again.
  Zero armour receives full damage. Both arrays absent retains the legacy
  `LAND_COMBAT_STR/ORG_ARMOR_DEFLECTION_FACTOR` fallback (0.5); malformed
  present arrays fail loading. This change is not yet compiled or tested.
  If the attacker's armour exceeds the target's piercing, replacement dice
  sizes apply (`LAND_COMBAT_STR/ORG_ARMOR_ON_SOFT_DICE_SIZE`: 2 and 6),
  rather than adding a second die. Native STR mean stays 1.5; ORG mean
  changes from 2.5 to 3.5. This correction is also pending consolidated tests.
- Stacking (`COMBAT_STACKING_START` 5, `COMBAT_STACKING_EXTRA` 3 per extra
  direction, `COMBAT_STACKING_PENALTY` -2% per division beyond) and frontage
  overflow (`COMBAT_OVER_WIDTH_PENALTY` -1% per 1% over, at most
  `COMBAT_OVER_WIDTH_PENALTY_MAX` -33%).
- Modifiers: entrenchment (`DIG_IN_FACTOR` 0.02 per level), forts, terrain
  per unit, supply shortage (`COMBAT_SUPPLY_LACK_*`), weather, air superiority, CAS,
  shore bombardment, technology and ideas.
- A division with no organisation left leaves the battle and retreats. The
  province falls when no defender has organisation left and attackers
  remain; the attackers then advance into it.

<a id="land-combat-division-numbers"></a>

### Division numbers

Taken from the template (sub-unit and equipment files, the country's
researched equipment): maximum organisation (average over battalions), HP
(sum of `max_strength`), soft and hard attack, defence, breakthrough,
hardness, armour, piercing and width. `Division::org` and `Division::strength`
stay fractions of `FULL`, scaled by these maxima.

Aggregation follows the game (wiki "Land units", `common/defines`): attack,
defence and breakthrough are sums; organisation is the average over all
battalions and companies; armour and piercing are `ARMOR_VS_AVERAGE` /
`PEN_VS_AVERAGE` (0.4) of the best battalion plus the rest of the average;
hardness is the average of the line battalions only (support companies do not
count); terrain modifiers average over the line battalions while support
companies' modifiers add. Not done: division speed is still a fixed table per
kind, not the slowest battalion's (the sub-unit `maximum_speed` values in the
unit files are not km/h and their use is not documented).

<a id="land-combat-planning"></a>

### Planning

Planning (Windows continuation, 2026-09-30): a stationary division on its
drawn front with an attached offensive line/spearhead prepares before execution.
Moving or fighting divisions consume planning instead of gaining it. Rates
come from `PLANNING_GAIN`, `PLANNING_DECAY`, `PLAYER_ORDER_PLANNING_DECAY`,
and `PLANNING_MAX` in `game-data/common/defines/00_defines.lua`: 2% gain,
1% normal decay, 3% direct human move-order decay, 30% base cap. Existing
general planning skill bonuses still apply. Legacy front orders also prepare
while stationary. Combat participation uses the same province-level summary
as commander experience, so it is an approximation; HQ communication scaling,
field-marshal planning modifiers and exact hourly participation remain open.
Country ideas/advisor ideas and selected grand doctrines now contribute
`planning_speed` to daily gain alongside the general skill modifier, and
`max_planning` as additional percentage points of the ceiling. Unlocked base
doctrine modifiers are used; unearned milestone rewards are excluded.
`mods` and `divisions` expose the country modifiers and division preparation
in the CLI. See [the implementation record](land.md#planning-country-modifiers)
for local data sources, save restoration, and remaining modifier gaps.
Stopping a drawn plan cancels its current division routes; deleting a front
removes all of its chained advances, while deleting an intermediate advance
reconnects its children to its parent. Save format remains v63.

<a id="land-combat-parallel-execution"></a>

### Parallel execution

- Phase 1 (per front province, parallel): resolve the battle from the state
  at the start of the hour, which is read only. Damage to each division is
  added into per-division accumulators with integer atomics. Addition is
  order-independent, so the result is deterministic. The controller flip is
  written to the next hour's buffer, as before.
- Phase 2 (per division, parallel): each division applies its own
  accumulated damage, recovers organisation, retreats or moves.
- Participants are found through a per-province index of divisions. In combat
  hours it is rebuilt only after divisions have moved or died; quiet hours
  skip the rebuild.

<a id="planning-country-modifiers"></a>

## Planning Modifiers from Country and Doctrine

This round wires in two original modifier keys: `planning_speed` and `max_planning`. Previously they were loaded into the national spirit and doctrine definitions, but the country modifier aggregation and the daily planning update did not consume these values.

- `planning_speed`: modifiers from the national spirit, advisor ideas and the selected doctrine are added together, and act alongside the leader skill speed bonus on the base daily preparation amount.
- `max_planning`: percentage points that raise the planning cap, stacked on the base cap and the percentage points from leader skills.
- Preparation speed and cap are each floored at zero, and are limited to the representable range of the existing per-division planning field.
- Whether a division can prepare, whether it decays while moving or fighting, and the extra decay from direct player moves follow the existing rules. Planning bonuses continue to feed into the land attack calculation.

Local basis: `PLANNING_GAIN`/`PLANNING_MAX` in `common/defines/00_defines.lua` and the skill modifiers in `common/unit_leader/00_planning_skills.txt`; `FRA_protected_by_the_maginot_line` in France's `common/ideas/france.txt` provides `max_planning = 0.25` and `planning_speed = -0.25`; `new_mobile_warfare` in `common/doctrines/grand_doctrines/land_grand_doctrines.txt` provides `planning_speed = 0.20`. The stacking method is consistent with the existing country modifier aggregation and the leader skill model; it was not checked point by point against the original executable. The wiki returned 401 during this round's access and was not used as a basis for any new formula.

The CLI `mods` command outputs the country planning modifiers, and `divisions` outputs each division's `planning` percentage. The save remains v63: it stores the existing spirit/doctrine and per-division preparation values, and on load the derived modifiers are re-aggregated.

Regression coverage includes synthetic spirit and doctrine stacking, France's real spirit, Germany's real Mobile Warfare doctrine, positive and negative boundaries, the planning cap, save restoration, and daily preparation after loading. The earlier real-Germany assertion, which considered only base preparation, was changed to include that country's real modifiers; separate doctrine cases isolate the existing spirit so that each source is verified on its own.

While wiring this in, it was found that the doctrine loader unconditionally merged the flat modifiers of all milestones into the base effect. For example, Mobile Warfare's base preparation speed is +20%, and two locked milestones added a further +10% and +20%, so the old loader produced +50%. That early-award behaviour has been removed, and the explicit `modifiers = { … }` base-effect block is now connected according to the local `_documentation.md`. Milestone progress and unlock rewards are not yet modelled, and this round does not claim they are complete. The parsing regression also checks that locked attack modifiers are not granted.

This round implements only the two keys above. `max_planning_factor`, field-marshal planning skills, HQ communication distance and exact per-division engagement timing remain for later; current engagement judgement continues to use the province-level summary.

<a id="province-consumption-attrition"></a>

## Province Supply Consumption and Equipment Attrition

Static modifiers saved by explicit `add_province_modifier` are now connected to `supply_consumption_factor` and `attrition`. The original basis is `common/modifiers/00_static_modifiers.txt`: `weather_extreme_hot` applies to provinces with a consumption modifier of +50%; `weather_mud` has `attrition = 0.7`. `flooded`'s `supply_factor = -0.40` belongs to supply modifiers and was not treated as a consumption modifier.

The daily supply calculation multiplies the base need of each land division stationed in a province by `max(0, 1 + sum of that province's consumption modifiers)`; foreign and domestic garrisons use the same province modifiers, and divisions in sea transport are excluded. Need continues to be stored in hundredths of a supply point; the supply ratio for zero need is 100%. The air-transport budget is allocated by the same consumption need, so that regional need and airdrop allocation use the same standard. Existing template need already includes the technology/unit modifiers it supports, and this round did not change those rules.

`crates/core/src/sim/province_attrition.rs` runs after the 24-hour land movement. Before each hour starts, the ordered `attrition` totals are frozen by province; each division's own buffer accumulates the positive attrition rate at its **actual position in that hour**, including stationary garrisons, and excludes divisions at sea. Settlement calls the existing equipment-shortage and named-batch interfaces, with expected count `accumulated hourly attrition rate × ATTRITION_EQUIPMENT_LOSS_CHANCE × existing count × (1 − reliability)`. Named equipment reads its own effective design attributes; anonymous equipment reads the researched representative model from the template need, and the maintenance-company reliability rules follow the exercise model. The independent deterministic rounding seed is made up of the date, division ID, equipment category and model, and does not share draws with exercise attrition. Equipment shortages reduce later combat capability; the losses do not deduct manpower, strength, experience, national stockpile or captured stock.

This is an attrition interpretation that reuses the existing exercise formula. Daily settlement estimates from the counts still held at the end of the day; it does not reduce each named batch hour by hour, and it does not automatically convert weather conditions into these explicit static modifiers. `winter_attrition`, `heat_attrition`, `truck_attrition_factor`, `supply_factor` and the exact original combination with other attrition sources remain for later; full weather or supply parity is not claimed.

No new World persistence fields were added. Explicit province modifiers keep their v126 save format and equipment shortages keep v76; hourly exposure buffers are used only within the same day's thread queue and are rebuilt at save boundaries. The dedicated tests with the `land` prefix cover consumption stacking and location/foreign-garrison semantics, independent equipment attrition with the v135 legacy-format round trip, invalid exposure and sea exclusion, 1-thread and 4-thread consistency for the garrison's actual hourly loop, and reliability losses for the original static keys and named tank batches.

<a id="unit-doctrine-mastery"></a>

## Doctrine Mastery from Unit Sources

`crates/core/src/sim/land/unit_doctrine_mastery.rs` connects real land-combat exposure and existing exercise eligibility to doctrine mastery. In the hourly combat phase, the hours each division actually took part in are recorded by division ID. Exercises use divisions that actually trained that day, 24 hours per division. Abstract border combat records 24 hours only when both sides have troops, for the participating divisions within the entered width; divisions already reserved on the ordinary front are excluded to avoid double-counting on the same day. The latter is still an approximation of the daily summary and the combat-reservation rules. Gains go only to the effective track of the country's current grand-strategy doctrine; v138 moves empty and completed tracks into the bank. When a track's `active` condition is unknown or false, gains and bank use stop, and sub-doctrines of that track cannot be newly selected.

The original `common/doctrines/tracks/_documentation.md` defines `mastery`'s `multiplier`, `sub_units`, `categories` and `equipment`; `subdoctrines/_documentation.md` states that a sub-doctrine's `mastery` **fully replaces** the track rule. These fields and the multi-track sub-doctrine lists are now loaded, and matched by the manpower contribution of the battalion/support units in the actual template; multiple filters are a union, and the same battalion is not counted twice. Equipment categories are evaluated through the variant/parent/archetype inheritance of the equipment `type`; types are not guessed from names. If the unit itself is unknown, its contribution is zero. Special-forces sub-doctrines contribute through their own unit categories, and unless `allow_in_multiple_tracks = yes` is declared they cannot be selected in more than one track at the same time.

The local `NDoctrines` definitions are `BASE_MASTERY_GAIN_TARGET_MANPOWER = 100000`, `TRAINING_MASTERY_GAIN_FACTOR = 0.1` and `MAX_MONTHLY_MASTERY_GAIN = 40`. The file does not give the full curve used by the executable, so this round uses an explicit engine estimate: effective manpower M = matched battalion manpower × current division strength ratio × combat hours / 24 × track multiplier; exercises are further multiplied by 0.1. Let x = M / 100000; the monthly rate is `40 × x / 2` (x ≤ 1) or `40 × x / (1 + x)` (x > 1). The first part is linear, with diminishing returns above the target, asymptotic but never exceeding the monthly cap; it is then converted to a daily rate using the actual days of each month in the game calendar (no leap years). Current division strength is the value at daily settlement; the live manpower of each battalion is not snapshotted hour by hour, and a fully destroyed unit makes no contribution on its final day.

For each country and track, all land, exercise and border sources for the day first accumulate their effective manpower, and then pay the difference between the new curve result and the amount already paid, so that no source earns a full day's gain again. The v138 air and naval sources share this table. Mastery keeps one-thousandth storage precision and rounds down; very small daily gains may fall below the storage precision. The original `MIN_MASTERY_GAIN_PER_DAY` provides a minimum daily gain when there is any contribution, still subject to the original monthly cap; locally it is 0. Military attachés additionally earn unit-source gains for the same-named track according to the local `MILITARY_ATTACHE_MASTERY_TRANSFER_FACTOR = 0.1`; sharing uses the difference before and after the cumulative gain, so splitting the day's sources does not repeatedly round upward. Script `add_mastery` and attaché shares received are not counted as unit sources and are not forwarded again; see [military attachés](country.md#military-attaches).

v136 saves a minimal daily cumulative `UnitMasteryDaily` (date, country, track, effective manpower in millionths and paid mastery in thousandths). Writing to an older format is rejected while a current-day cumulative exists; the older format reads as empty. On load, the country, track, unique ordered keys, date, contributions and curve-paid values are validated; an expired daily cumulative is treated as semantically empty and cleared, and the checksum folds in only the non-empty current-day data. Actual doctrine progress and rewards still use the original v64 state, and already unlocked rewards are not granted again.

In v138, `crates/core/src/sim/branch_doctrine_mastery.rs` takes the actual aircraft service batch before air losses are applied, and prepares contributions from the original inherited manpower of the real model, the equipment type determined by its modules, the actual number of sorties and the track multiplier; contributions are paid only for theatres the settlement accepts. Anonymous legacy batches keep the existing representative-model selection, so they remain an approximation of the model mix. Naval units read manpower and category by real ShipId, the current complete ship design and the real fleet position; dynamic designs and frozen MIO use the unified service-design helper. Crew is prepared before each hour of actual combat, and after a ship result is accepted it is paid for that hour; non-combat naval missions in the same hour exclude areas where combat has already been paid. Original values: Patrol 0.2, Strike Force 0.05, Convoy Raiding 0.3, Convoy Escort 0.2, Naval Invasion Support 0. Mine-laying, minesweeping, training and other missions in the original arrays still have no actual mission entry and cannot be regarded as running.

The bank is kept per current country/grand/track. An empty or completed track puts new gains into reserve at the original `MASTERY_BANK_CONVERSION_RATE = 0.25`, up to the cap `MASTERY_BANK_MAX = 200`. The local `doctrines_l_english.yml` entries `MASTERY_BANK_EXPLANATION_FULL/EMPTY` and `MASTERY_INITIAL_FROM_RESERVE` explicitly correspond to the reserve for completed and empty tracks and to the initial mastery at selection. The sub-one-thousandth remainder of a split source is kept as millionths, so the 0.25 factor is not repeatedly lost; excess above the cap is discarded. Selecting a sub-doctrine automatically applies the reserve to unfinished rewards, and the public `UseDoctrineMasteryBank` command can also claim the available reserve. The full validation runs before any deduction; actual rewards, milestones and script effects go through the existing doctrine unlock path, so completed rewards are not executed twice. Switching grand clears its invalid bank, while the history list of completed sub-doctrines is still kept. The official [2025-09-30 Doctrine dev log](https://store.steampowered.com/news/posts/?appids=394360&enddate=1763557447&feed=steam_community_announcements) explains the reserve for empty/completed tracks and the progress reset when switching grand, and confirms that gains diminish once combat manpower exceeds a threshold; it does not publish the numerical curve.

Mastery gain reads the four-level generated keys of folder/grand/subdoctrine/track in the original `_documentation.md`, as well as the aliases `land_mastery_gain_factor`, `air_mastery_gain_factor` and `naval_mastery_gain_factor` that the original content actually uses. Variable expressions from national focus ideas, doctrine and earned rewards, advisor/leader traits, event decisions and related dynamic modifiers are added at their current values; when a dynamic enable or variable is unknown, gains for that track stop and are not guessed as zero. Gain applies only to new natural gain increments; shares received and ordinary script grants do not become new natural sources. `add_mastery` iterates over all valid tracks matching the filters according to the original `effects_documentation.md`, and empty tracks can also obtain reserve; the amount can read variables, and unknown filters, non-integer or negative ordinals are rejected before any grant. `add_daily_mastery` and `add_mastery_bonus` support the original folder/grand/sub/track/ordinal filters, names and exclusive expiry dates; the daily flat addition runs once per day according to the saved last_day, and the bonus is re-evaluated immediately when it expires or the sub-doctrine changes. The naval folder reads `naval` from the content and is not inferred from the file name `sea_grand_doctrines.txt` as `sea`.

v138 saves the bank (including remainders) and temporary effects. A non-empty state is rejected when writing v137 or older, and older formats read as empty by default. The existing `UnitMasteryDaily` still stores the raw curve gain and does not write live modifiers into the original budget; v138 validates the minimum gain, the old writer validates the old curve, and the new minimum-gain cache cannot be silently written as an older format. Bank references/ordering/cap/remainders, effect-filter references, finiteness and dates, and the final World state must all pass read/write validation; the checksum includes only meaningful state.

Full target 24 is still incomplete: the exact original manpower curve; the actual sharing by HQ/front-theatre commanders (although the original 0.01 per point of attack/defence skill has been read); the experience of air wings and ships themselves; training caps and full consumable eligibility; and the remaining non-combat mission sources still need to be added. v141–v142 have connected the national experience for air and naval training missions and some formulas; see [current status](current-status.md). The above curves and the army daily summary have not been checked against the original on real hardware; air combat currently accepted by the air connection has not yet been shown to fully cover real missions without air combat, such as CAS and strategic bombing. `mastery` retains the army loading/matching/raw daily budget and the non-recursive attaché evidence; the new dedicated `mastery` checks cover real bank consumption, gain/dynamic scripts, save continuation, original crew/arrays, and actual air and naval settlement calls. Whether the tests were run and what they showed is recorded in this round's concentrated validation record; the presence of source code does not mean the whole item is complete.

<a id="army-exercise"></a>

## Army Exercises: Out-of-Fuel Experience Rule

> Later B3c connected exercise equipment attrition and reliability; see [exercise equipment attrition](equipment.md#exercise-attrition). The statement below, "automatic reliability exercise attrition is not yet enabled", is a record from the B3a stage.

This batch fixes the experience settlement for exercises by deployed units; it does not include equipment reliability attrition.

<a id="army-exercise-规则与修复"></a>

### Rules and Fix

In the installed `game-data/common/defines/00_defines.lua`
`NMilitary.OUT_OF_FUEL_TRAINING_XP_GAIN_MULT = 0.0` explicitly applies to the training experience of units that are out of fuel.
The original implementation applied this multiplier only to national army experience; armoured and motorised divisions themselves still grew at normal speed.
The same multiplier now also applies to `UNIT_EXPERIENCE_PER_TRAINING_DAY`, and is rounded to the existing precision after multiplication.

By default, when out of fuel neither type of experience grows; once fuel is restored, the existing exercise command remains in place and training continues.
Infantry and cavalry are not affected by the fuel threshold. The organisation cap, base control, movement/front-line restrictions, minimum strength and training-level cap follow the existing rules.
A custom non-zero out-of-fuel multiplier also applies to unit experience. National experience continues to use the small remainder, and no new persistent field is added.
The save format remains v75. This batch did not change air combat or fuel production/consumption formulas.

Currently fuel need is still judged by DivisionKind and out-of-fuel status is still judged by the national stockpile; per-battalion need and provincial fuel distribution are not implemented.

<a id="army-exercise-wiki"></a>

### National Experience Formula (wiki, v142)

- Contribution of each exercise division: (battalions and support companies ÷ 10) × `UNIT_EXPERIENCE_PER_TRAINING_DAY` × `TRAINING_EXPERIENCE_SCALE` (0.0015 × 62 = 0.093) × fuel factor × strength ratio ÷ smoothed division count. The national total × (1 + `experience_gain_army_factor`), capped at `TRAINING_MAX_DAILY_COUNTRY_EXP` (0.08) per day.
- Smoothed division count (the wiki's interpolated division count): each day = max(divisions present and in training, previous value + (division count − previous value) × `ARMY_COUNT_DAILY_LERP_FOR_TRAINING_XP` (0.002) − `_DECREASE_` (0.1)). It catches up immediately when the division count rises and falls slowly when it drops.
- It was previously estimated as "exercise manpower's share of the national total × 0.08"; this has been changed to the formula above. The direction of the wiki's training-time correction T is unclear, so it has not been applied.
- Save v142 stores the smoothed division count. It is a rebuildable derived value; older formats do not store it, and an old save restarts from the current division count when loaded (so writing to an older version is not rejected).
Unit experience uses the original one-ten-thousandth precision; fractional results from a non-zero multiplier are rounded per day, and no new unit-experience remainder is added.

<a id="army-units-20261005"></a>

## Army Battalion Types and Support Companies: Vertical Slice

<a id="army-units-20261005-實際資料盤點"></a>

### Inventory of Actual Data

Read-only dataset: `game-data`; the launcher shows **Operation Postern v1.19.3.0.c01a (5632)**, rawVersion `1.19.3.0`. At that time the data directory had 43 `dlc/` and 4 `integrated_dlc/` subdirectories; since 2026-11-08 they are merged into the base data.

Same scope as the engine's `units_data::load`: it scans the 45 `.txt` files in the `common/units` root directory, does not recurse into equipment/named subdirectories, and does not separately merge DLC directory overrides. The root has 158 original sub-unit definitions; by recognised army group, 54 are line identities and 68 are support identities, and the remaining 36 are naval/air/rail-related definitions. Each distinct original ID counts as one identity, including same-family role variants, HQs, `active=no` units, and units whose DLC/technology/scenario conditions are unavailable; therefore the number is not 122 independent game systems, and not all of them are recruitable.

| Scope | Data identities | Selectable in base game | Selectable in this branch | Still unsupported |
|---|---:|---:|---:|---:|
| Line | 54 | 31 | 32 | 22 |
| Support | 68 | 11 | 12 | 56 |

Being selectable does not mean every special effect has reached parity with the original. The `audit_army_units.py` of the time (removed 2026-11-07) could rebuild per-item identity/requirement/unknown-equipment diagnostics; the report includes the original source path, line numbers and the SHA-256 of each file. Data manifest SHA-256: `0dc0e6092e935a366648cc089bf34d20d72f750456fdcb0aec0606e355996c9a` (sources JSON sorted by path, sort_keys, compact separators). Local report: `target/verification/army-audit/army-unit-coverage.json`.

<a id="army-units-20261005-本輪實作"></a>

### Implementation in This Round

| Identity | Persistent location | Original requirements / training | Integration |
|---|---|---|---|
| `camelry` | Appended as line code 32; existing 1–31 unchanged | 1000 men, 150 infantry equipment, 160 days; HP 30, org 70, width 2, supply 0.10 | Explicit slots, OOB cells, recruitment, equipment need/resupply, combat profile, CLI grid and GUI tab display name |
| `mot_recon` | Appended as `support_extra` bit 8; existing 0–7 unchanged | 500 men, 40 infantry equipment, 10 support equipment, 20 trucks, 120 days; HP 2, org 20, supply 0.02, recon 1.5 | Original OOB identity, CLI `mot-recon`/`no-mot-recon`, GUI 12th support option, combat multipliers/battalion_mult, equipment cost/resupply |

All support companies combined are still capped at five. The data `same_support_type=recon` makes mounted `recon` and `mot_recon` mutually exclusive, validated again at the command boundary. Unknown support bits, missing data for a selected identity, or unknown equipment requirements are rejected, and the diagnostic can be read from the CLI or load errors. `equipment_slot` no longer guesses tanks from contains("armor")/contains("tank"); it keeps the explicit aliases for the supported chassis / legacy equipment / SPG / TD / AA / flame / amphibious; armoured cars, armoured support vehicles, helicopters and unknown tank strings remain unmapped.

`num_equipment_in_armies_k` now uses the same `equipment_costs_from` when real data exists, to avoid missing the new battalion types/support bits; empty synthetic data keeps the original formula. This also corrects the previously hard-coded cost in existing template queries, which **may change real scenario and simulation behaviour**. There is no daily runner, river or tactics formula rewrite, no new equipment stockpile slot and no AI policy change.

Movement still uses the existing division-kind and reconnaissance approximate +10% model; the original absolute speed of each unit type has not been filled in. New units use the existing technology and template rules; it is not claimed that all DLC, national scenario unlocks or `active=no` availability rules are fully implemented. Exact `camelry` OOB keeps its dependence on legal 5×5 cells; historical OOB that is invalid or lacks coordinates still uses the existing aggregate approximation.

<a id="army-units-20261005-未支援身份"></a>

### Unsupported Identities

The static inventory of v118 does not represent the current unsupported count. Camel line code 32 and mot_recon extra bit 8 are connected; v120 added an independent light_tank_recon bit 9. More special line battalions and support identities are still not fully covered; the `line-units` command of data-audit-tools can look up the local original definitions and mappings.

<a id="army-units-20261005-v118-接口與相容性"></a>

### v118 Interface and Compatibility

`DivisionTemplate.support_extra: u8 → u16`, appending only bit 8; the sub-unit count is now 44. v118 writes two support bytes; v96–117 continue to read and write the original single byte, and a new payload is not truncated to pose as an old fixture. Formats earlier than v96 keep their old migration behaviour; writing new bits or code32 to any older version is explicitly rejected at the start of the template serialiser, so there is no truncated payload that can be written.

Line code 32 requires v118; the old 1–31 can continue to use v117, and the historical armour/family gates are unchanged. The checksum appends a fold only when the new high support bits are non-empty; existing empty high bits add no fold, but this does not mean a real simulation necessarily keeps the original checksum. Tests have been written confirming that a failed save does not overwrite the original file and that a failed load does not change the live world.

Integration test risk: the 1936 ENG/FRA/GER/JAP OOB already contains `mot_recon`; after an exact load, the latest `real_world` includes bit 8, so writing to `<118` must be rejected. Existing project tests that use the latest real_world with writer_at (an older version) need an explicit base or an independent old-schema fixture, or should switch to the current version when migration is not being tested; masking or trimming new fields to pose as an old save is not allowed. This path's `companies_are_saved_in_v96_and_older_formats_have_none` was changed to an independent synthetic old-template fixture; the newly added per-version v96–117 bytes are independent hand-written payloads. The returned-casualties v96/v97 tests on this path were also changed to independent synthetic construction. That batch's historical integration used the old OOB fixture, and the validation of its 37 cases at the time is in the five-track integration results. This path has since been retired under the current version-limited policy; current tests use the current OOB directly and keep full save/load/continuation coverage for the current format.

<a id="special-forces"></a>

## Special Forces and Light Infantry Battalion Basics

<a id="special-forces-原版依据"></a>

### Original Basis

- `common/units/infantry.txt`: manpower, training time, HP, organisation, `breakthrough` multiplier, equipment requirements, terrain `attack`/`defence`/`movement`, and the `special_forces`/`can_be_parachuted`/`can_exfiltrate_from_coast` flags. Newly read: the special-forces flag, the two capability flags, and **terrain defence** (previously only attack and movement were read).
- `enable_subunits` in `common/technologies/infantry.txt`: when creating or modifying a template, adding these battalions requires the corresponding technology (the existing `newly_locked_subunit` is kept, and the list is extended to the new battalions).
- `NMilitary.SPECIAL_FORCES_CAP_BASE = 0.05`, `SPECIAL_FORCES_CAP_MIN = 24`. Cap = max(24, 5% × number of non-special battalions). Wiki (`Special_forces`): special-forces battalions cannot be trained, reorganised, have a template changed, or have a template edited in a way that takes them over the cap.
- `common/units/engineer.txt` and similar files: the terrain `defence` of support companies (for example, engineers +25% in forest, jungle and swamp, and +10% in hills) now also enters combat.
- `regiments = { unit = { x y } }` in the 1936 `history/units/*.txt` files: the grid positions of the original file are preserved.

<a id="special-forces-实现"></a>

### Implementation

- **Template model**: line-cell codes 14–22 are the nine battalion types above (`DivisionTemplate::LINE_NAMES`). These battalions **exist only in the explicit cell-by-cell layout** and have no summary field; manpower, equipment, training time, combat attributes and technology checks are all computed through `sub_units()`, the same as for other battalions.
- **Opening OOB**: `template_from_oob_with_units`. When a template contains these battalions, every battalion has `x`/`y`, and all of them fit into the 5×5 layout (battalions in the same column share a branch), an explicit layout is generated from the original file positions (German `Gebirgs-Brigade`, Italian `Divisione Alpina`, etc.); otherwise the old aggregate approximation is kept (special-forces battalions count as infantry). Result: mountain battalions have an equipment need of 140 rather than 100, 120 days of training, and a mountain bonus.
- **Combat**: `TemplateCombat.terrain_defense` (the percentage for each terrain; line battalions are averaged and the sum of support companies is added, using the same algorithm as `terrain_attack`). A defender in its own province's terrain gets higher defence accordingly (`combat.rs`). **This applies to all templates**: standard infantry divisions get +25% in forest/jungle/swamp and +10% in hills from their engineer companies. Terrain `movement` is still not used.
- **Cap**: `World::special_forces_use/special_forces_cap_for/special_forces_change_allowed`. Counts every sub-unit in all of the country's active divisions (strength > 0) and in training queues; each battalion or support company counts once. `special_forces = yes` counts as special forces; the rest count as non-special. Rejected: `Recruit`, `ResizeTrainingRun` increases, `UpdateTemplate` (counted by the divisions and queues using that template), and `convert_divisions`. A non-positive increase (shrinking, or without special forces) is always allowed; a country already over the limit may still make changes that do not increase special forces.
- **v159 national capacity**: consumes the actual research, national spirits, and the `special_forces_cap`, `special_forces_min` and `special_forces_cap_flat` aggregated from existing advisors/leaders and doctrines. The original `improved_special_forces` in `infantry.txt` provides a capacity multiplier of +0.10; `grand_battleplan_army_spirit` in `army_spirits.txt` provides a flat +24. Current capacity is `floor(max(non-special battalions × original base × max(0, 1 + cap), max(0, original minimum + min)) + flat)`, with the final limit non-negative. **Adding flat after the max is an engine derivation**; the original definitions state that multipliers and minimums can be modified by national effects, but do not publish a closed-source combination formula. Eligibility and the CLI/player recruitment queries use the same owning-country helper; spirit additions and removals take effect immediately. The `special_forces_cap` without national modifiers is kept as the base numerical helper.
- **CLI**: `special-forces` (usage, cap, special-forces technology status); `template needs N` adds manpower, training days and the special-forces battalion count; `recruit` gives a clear reason when the limit is exceeded. `template new/cells/layout` directly accept the new unit names.
- **Save v77**: only widens the valid range of layout codes. All old formats (v73–v76) remain readable; old templates do not contain these battalions, and positions are not back-inferred; formats before v77 reject writing layouts that contain these battalions. The fixed fixture payload bytes are unchanged (the header is changed to 77).

<a id="special-forces-近似与未完成"></a>

### Approximations and Open Items

- The three national capacity modifiers are consumed, but there is still no original in-game evidence for the exact combination, or for whether support companies should enter the non-special base; currently all non-special sub-units are counted.
- The `amphibious` attack/defence of marines and support companies has entered actual landing combat; see [landing modifiers](navy.md#amphibious-landing). Paratroopers' whole-division airborne eligibility is validated battalion by battalion and company by company; see [paradrop](air.md#paradrop). The complete rules for `marine_commando` coastal extraction and terrain `movement` are still unfinished, so a unit flag alone cannot be used to declare the loop closed.
- The GUI keeps the explicit layout, and the aggregate edit entry already refuses to clear these cells; full branch and DLC differences, original layout restrictions and capacity comparisons still need final validation.
- Templates such as Gebirgs in old saves are still aggregate approximations (counted as infantry).

<a id="support-companies"></a>

## More Support Companies

<a id="support-companies-做了什么"></a>

### What Was Done

- Templates gain `support_extra` (u16, one bit per company type): **anti-tank (`anti_tank`), anti-air (`anti_air`), field hospital (`field_hospital`), logistics (`logistics_company`), maintenance (`maintenance_company`), signals (`signal_company`), military police (`military_police`), rocket artillery (`rocket_artillery`)**.

- 1936 starting templates now carry these companies (military police, signals, anti-tank, etc.) according to the names in the unit files, instead of ignoring them; when a name matches exactly, it is no longer mistaken for support artillery.
- Technology unlocks follow the original rules (newly added companies cannot be added while locked). The experience cost of adding a company is calculated per support slot, one per type.
- The base consumption reduction of a logistics company is 10% of the whole division's supply. Researching Logistics Company II, III and IV adds a further 10 percentage points each, per the original technology definitions, cumulatively 20%, 30% and 40%. Completing the research automatically refreshes the template values; templates without a logistics company do not get this reduction. The unit's own `supply_consumption` modifier and the division-wide `supply_consumption_factor` are stored and settled separately.
- New command-line parameters for `template new/edit`: `at` (anti-tank), `aa` (anti-air), `hosp`, `log`, `maint`, `sig`, `mp`, `rocket`; prefix `no-` to remove.
- The GUI template designer supports adding and removing the 14 current support options (including v163 super-heavy armour support), with technology locks and the five-slot limit; see [GUI operation and acceptance record](land.md#gui-support-companies).
- Save v96 appends `support_extra`. Older formats do not have this field: when an old save is read, templates do not carry these companies; when an older format is written, the field is not included (starting templates all carry them, so writing cannot be rejected).

<a id="support-companies-整师效果存档-v97"></a>

### Whole-Division Effects (save v97)

Six whole-division factors are read from the definitions of the support companies themselves in `common/units`, and from the per-level upgrades that `technologies/support.txt` gives companies by name (refreshed automatically after research). Companies in the same template add their factors together. If a modifier falls on a whole class of line battalions (for example, a doctrine's `experience_loss_factor` for `category_all_infantry`), it is applied once per division, not repeated per battalion. The results go into the template's combat values (`TemplateCombat.support`).

| Company | Factor (base) | How it is settled in the engine |
| --- | --- | --- |
| Field hospital | `casualty_trickleback` 0.20, `experience_loss_factor` -0.15 | Each hour in combat, that share of the casualties' manpower returns to the national manpower pool. Experience is reduced by `EXPERIENCE_LOSS_FACTOR` (1.0) × the share of establishment lost × (1 + hospital factor); the fractional part is rounded using a roll fixed by day, hour and division (independent of thread count) |
| Maintenance | `reliability_factor` 0.05, `equipment_capture_factor` 0.05 | Reliability is added to the division's equipment reliability, used for exercise equipment attrition. Capture: when a division is destroyed, the capture factors of the enemy land divisions occupying that province are averaged, and `BASE_CAPTURE_EQUIPMENT_RATIO` (0 in the original) is added. The old fixed 25% has been removed |
| Military police | `suppression_factor` 0.20 | Suppression points of a garrison template are multiplied by (1 + factor), so fewer garrison divisions are needed |
| Logistics | `fuel_consumption_factor` -0.05 | Daily fuel consumption of armoured and motorised divisions is multiplied by (1 + factor); for supply factors see above |

- The base casualty effect (experience falling as personnel are lost) did not exist before. It lowers the experience of all divisions in combat, and is the main reason v97 changes the overall results.
- Returned manpower accumulates in millionths of a person; the remainder below one person is kept per country (new v97 field `trickle_carry`). It is empty when an old-format save is read, and discarded when an old format is written (it is less than one person).
- Divisions damaged at sea are settled in the same way. `naval_invasion_tests` already has permanent integration tests that check manpower return, experience loss and 1/8-thread checksum consistency for actual landing combat.

<a id="营修正battalion_mult"></a>

### Battalion Modifiers (`battalion_mult`)

In company definitions (and in technologies and doctrines, where they are given by company name), `battalion_mult = { category = X attribute = value [add = yes] }` now takes effect. For each battalion in the same template that belongs to the category, without `add` it is a percentage of its own value, and with `add = yes` it is a fixed per-battalion increment; company counts are multiplied together. Supported: soft attack, hard attack, defence, breakthrough, piercing, maximum strength, maximum organisation, supply consumption, as well as `default_morale`, `entrenchment`, `maximum_speed` and `initiative`. Examples: a field hospital raises infantry battalion maximum strength by +10%; a reconnaissance company raises artillery battalion soft attack by +10%; engineers add 0.20 entrenchment points to each light infantry battalion. Category suppression modifiers are applied first to the suppression points of the matching battalions and then summed, and finally multiplied by the division's military-police factor; they are no longer averaged across battalion types and applied to all battalions. Capture and reliability are still converted into the whole-division factors in proportion to the share of category battalions among the line battalions; this is an aggregate approximation. Technology and doctrine battalion modifiers are stored in the modifier table keyed by `company name>category` (with an `#add` suffix for the add form).

<a id="经验等级与营修正续作"></a>

### Experience Levels and Battalion Modifiers (continued)

- The original `UNIT_EXP_LEVELS = { 0.1, 0.3, 0.75, 0.9 }` and `EXPERIENCE_COMBAT_FACTOR = 0.25` are read from defines, and valid override arrays are also supported. The five-level combat multipliers are **0.75 / 1.00 / 1.25 / 1.50 / 1.75**, applied to soft attack, hard attack, defence and breakthrough in actual combat; land and landing combat share the same path. AI province strength evaluation uses the same parameters.
- Organisation recovery reads the average `default_morale` of all battalions and support companies, including technology and category modifiers; the existing hourly model scales around 0.3 as its baseline. This is still the engine's recovery model, not the complete original recovery formula.
- Entrenchment reads the dig-in points of units and technologies and accumulates the per-battalion increments; `DIG_IN_FACTOR` converts them to the percentage now stored. A standard nine-infantry-plus-engineer division has 2 + 9 × 0.20 = 3.8 raw points. The base entrenchment cap still uses the value the engine sets by branch; it is not the full original base-cap and national-modifier system.
- Speed modifiers affect actual marching: the minimum multiplier relative to each line battalion's unmodified value is taken. Absolute base speed is still given by the four division types; the minimum over actual equipment speeds has not yet been taken. Rail moves keep their independent speed.
- The B2 read-only speed inputs keep the unit definition's `affects_speed: Option<bool>` and `transport: Option<String>`, and do not infer a support default for an unstated speed identity. `division_movement_inputs(ID)` lists, per battalion, the names and counts, original identity, transport family, the current unit speed modifier, and the allocated models whose need family matches; a match is only a candidate input and does not claim that equipment has been assigned to each battalion. Ordinary artillery support explicitly does not affect speed, heavy artillery support explicitly does, and self-propelled heavy artillery support explicitly does not; all are kept as the installed data specifies. This query does not take part in marching: the position of `SLOWEST_SPEED = 4`, the order of the missing-personnel and missing-equipment penalties, mixed batches and the minimum of battalion modifiers have no complete first-party formula yet. Until original in-game evidence settles them, the restoration cannot be declared complete on reasonable inference.
- Stage 1 B2 now connects the unit definition's terrain `movement` to actual non-railway marching: line battalions are averaged by count, support companies are added, and the cache keeps floating-point precision and is limited to -90% to +100%, selected by the target province's eight registered land terrains. When original unit data is present, these unit modifiers replace the earlier estimate under which armour gained an extra ×0.6 on rough terrain; the global terrain movement cost is still kept. This aggregation follows the existing terrain attack/defence interpretation and still needs comparison on original in-game hardware. River and amphibious cross-border modifiers are not among the eight terrains and are still to be connected. The template cache is rebuilt from the source data and the saved templates, adding no save field; absolute equipment speed and hourly reserve reinforcement are still incomplete.
- The three fixed-point checks for `terrain_movement_` pass: target terrain and line-battalion averages with support stacking, railway and unknown-terrain fallback; installed data and template consumption for modern armour in forest at -40%, cavalry in mountains at -5%, and bicycle units on plains at +20%; and full save rebuild with three-day 1/8-thread byte and checksum consistency. Results are in current validation.
- The initiative of communications companies and their technologies speeds up daily planning growth; the hourly reinforcement state machine for battle reserves is still not implemented.
- This batch adds only a rebuildable template cache and defines; the save remains **v97**. Old saves rebuild the cache with the new rules, so later simulation results will change.

<a id="镇压默认值"></a>

### Suppression Defaults

Units without a `suppression` entry (artillery, engineers, reconnaissance and each support company) no longer count 1.5 points toward garrison suppression; the value is now 0, consistent with `common/units` (previously 1.5 points were over-counted for each such battalion). When the whole template is zero, it is no longer padded to 0.5: committed manpower and equipment are released, garrison coverage is 0, and no division by zero is performed.

<a id="support-companies-没做"></a>

### Not Done

Not yet covering all original support identities and rules: self-propelled anti-air, armoured cars, amphibious and other extra branches, complete mobility speed and per-branch modifiers are still limited. Reliability, victory capture and reserve reinforcement are connected under their own rules and should not be listed as missing.

<a id="template-layout"></a>

## Cell-by-Cell Line Template Layout

Templates support a 5-column × 5-row line-slot editor and mixed armour layouts. Equipment, manpower, training, combat and supply are calculated from the original unit needs and actual families; see the mixed armour and equipment documents.

<a id="template-layout-cli"></a>

### CLI

Columns and rows start at 0 and range over 0..4. Use original unit names; `empty` removes a unit.

```text
template new Grid cell 0 0 infantry cell 0 1 artillery_brigade cell 1 0 motorized eng
template grid N
template cells N 0 2 infantry 1 1 cavalry
template layout N 0 0 infantry 0 1 infantry
template edit N name Renamed
```

`cells` batch-edits an existing layout. When an old aggregate template is first edited, it is first deterministically arranged into separate columns by branch; this layout is only for editing and does not claim the historical positions in the original OOB. If the aggregate is too large to fit into 5 columns automatically, use `layout` to explicitly supply the whole replacement layout. `layout` keeps the template's name, support and policy settings, and replaces only the line cells. The `grid` query does not materialise or change state. In new and edit commands, the `cell` parameter cannot be mixed with inf/art/tank/mot/cav counts or the tank-type, to avoid ambiguity. Duplicate coordinates, out-of-range values, unsupported branches, and empty or incompatible columns are all rejected as a whole.

The column size in the installed data comes from NMilitary MAX_DIVISION_BRIGADE_WIDTH/HEIGHT=5; this batch fixes support to that size and does not yet support MOD-custom sizes or HQ templates. Column compatibility is based on the loaded unit groups: combat_support maps to infantry, mobile_combat_support to mobile, and armor_combat_support to armor. This is the engine's explicit grouping approximation and has not been verified on original hardware for every special column-placement case. Support uses independent identities and the five-slot limit; the current designer catalogue includes later options such as light tank reconnaissance.

<a id="template-layout-经验与结算"></a>

### Experience and Settlement

Between two explicit layouts, each changed cell costs BASE_DIVISION_BRIGADE_CHANGE_COST (currently 5 XP); opening an empty column adds BASE_DIVISION_BRIGADE_GROUP_COST (currently 20 XP), and support follows the existing 10 XP rule. Values are read from the existing original defines. This cell-charging model is still an engine approximation, and it does not claim to reproduce all original costs for changing columns or branches. Old aggregate templates have no coordinates, so the first conversion uses the original quantity-change charging; purely fixed positions are not charged. Moves between existing specific positions count both the cell removed and the cell added.

Technology and experience are checked at the World command entry; on failure the template, equipment and experience are not changed. Old divisions and training queues use retool's atomic legality and return-to-stock pre-check; a legal shortage-tolerant refit can be submitted to fill the gap; see [progressive refit and experience](equipment.md#equipment-refit-progressive). Simply moving a cell does not change the equipment need. The GUI already provides per-cell add/remove/replace and column-group checks; name and policy operations keep the layout. The v158 designer shows a preview of the personnel, branch experience and training reservations of the progressive refit described above. The national army experience consumed by template edits, the branch-conversion experience loss of the division itself, and the dilution from actual new recruits are shown or noted separately and are not merged into one charge. The regression for this GUI group has not yet been run.

<a id="template-layout-存档"></a>

### Saves

The format is raised to v74, and each template gains a layout vector (an empty vector means no known positions). v73 and earlier are read with an empty layout, with counts and armour types kept; old positions are not back-inferred. Reading rejects layouts whose length, codes, counts or column groups are inconsistent. Explicit layouts are included in the checksum; the no-layout world validation keeps the old path. The legacy v73 synthetic byte proof is kept (10985 bytes, `9e452324a4495b53`); v74 adds 8 empty layout lengths to the same no-layout fixture, giving 11017 bytes, `b18c420f122fd3f8`.

<a id="line-battalions-families"></a>

## Equipment-Family Line Battalions

Based on v101's nine-type equipment stockpile, templates gain nine new line battalion types: mechanised, anti-tank gun, anti-aircraft gun, rocket artillery, motorised anti-tank, anti-air, rocket and ordinary artillery, and self-propelled rocket launcher. Non-empty line branches rise from 22 to 31.

<a id="line-battalions-families-行为"></a>

### Behaviour

Old codes 1–22 are unchanged, and the new types use 23–31. Line statistics, technology restrictions, experience costs, company battalion modifiers, training days, full-establishment manpower, combat attributes and equipment needs traverse all supported battalions. Mechanised and motorised support guns are classified under the existing mobile-division rules, using the engine's existing mobile-division fuel approximation; this is not claimed to be the original per-equipment fuel model.

A single anti-tank battalion needs 36 anti-tank guns, an anti-aircraft battalion 36 anti-aircraft guns, a rocket battalion 24 rocket launchers, and a mechanised battalion 40 mechanised equipment plus 100 infantry equipment. Motorised artillery also needs trucks; the self-propelled rocket launcher uses its own prototype needs. All quantities come from the local `common/units`, are drawn through the nine-slot stockpile, and ordinary artillery does not substitute for anti-tank guns.

The second page of the template designer offers the new battalions. Clicking an empty column lets you choose each group's units, and the same column still rejects incompatible edits by infantry, mobile or armour group. A new battalion whose technology is not unlocked has no click target; the backend save command validates again.

Historical OOB that contains these new battalions keeps the actual battalion type and position when the coordinates are complete and the layout is legal. Unknown battalions, missing or duplicate coordinates, anything beyond 5×5, or mixed incompatible columns still use the original aggregate approximation; it cannot be claimed that all historical templates are imported exactly.

<a id="line-battalions-families-存档"></a>

### Saves

v102 reuses the existing layout bytes and does not change their length or the meaning of old codes. v101 and earlier layouts are read normally; new code cannot be written to or read from older-version formats, and writing is explicitly rejected rather than silently dropping the new battalions. The checkpoint for this batch is v102; for the current version see the documentation index.

<a id="line-battalions-families-剩余"></a>

### Remaining Work

Armoured cars, modern and super-heavy armour, self-propelled anti-air guns, amphibious armour and mechanised, and other remaining line battalions still need to be completed. Anonymous equipment generations, conversion production lines and prototype stock within families keep the boundaries listed in the v101 document. The v162 extension described below has connected twelve of these that do not need new equipment slots; this section keeps the scope as it stood in the v102 batch.
The existing rule boundary: the full-establishment manpower of very small templates still has the existing 1000-person floor, which this batch did not adjust.

<a id="v162-线位身份扩展"></a>

### v162 Line Identity Extension

The `audit_army_units.py` of the time (since removed) produced a full identity list from the root-level definitions in the local `common/units/*.txt`: of the 54 line definitions, v161 had selected 32; of the 68 support definitions, 13 had been selected. The audit covers DLC, HQ and disabled units; identity coverage does not mean full rules or recruitability. The report is saved in `target/validation/stage1-b1-audit/army-unit-coverage.json`, with the source file SHA-256 stored alongside it.

The existing 5×5 layout appends codes 33–44: amphibious mechanised, modern armour, four amphibious armour types (general / light / medium / heavy), four self-propelled anti-air types (light / medium / heavy / modern), modern self-propelled artillery and modern tank destroyers. Old codes 1–32 keep their values. The manpower, training time, width, combat attributes, supply, terrain attributes and `need` of each unit are read from the corresponding `common/units` definition; the amphibious mechanised battalion's 50 amphibious mechanised vehicles and 100 infantry equipment, and modern armour's 50 modern tanks, are direct values from the original files. Technology enablement checks, per-cell templates, original OOB coordinates, training and recruitment follow the existing unified flow. New armour chassis enter the armour-family allocation distinguished by named prototype; anonymous tank stock is not used to guess their chassis.

These identities use the existing layout bytes and the nine-slot stockpile, and add no new persistent fields. v161 and earlier formats reject writing the new codes; the current format saves them at their old layout positions; reading an old save does not infer new branches. Code, equipment need, combat profile, and OOB/save read-back each have fixed-point tests. Ten line definitions are still unselected: armoured cars, several HQ battalions, disabled dummy intelligence units and buses. Armoured cars need an independent `armored_car_equipment` family, and HQs need a dedicated runtime model. The remaining 55 support identities are still handled by B2 and later entries.

<a id="battle-capture-reserves"></a>

## Battle Capture and Reserve Reinforcement

<a id="battle-capture-reserves-缴获按战斗结果结算srcsimbattle_capturers"></a>

### Capture: Settled by Battle Result (`crates/core/src/sim/land/battle_capture.rs`)

- At the end of each day's battle, for each division that took battle damage, compute the equipment it **actually lost**: the amount held before battle minus the amount held after (based on its template equipment need, strength ratio and equipment shortfall, `division_equipment_held`). Non-combat losses such as withdrawal or breakout attrition are not counted.
- The lowest-numbered front-line province that the division fought over that day: the country controlling it at the end of the day is the winner of that battle. Equipment lost by hostile losing divisions is captured at the capture ratio and goes to the winner. Losses on the loser's own side, from divisions that did not engage, or from countries not at war are never captured.
- Capture ratio (per mille) = `BASE_CAPTURE_EQUIPMENT_RATIO` (0 in the original) + the winning country's `equipment_capture_factor` (from national leader traits, national spirits, etc.; `CountryMods.equipment_capture`) + the average `equipment_capture_factor` of the divisions the winner fought with in that province (maintenance companies, technologies, etc.; see `docs/land.md#support-companies`).
- For each country and each equipment category, the day's accumulated amount is rounded down only once; remainders of less than one item are discarded.
- Named equipment: the losing division's named batches are lost in proportion to its strength decline. When captured, the model is kept and enters the winner's named capture pool (not exceeding the category's total captured), and it is not counted twice.
- Double-counting prevention: battle settlement covers equipment **already lost**; wrecks (`capture_from_fallen`) take only the equipment that is **still left**, so the two do not overlap. The wreck ratio also adds the country's `equipment_capture_factor`.

<a id="battle-capture-reserves-预备队增援srcsimcombatrs"></a>

### Reserve Reinforcement (`crates/core/src/sim/combat.rs`)

- Each country's "divisions at the front" (those that fought in the previous hour) are kept in `World::front_line`, sorted by division ID (save v98). New battles, where one side has no division at the front, fill the frontage in order as before.
- Each following hour, divisions at the front keep fighting. Other candidate divisions (reserves), while the frontage still has room, each roll against `reinforce_chance` (fixed by day, hour, division ID and province, independent of thread count) to join.
- `reinforce_chance` = `REINFORCE_CHANCE` (0.02) + `SPEED_REINFORCEMENT_BONUS` (0.01) × the multiple by which speed exceeds infantry (0..2) + division initiative × `ARMY_INITIATIVE_REINFORCE_FACTOR` (0.25).
- Initiative comes from the template values: the signal company gives a base +0.10, and technologies II, III and IV each give +0.12 (`support.txt`); the armoured signal company is calculated separately.

<a id="battle-capture-reserves-无法确认的部分"></a>

### Unconfirmed Parts

- The local wiki says "each 1% of initiative raises the reinforcement rate by 0.25%". This is read here as percentage points (10% initiative = +2.5 percentage points, consistent with `ARMY_INITIATIVE_REINFORCE_FACTOR` being the multiplier that turns initiative into reinforcement chance); if the original is a relative multiplier, the effect of the signal company would be much smaller.
- The original judgement of a "successful battle", which units the capture ratio is averaged across, and whether divisions of allies share the capture, have no formula to compare against. Here, "the country controlling the battle's province at the end of the day is the winner", and the winner's divisions fighting in that province are averaged.
- When a division moves through several provinces in one day, it is attributed to the battle of only its lowest-numbered province.
- `EQUIPMENT_COMBAT_LOSS_FACTOR` (0.70, the ratio of equipment loss to strength loss in combat) is unused: in the engine, equipment already disappears together with strength, and capture uses the actual loss amount.
- Other original "reserve" rules (manual adjustment in the battle screen, order of entry into battle, the effect of planning bonuses on reinforcement) are not implemented. `RESERVE_TO_COMMITTED_BALANCE` is for AI use and is unused.
- Divisions at sea do not take part; they are not in the land front line.

<a id="battle-capture-reserves-存档与旧档"></a>

### Saves and Old Saves

- v98 appends `front_line`. When an old format is read it is empty (every battle is treated as a new battle), and when an old format is written it is discarded. The new field enters the checksum only when it is non-empty.
- Capture adds no save field; it falls into the existing captured stock immediately after each day's settlement.

v160 connects [peacetime equipment IC and contribution](country.md#peace-equipment-v160) to the actual hourly land-combat receipts. Losses of landing forces that actually take part in shore combat also enter the same daily casualty and contribution ledger; losses with no land-combat attacker, such as those in transit or from nuclear detonation, are not assigned to an arbitrary enemy country. Values are priced at the actual issued model and frozen cost; old anonymous categories are still approximated by the engine's baseline cost, and the extra losses from encirclement and surrender and the full original equipment-loss formula are not complete. The five new fixtures have not yet been compiled or run.

<a id="armor-classes"></a>

## Template Armour Classes

This batch adds light, medium and heavy armour types to existing aggregate templates; the line tank battalions of the same template share one type. The original `common/units/light_armor.txt`, `medium_armor.txt` and `heavy_armor.txt` require 60, 50 and 40 vehicles of the corresponding chassis per battalion respectively; manpower, training time, organisation, width, supply, terrain modifiers and combat attributes enter the existing calculations from the corresponding unit data.

<a id="armor-classes-cli"></a>

### CLI

```text
templates
template new Medium_Division tank 4 tank-type medium mot 2
template edit 2 tank-type heavy
equipment-policy 2 tanks 3 on only
```

`tank N` sets the number of tank battalions, and `tank-type light|medium|heavy` selects their family. If the type is omitted, a new template defaults to light; when editing, the existing type is kept. `templates` shows the type. Example numbers must be replaced with the actual results of `templates` / `designs`. Adding a new type is limited by the original `enable_subunits` technologies and army experience; scripted template grants follow the existing template-grant reward rules and do not take editing experience.

Changing type checks technologies by the original battalion names, even when the battalion count has not changed. Experience cost is calculated by the existing aggregate-template rules: removing the old battalion, adding the new battalion and adding a branch group. This is still not the complete cost model for the original cell-by-cell column change. The CLI also updates the division's primary type from the current battalion count.

<a id="armor-classes-装备结算"></a>

### Equipment Settlement

Model filtering automatically uses the `need` family of the selected battalion. A medium battalion can only draw compatible named medium chassis, and likewise for heavy; the strict model policy may still select one model and wait if it is short.

When editing a template or converting to another armour family, the old tank-class equipment is returned first, then the target equipment is drawn. Old named models cannot continue to be used merely because they still belong to the Tanks category. For a field division short of equipment or manpower, the whole transaction rolls back and experience is not deducted; after a successful edit, incompatible old model policies are cleaned up. Training queues return old models, clear the tank-class equipment already drawn, and reset at least to the target battalion's training time, then refill according to the new family. A garrison template in use rejects changing the armour family of a division with tank battalions.

Named combat weighting within the same family continues to use the actual allocated models. After choosing medium or heavy, the technology attribute proxy for anonymous equipment also switches to that family rather than the light chassis.

<a id="armor-classes-历史与脚本编制"></a>

### History and Scripted Templates

When an OOB or scripted template has only one armour unit, and it is exactly `medium_armor` or `heavy_armor`, the type is kept. The original Japanese 1936 NSB Dokuritsu Konsei Ryodan medium armour battalion is an example in the local data; if the current load path selects this OOB, rules and regression results may change with the corrections.

Mixed light/medium/heavy armour, self-propelled artillery, tank destroyers, anti-air tanks, modern armour and similar cases still use the earlier aggregate approximation and are not claimed to be fully resolved. Light tank reconnaissance support also still folds into generic reconnaissance.

<a id="armor-classes-存档与范围"></a>

### Saves and Scope

Armour classes are saved from v72; earlier templates are migrated by their original fields, and no chassis source is guessed for anonymous armour. Mixed armour, cell-by-cell layouts and GUI type selection have later implementations. Anonymous family sources, modern/super-heavy/SPAA, and slowest-battalion or actual equipment speed remain limited. For shortage-progressive refit and refit experience see the [equipment section](equipment.md#equipment-refit-progressive); the experience weighting is explicitly approximate.

<a id="armor-roles"></a>

## Self-Propelled Artillery and Tank Destroyers

The aggregate template adds three weight classes of self-propelled artillery (spg) and tank destroyers (td): light, medium and heavy. All line armour battalions in the same template still share one role; they can be mixed with infantry, motorised and other existing battalions, but a single template cannot hold both ordinary tanks and self-propelled artillery.

```text
template new SPG_Group tank 3 tank-type medium-spg mot 3
template edit 2 tank-type medium-td
templates
designs
equipment-policy 2 tanks DESIGN on only
```

Selectable types are `light|medium|heavy`, `light-spg|medium-spg|heavy-spg`, and `light-td|medium-td|heavy-td`. Replace the numbers with the actual list; technology, army experience, manpower and material admission follow the previous batch. The GUI only displays and keeps the selected role; there is no new role-selection control, and mouse operation has not been accepted.

<a id="armor-roles-原版数据与配发"></a>

### Original Data and Allocation

Reads the need, manpower, organisation, HP, width, supply, terrain and equipment multipliers of the battalions in `common/units/sp_artillery_brigade.txt` and `tank_destroyer_brigade.txt`. The six roles each need **40 vehicles of the corresponding role chassis per battalion**; ordinary medium tanks cannot stand in for medium self-propelled artillery, and other heavy classes cannot use named equipment across roles.

The `ap_attack` multiplier in unit definitions is now parsed and used for equipment piercing, so the original +15% piercing of the three line tank-destroyer battalions takes effect. The named models actually allocated still take part in the division's weighted combat values.

Same-class role conversion keeps the still-compatible physical equipment, returns incompatible armour and draws the correct role; a shortage of material submits an equipment gap and waits for later named supply. Illegal batches are still rejected atomically, and personnel and experience are settled per [progressive refit](equipment.md#equipment-refit-progressive). Training follows the same allocation conditions and waits if the specified model is missing. A single-role OOB or scripted template granted by the exact original unit name keeps its role; self-propelled artillery is no longer folded into towed artillery merely because its name contains "artillery".

<a id="armor-roles-装備继承"></a>

### Equipment Inheritance

The original `duplicate_archetypes` in `x_tank_chassis.txt` duplicates ordinary chassis for the artillery and destroyer roles. The new loader runs after all equipment files are read, in a stable name order; it inherits chassis attributes, resources and module structure, and builds role copies for numbered chassis definitions along with their parent chains. Explicitly existing definitions take priority.

For example, the role copy of `medium_tank_chassis_1` is `medium_tank_artillery_chassis_1`, belonging to the `medium_tank_artillery_chassis` family, and the matching original technologies enable these role copies. Display aliases, derived GUI names and the full for_each script semantics are not implemented. The current copy covers only the artillery and destroyer families, and general `duplicate_archetypes` support is not claimed.

<a id="armor-roles-存档与限制"></a>

### Saves and Limits

Roles are saved from v73; old fields migrate under the original format, and chassis or roles cannot be guessed from anonymous Tanks. Mixed families, independent stockpiles, the cell-by-cell GUI and light tank reconnaissance have later implementations; modern, super-heavy and SPAA units, full conversion and movement speed remain limited.

<a id="mixed-armor"></a>

## Mixed Armour Family Allocation

<a id="mixed-armor-玩法与命令"></a>

### Gameplay and Commands

A 5×5 template can now contain all nine existing armour roles at once: light, medium and heavy tanks, self-propelled artillery and tank destroyers. Each cell uses the original subunit's `need`, manpower, training time, attributes and supply, and the count of each role in the layout is computed separately. The aggregate `tank_battalions` is the total battalion count; `tank_class` is the first non-empty armour family, used only by the old aggregate editor, and cannot replace the full layout.

```text
template new Mixed cell 0 0 light_armor cell 0 1 medium_armor cell 0 2 heavy_sp_artillery_brigade cell 0 3 medium_tank_destroyer_brigade
template needs N
template grid N
recruit N 1
training
```

The current installed data needs for the four battalions above are: light tank 60, medium tank 50, heavy self-propelled artillery 40, and medium tank destroyer 40. `template needs` shows both the nine-category total need and the armour-family breakdown, and `templates` marks mixed armour as mixed. Column compatibility still uses the group-mapping approximation noted in B2a.

<a id="mixed-armor-配发与守恒"></a>

### Allocation and Conservation

- Mixed armor divisions only draw equipment with distinct model identities corresponding to their archetype needs; named stockpile is a strict subset of total stockpile and cannot generate surplus equipment out of thin air. The aggregate anonymous `Tanks` total lacks family identities and therefore cannot be guessed as a specific tank type to fill mixed division templates. Existing player armor training, field manpower reinforcement, and standalone deficit replenishment also mandate named families; AI's original single-family anonymous recruitment paths remain unchanged; older un-refitted divisions retain their previous aggregate holdings without retroactively deducing historical models.
- Allocation proceeds in a deterministic order by family and model ID; heavy tanks will not be substituted for heavy self-propelled artillery, nor will light tanks substitute for medium tanks. Allocation currently follows model ID order; per-family priority model policies for mixed templates are not yet provided.
- Training can draw available families first and wait when other families are missing; each cycle only draws the remaining deficit of that family. Even if the training duration has elapsed, deployment requires all families to be fully equipped. Cancelling training returns equipment to domestic or captured stockpiles according to model and design ownership.
- Manpower reinforcement is charged based on the cumulative family requirement difference between old and new personnel strength; existing physical equipment deficits are fulfilled in the independent replenishment phase to avoid duplicate draws; binary search determines the daily manpower increment supported by stockpile, avoiding rounding artifacts that could yield full manpower without complete equipment. Named losses continue to follow the existing proportional manpower reduction model and do not claim battalion-by-battalion loss reproduction.
- Refitting deployed divisions pre-checks legality and return capacity against cloned stockpiles. When modifying mixed armor composition, compatible physical models needed by each family are retained, returning only incompatible or surplus models; if new families are deficient, equipment deficits are submitted and drawn daily, without substituting anonymous `Tanks`. Increases in manpower requirements retain existing personnel while lowering relative strength, diluting experience only when fresh recruits arrive; changing branch types additionally applies weighted same-branch or cross-branch penalties per vanilla defines, with full weights serving as explicit approximations. In-training reservations and older physical equipment are similarly settled item by item, as detailed in [Refit](equipment.md#equipment-refit-改编与取消训练).
- Captured stockpiles are drawn only when foreign equipment is permitted. Existing category-wide `Tanks` priority/only policies do not apply to mixed armor; configuration attempts are explicitly rejected, and incompatible legacy policies are removed after template conversion; policies for other categories remain unchanged.
- Garrisons still use the aggregate equipment model, so mixed armor cannot be selected as garrisons, nor can the current garrison template be changed to mixed armor; save loading validation checks this constraint as well.

Combat attributes are weighted by the actual models held in each family, then unit/tech multipliers for the corresponding battalion are applied, avoiding applying average Tanks attributes across all armor battalions. Strength multipliers in ongoing battles are not applied twice. Attribute fallbacks for deficits still follow existing tech-representative equipment models, not representing complete per-piece equipment wear simulation.

<a id="mixed-armor-存档与界面边界"></a>

### Save and UI boundaries

The save format was upgraded to v75, indicating that layouts allow multi-family and aggregate fields' new semantics, with no new persistent fields added. v73 legacy aggregates and v74 single-family layouts are read as-is without inferring legacy battalion coordinates; writing mixed layouts to v74 explicitly fails. Tests retain the 11,017 bytes and hash `b18c420f122fd3f8` of the v74 fixed fixture, and require the B2b unmixed layout fixture to only change the header version while preserving legacy payloads.

The GUI now supports cell-by-cell mixed layouts; original historical OOB coordinates, additional special sub-units, and full anonymous origins remain bounded.

<a id="gui-battalion-grid"></a>

## Battalion grid and equipment requirements in division designer

Selecting "Edit" on a template from "Recruitment and Deployment" now allows direct editing of the 5x5 battalion grid on the left. The right side retains the 13 wired support options. This batch only modifies the GUI, text, and documentation, reusing existing template commands and save formats.

<a id="gui-battalion-grid-操作与规则"></a>

### Operations and rules

- Clicking any battalion slot opens the selector to add or replace the 22 line battalion types supported by the current model; "Remove Battalion" clears that cell. The selector displays column and row numbers; "Back" or Escape closes the selector.
- The same column must conform to backend unit group rules; incompatible battalion types cannot be clicked. Researched battalion types display locked states; pre-existing locked battalions can only be retained or rearranged within quantities permitted by the command layer.
- The last line combat battalion cannot be removed. Each edit validates the complete candidate template beforehand; failure leaves the draft untouched.
- Existing exact battalion positions, special battalions, and mixed light/medium/heavy armor positions are preserved. Legacy quantity-only templates are temporarily arranged by type upon display; opening the window does not alter templates or incur XP costs; only the first grid edit writes positions into drafts.
- Save costs directly consume `save_xp_cost` from the command layer. Costs are displayed prior to saving, and reopening post-save displays zero modification costs; "Reset" restores the saved template.
- The "Equipment Requirements" page sums line battalions and support company full requirements by equipment families from original unit `need` definitions (e.g., engineer infantry equipment is included). Quantities update with drafts and page if exceeding one screen.
- The designer floats above the top bar; titles and close buttons in smaller viewports are no longer obscured.

<a id="gui-battalion-grid-剩余范围"></a>

### Remaining scope

The equipment page lists requirements by original families; [template model policies](equipment.md#gui-template-model-policies), [production model UI](equipment.md#gui-production-models), and [nine standalone stockpiles](equipment.md#equipment-families) are connected in subsequent batches. [Equipment family line battalions](land.md#line-battalions-families) further added 9 types, bringing line types to 31. Per-model blacklists are detailed in respective feature docs. Other sub-units, exclusive support companies, and complete original group rules are documented in [historical inventory report](data.md#historical-inventory).

Some legacy quantity templates, though having <= 25 battalions, require > 5 columns under current backend layout rules and cannot automatically generate grids; warnings are shown, preserving templates until adjusted via existing commands. These battalions are neither dropped nor forcibly merged.

Parallel backend victory captures, reserve reinforcements, and signal initiative are maintained separately. Historical passes on this page cover the aforementioned designer workflow only; production model entries are in subsequent docs.

<a id="gui-support-companies"></a>

## Support companies in division designer

Selecting "Edit" on a template from "Recruitment and Deployment" allows viewing, adding, and removing the 13 wired support options on the right: Artillery, Engineers, Reconnaissance, Anti-Tank, Anti-Air, Field Hospital, Logistics, Maintenance, Signal, Military Police, and Rocket Artillery. The eight added company types reuse simulation and command layer data without adding save fields.

<a id="gui-support-companies-操作规则"></a>

### Operating rules

- Displays used slots and statuses for each company: "Added", "Available", "Locked", "Slots Full"; clicking an added company removes it.
- Maximum of five support companies. When full, no additions are allowed until one is removed; legacy saves exceeding five slots can open and remove excess companies, but cannot save until corrected.
- Locked companies cannot be newly added. Existing companies in templates follow command retention rules, preserving, removing, and re-adding even if tech is locked.
- Manpower, training time, equipment requirements, and army XP costs update with drafts; settling via template commands upon saving. Resetting discards draft edits.
- Support companies do not count as line combat battalions; templates containing solely support companies cannot be saved. Grid summaries do not duplicate support companies.
- Chinese and English status, help, and cost texts are integrated; tank battalion categories and grid hints are supplied in English.

<a id="gui-support-companies-已完成的并行后端范围"></a>

### Completed parallel backend scope

The following four systems are connected, primarily modifying `src/sim`, `crates/core/src/units_data.rs`, and relevant saves/defines:

1. Field Hospital: casualty returns and XP retention.
2. Maintenance Company: reliability and equipment capture.
3. Military Police: garrison suppression bonuses.
4. Logistics Company: fuel consumption reduction.

<a id="gui-support-companies-本批边界"></a>

### Boundaries of this batch

Subsequent work connected the [5x5 line battalion grid edit and equipment requirements page](land.md#gui-battalion-grid). Comprehensive per-equipment selection, remaining exclusive support companies, and AI default templates still have gaps; see [historical inventory report](data.md#historical-inventory) and [support company data and simulation boundaries](land.md#support-companies). Historical acceptance on this page covers support company editing workflows only, not claiming all GUI paths are complete.

<a id="land-tactics"></a>

## Combat tactics catalog, selection, counter and modifiers

<a id="land-tactics-2-api-摘要"></a>

### 2. API summary

### Catalog (`land_tactics_catalog.rs`)

```rust
TacticCatalog::parse(src: &str) -> TacticCatalog          // Never panics; issues enter diagnostics
TacticCatalog::load_file(game_dir: &Path) -> io::Result<TacticCatalog>  // Reads <game_dir>/common/combat_tactics.txt
cat.phases: Vec<String>                                   // Five original phases, order preserved
cat.tactics: Vec<TacticDef>                               // Sorted by id; HashMap used for queries only, not math
cat.diagnostics: Vec<Diagnostic{line, message}>           // Unknown keys, non-finite numbers, broken countered_by, unknown phases, duplicate ids
cat.get(id) -> Option<&TacticDef>
TacticDef { id, is_attacker, active: Option<bool> /* None = omitted in script, treated as available */,
            trigger: Trigger, weight: Vec<WeightStep>, countered_by: Vec<String>,
            phase: Option<PhaseChange> /* Some(Standard) = explicit phase = no */,
            display_phase, only_show_for, picture, mods: TacticModifiers,
            valid: bool /* false if missing is_attacker/trigger or non-finite, never enters pool */, line }
```

- `Trigger` covers all original conditions: `is_attacker`, `phase` (`PhaseReq::Standard` = explicit `phase = no`, distinguished from missing phase), `skill`, `skill_advantage`, `has_trait`, `has_artillery_ratio`, `frontage_full`, `has_reserves`, `hardness`, `is_fighting_in_terrain`, `has_combat_modifier`, `tag`, `has_tactic`, `province_vp`, `has_unit_type`, `OR/AND/NOT`, `custom_trigger_tooltip` (transparent), `OWNER = { ... }` (evaluated against own side country scope as original script notes trigger covers country + combatant scope, currently used only for `has_tactic`), `Unknown{key}` (preserves key, never passes).
- Weight steps preserve file order: base 1.0, `add` adds, `factor` multiplies (matching wiki numbers: Counterattack 4+4=8; Assault (2+2)*0.2=0.8).

### Runtime (`land_tactics_runtime.rs`)

```rust
// Constants (from 00_defines.lua NMilitary, see Section 3)
TACTIC_SWAP_FREQUENCY_HOURS = 12; RECON_SKILL_IMPACT = 5.0;
COUNTER_ADVANTAGE_FACTOR = 0.35; PREFERRED_TACTIC_SKILL_REQUIRED = 5.0;

enum Ternary { True, False, Unknown(String) }             // Unknown never passes
enum PhaseName { Standard, Named(String) }

SideContext<'a> { country, tag, is_attacker, commander_skill, commander_traits: &[&str],
                  recon_advantage, hardness, artillery_ratio, has_reserves, frontage_full,
                  has_tactic: &dyn Fn(&str)->Ternary, has_unit_type: &dyn Fn(&str)->Ternary,
                  preferred_tactic: Option<&str>, preferred_tactic_factor }
BattleContext<'a> { battle_key, hour, phase: PhaseName, terrain: &str, province_vp,
                    has_combat_modifier: &dyn Fn(&str)->Ternary, attacker: SideContext, defender: SideContext }

BattleTacticState { attacker_country, defender_country, phase, attacker_tactic: Option<String>,
                    defender_tactic: Option<String>, last_pick_hour, next_reselect_hour, rounds }
TacticStateStore  // BTreeMap<u32, BattleTacticState>
  .ensure(prov, attacker, defender) -> &mut BattleTacticState   // Resets on side identity change
  .end_battle(prov) / .end_all() / .get(prov) / .len()
  .snapshot() -> Vec<BattleTacticSnapshot{province, state}>     // BTreeMap order, byte-reproducible
  .restore(Vec<BattleTacticSnapshot>, &TacticCatalog) -> Result<Self, RestoreError>  // All-or-nothing batch

resolve_round(&TacticCatalog, &mut BattleTacticState, &BattleContext) -> RoundOutcome
  // Reselects on expiration (initial pick or 12 hours elapsed; never twice in same hour);
  // RoundOutcome includes current tactics, attacker/defender_countered, phase, modifiers, notes
preview_candidates(&TacticCatalog, &BattleContext, is_attacker) -> Vec<CandidatePreview{id, weight, eligible, reasons}>
  // Read-only; mutates no state
pair_outcome(&TacticCatalog, attacker_id, defender_id) -> Result<(att_countered, def_countered, modifiers, notes), String>
  // Outcome and counters for explicit tactic pair (stateless; for tests and Codex validation)
counter_bonus_multiplier(advantage) -> f64   // 1 + 0.35*max(adv,0), unit tested
BattleTacticModifiers { attacker_damage, defender_damage, combat_width, attacker_speed,
                        attacker_org_damage, defender_org_damage }  // Percentage points sum, applied once on host as 1+x
```

<a id="land-tactics-3-規則來源與近似"></a>

### 3. Rule sources and approximations

Original data: `game-data/common/combat_tactics.txt` (40 tactics, 5 phases), `game-data/common/defines/00_defines.lua` (NMilitary). Selection and counter flow cross-referenced with Paradox Wikis "Land battle" and "Combat tactics" pages (`TACTIC_SWAP_FREQUENCEY` = 12 hours reselection; disadvantaged side picks first, advantaged side picks second with counter weights boosted by +35% per skill advantage point; recon advantage grants +5 in skill comparisons; countered tactics have all effects disabled).

Implemented original rules (supported by data/documentation):

1. Initial pick at battle start, reselected every 12 hours (`TACTIC_SWAP_FREQUENCEY`); no re-picks within the same hour.
2. Effective skill = commander skill + recon advantage 5 (`RECON_SKILL_IMPACT`); `skill_advantage` trigger evaluates own effective skill minus opponent's, while `skill` trigger uses raw skill (unboosted by recon).
3. Disadvantaged side picks first (unable to counter); advantaged side picks second, multiplying candidate weights by `1 + 0.35 * max(skill_advantage, 0)` if candidate is in opponent's `countered_by` list (`INITIATIVE_PICK_COUNTER_ADVANTAGE_FACTOR`). On a tie, defender picks second (advantage 0, multiplier 1.0, order has no effect).
4. Counter direction: `countered_by` is declared on the countered tactic (`tactic_basic_attack { countered_by = tactic_counterattack }`). Once chosen, if A's `countered_by` contains B, all effects of A are disabled for the round (including phase changes); counters disable only the target without mutual cancellation; if both counter each other, both are disabled (no such combination exists in original data, but rule is deterministic).
5. Weights: starts at 1.0, modified by `add`/`factor` in file order; False skips, True applies, Unknown rejects the entire tactic with reasons.
6. Eligibility: `is_attacker` must match; `active = no` requires `has_tactic = True` (unlocked by doctrine `enable_tactic`), Unknown rejected; `only_show_for` country filters; trigger must be True; weight must be positive finite. Empty pool = no tactic this round (state unchanged, no panic, see notes).
7. Phases: tactic `phase` changes engagement phase; `phase = no` returns to standard phase; countered tactics do not alter phase. When both change phases simultaneously, second pick wins (see approximation 3).
8. Modifier summation: sums the six metrics across non-disabled tactics (percentage points), producing `BattleTacticModifiers`. `attacker`/`defender` modify outgoing damage (independent of which side picked the tactic, evidenced by negative values on defender tactics like `tactic_delay`); `attacker_org_damage_modifier`/`defender_org_damage_modifier` represent outgoing organization damage (defender urban tactics use these to reduce attacker org damage; inferred from data as wiki omits these keys).

Explicit approximations (unsupported by original files, provided with testable rules):

1. **Commander attribution in multi-national battles**: one pair of tactics per battle; "own commander" selects the host-designated commander (recommended: army commander of the largest troop contributor). Engine `attacker_country` currently takes the last attacking division's owner; runtime integration recommends selecting the largest contributor.
2. **Preferred tactics**: `COUNTRY/ARMY_GENERAL/FIELD_MARSHAL_PREFERRED_TACTIC_WEIGHT_FACTOR` (0.25/0.5/0.25) and skill threshold 5 are implemented as `weight * factor`; defines only note "extra weight multiplier", exact binary math is unknown. Default adapter passes `None` (disabled), affecting only one multiplication point.
3. **Simultaneous conflicting phase changes**: undocumented; implements "second pick wins" (matching initiative pick order, deterministic and testable).
4. **`attacker_movement_speed`**: battles in this engine do not move (suppression model); applied via province capture approximation.
5. **Empty pool behavior**: undocumented; implements "no tactic on this side, missing modifiers, combat continues normally", logged in notes.
6. The denominator for `has_artillery_ratio` (artillery battalions / all line battalions) is computed by the host; exact original criteria unknown.

<a id="military-runtime"></a>

## Military runtime integration

<a id="military-runtime-land"></a>

### Land

Hourly battles select real catalog tactics using country unlocks, commander skill, reconnaissance, terrain and battle context. Province-local state participates in parallel combat and survives saves. Countering and phase changes affect damage, organization damage, frontage and advance speed. Research, doctrine rewards and script `enable_tactic` contribute unlocks. The army panel displays live tactic pairs; CLI `tactics` lists battles.

Unknown conditions block eligibility. River-crossing context and preferred-tactic selection are not modeled in this batch. Advance speed applies through the engine's existing province capture approximation.

## Remaining boundaries for tactics

River context, preferred_tactic, and all original conditions remain bounded. Second pick priority on conflicting phases is an engine approximation; advance speed follows existing province capture models rather than movement. Multi-national commanders and artillery_ratio criteria follow runtime adapter contracts, and unknown conditions reject entire candidates.

<a id="light-tank-recon"></a>

## Light tank reconnaissance and historical models

- `light_tank_recon` uses dedicated bit 9: 24 light chassis, 500 manpower, training/supply/recon/no-paradrop and equipment combat modifiers read original subunits. Armor, attack and defense take -60% modifiers from the company, and existing category support bonuses connect armor hard attack +10%. Light tanks are supplied by named equipment families; medium/heavy tanks cannot fill this slot.
- Only USA and JAP new games import light tank models from date/DLC history, binding existing tank production lines; starting OOB implied light tanks are marked with this historical origin, total stockpile unchanged. Finished production replenishes company losses, and monthly line adjustments retain named lines.

Light tanks follow definitions in `common/units/recon.txt`, `history/units/USA_1936.txt`, `JAP_1936.txt`/`JAP_1936_nsb.txt`, and USA/JAP country histories (M1 Combat Car/M2A2, Type 92/94/95).

- OOB specifies light tank recon identity without exact model; new games selecting the first legal historical model is an engine convention. Legacy anonymous tanks lack families and cannot be guessed as light tanks; legacy regular recon does not infer folded historical templates. No unauthorized sub-units are added.

NSB is loaded locally. USA 1936 M1 Combat Car/M2A2 designs carry `tank_radio_1`, but `radio = 1` in US files appears only in 1939 date blocks. The engine explicitly exempts newly imported, researched chassis, non-obsolete US historical light tanks whose sole missing module tech is radio without upgrade tech deficits, using existing saveable historical exemption fields. Research is not granted; creating new variants still requires radio tech. Continuing production of this historical model is an engine compatibility convention; original scripts omit `allow_without_tech`.

Non-NSB paths select researched `gw_tank_equipment` or `light_tank_equipment_1..3`, named `(base model)`, inheriting fixed original costs, resources and stats without modular chassis default modules. No models are fabricated or old stockpiles converted. This initialization check uses installed DLCs.

Light tank recon is mutually exclusive with cavalry/motorized recon (v120 bit 9); legacy regular recon does not guess historical identity, and anonymous tanks do not infer light family. 24 light chassis / 500 manpower and equipment modifiers read original subunits. Save rules in save files.

<a id="regional-air-movement-20261011"></a>

## Regional air superiority movement penalty (2026-10-11, targeted pass)

Marching uses World hourly frozen regional air superiority and fitted AA, replacing national fighter/fuel fixed 20% proxies. Engine rule: the speed penalty is the `ENEMY_AIR_SUPERIORITY_SPEED_IMPACT` define (−30 % in the content) scaled by the enemy's air superiority share, and division AA reduces it along the published AA curve ([air](air.md#regional-air-movement-20261011)); and actual volunteer participants define hostilities. Railway branches remain independent; lacking regional assessments avoids inferring penalties from national stockpiles. Parameters and sources in [air](air.md#regional-air-movement-20261011). This consumes one land combat gap without claiming full CAS, support, ability or march formulas.

Air superiority modifiers from countries/doctrines, recipient reductions, and native terrain reductions connect to defense/breakthrough consumption; dynamic values freeze hourly, volunteers use domestic modifiers and host hostilities. Detailed formulas, unknown handlings, and unconnected unit/HQ keys in [land air modifiers](air.md#land-air-modifiers-20261011).

HQ air liaison direct `cas_damage_reduction=0.05` protects division CAS targets, following deployed/ready/un-withdrawn/root frontline admission, sliced by absolute hours along HQ cutoffs; avoiding fabricating unknown AA curves. Full HQ support, signal/damage intensities, and original combination orders remain to be verified.

<a id="partial-piercing-20261012"></a>

## Army stepped piercing (2026-10-12, pending unified validation)

The two NMilitary tables and comments in local `common/defines/00_defines.lua` define damage factors indexed by "own piercing / target armor", returning 1.0 for zero armor, requiring at least two entries without a four-entry cap. Earlier loaders ignored both tables, multiplying non-penetrated targets by 0.5 across the board. The candidate loads original tables and connects to `Side::take` STR/ORG damage; the array is overridden by subsequent files, supporting custom steps and over-matching values. No new World fields or save bumps; Partial piercing changes simulation results when triggered.

Both tables must exist with equal length, >= 2 items, with finite non-negative values strictly decreasing and covering lowest piercing with zero. Zero as final entry is an engine loader contract; non-zero tables are rejected without guessing original behavior. Malformed entries, nesting, or missing brackets are not silently dropped or defaulted; missing tables fall back to legacy binary behavior. Native steps replace legacy half-damage, avoiding compounding defection constants.

Source cross-references: [Official 2022-08-24 Dev Diary](https://store.steampowered.com/news/posts/?appids=394360&enddate=1661871033&feed=steam_community_announcements) explains BBA replaced binary half-damage with thresholds and allowed modding steps. Specific values derive from local data rather than outdated posts. [Wiki Land battle archive](https://cooderatom.github.io/hoi4-zh-wiki/Land_battle.html) reference 11 lists the same table (revision 102327).

Four new regressions cover variable length/coverage, threshold boundaries/zero armor, table rejection, and combat partial piercing STR/ORG damage; native table tests require real-data-tests and game data. Combat aggregates via enemy attack-weighted piercing; single attacker regressions do not prove per-division targeting, and full coordination remains unconnected. Armor dice candidate listed below. CAS reduction, shoot-down and FINAL_DAMAGE remain UNVERIFIED.

<a id="armour-dice-20261012"></a>

## Armor damage dice (2026-10-12, pending unified validation)

Earlier damage calculations added base dice expectations to armor dice expectations: native STR went from 1.5 -> 3.0, ORG from 2.5 -> 6.0. The candidate switches to substitute dice sizes via `LAND_COMBAT_STR/ORG_ARMOR_ON_SOFT_DICE_SIZE`; native defines are 2/6 vs base 2/4, so STR stays 1.5, ORG becomes 3.5. Piercing >= target armor retains base dice.

Source scope: [Wiki Land battle archive](https://cooderatom.github.io/hoi4-zh-wiki/Land_battle.html) "Damage dealing" specifies ORG replaces with a 6-sided die (mean 3.5), and the define comments name the same keys. Engine rule: this public dice rule is used. Per-division matching, hardness links, and original random roundings are not proven; expected values remain used rather than dice rolls.

Added `land_armour_die_sizes_replace_base_dice_in_actual_str_and_org_damage`: single attacker battle paths, penetration/equal/non-penetration cases, native STR un-doubled, ORG 1.4x, and non-default dice sizes proving define replacement; native table tests also verify four dice sizes.

<a id="leader-sickness"></a>
## Army general illness (engine rule, VERSION 218)

This section corresponds to the staging-leader-sickness-r1 candidate; uncompiled and unexecuted. Scope covers sickness of existing real army generals/marshals, not unit epidemics or fabricated characters.

Source is `on_army_leader_daily` in `common/on_actions/00_on_actions.txt`: daily `random < 0.02`, `sum_unit_terrain_modifier@sickness_chance / num_units > 0.75`, lacking `sick` or `recently_sick`; granting timed `sick` for 30 days and `recently_sick` for 180 days. No dedicated defines exist. Typed loaders parse hook chances, strict thresholds, illness periods, and immunity periods, rejecting malformed or duplicate rules. Terrain values read from native terrain (jungle, marsh, desert at 1.0 each). Quinine -1 and effective HQ medical support -0.25 derive from ability/unit sources; quinine grants admission via `OWNER.has_quinine`, checks allowed conditions, and routes through `World::apply` without fabricating traits or HQ unlocks.

Engine aggregation rules: selects living, recruited, non-captured army characters, finding living non-HQ, non-sea-transported units via active assignments. Divisions count once, summing by division ID; unit terrain values plus ability and HQ modifiers clamp to min 0, taking the arithmetic mean. Strictly exceeding 0.75 yields a daily chance of 0.02, else 0; exposure reductions drop probability to 0 rather than inventing linear formulas. Unassigned, empty, dead, captured, or erroneous roles generate no illness. Marshals and generals sample independently across their actual coverage without duplicate sampling.

The daily producer executes at the start of daily sequencing, before military hours. It uses stateless dedicated character/day salts without consuming global RNG. Persistent daily clocks ensure daily re-entries, same-day reassignments, or save reloads do not re-sample; sick or immune individuals do not extend periods or stack duplicate sickness. 180-day immunity is stored in character clocks, separated from 30-day timed traits; `has_unit_leader_flag = recently_sick` reads this clock, and clearing the flag clears engine immunity.

Sickness effects directly apply native `sick.non_shared_modifier` (`skill_bonus_factor = -0.5`, `cannot_use_abilities = 1`). Active trait sets include unexpired timed traits, rejecting ability activation and reducing combat attack/defense and planning skill bonuses to assigned divisions. Base character skills, levels, and experience are preserved without alteration. Adding, removing, or expiring timed traits recalculates skill combat caches without resending commands or altering unit identities; shared status consumers handle pre-existing wounded/reassigned modifiers. Sickness causes no direct casualties or combat damage.

Expirations use half-open intervals: illness expires at the due hour, restoring ability access and skill bonuses; immunity expiration allows re-sampling in the subsequent daily producer. Illness and immunity transfer across countries/civil wars with characters without resetting or extending. Removing army roles, retirement/death, or dynamic country reclamation clears illness and timed sick states, preserving other characters' states.

Player `commanders` JSON queries add `health`, including active status traits, checked status, admission reasons, terrain exposure, conditioned daily probability, remaining illness/immunity days, effective skill bonus ratios, and ability bans. Unknown sources return null probability. The army GUI displays illness, remaining days, skill bonus ratios, and ability states for army generals, corps marshals, and candidates; GUI presents core queries without sampling.

Saves maintain VERSION 218; daily clocks and character episodes write to `state_all` and checksums, with illness reusing `timed_unit_leader_traits`. Loading reads section shapes first, checking identities after character ownership tables restore to prevent pre-load ownerships rejecting legal civil war transfers. Drafts include native sources, probabilities, thresholds, paid abilities, HQ deployments, expirations/immunity, capture/death/civil wars, byte/checksum round-trips, and 1/8 worker step_day continuations; all drafts are NOT_RUN.

<a id="climate-acclimatization"></a>
## Cold and hot climate acclimatization (engine rule, 2026-10-31)

This section describes merged climate acclimatization rules; validation progress and results are in [current status](current-status.md), not claiming original exact formulas. Each division tracks cold/hot progress (0..1), starting at zero upon deployment, preserved across moves, ownership transfers, and saves. DeepSnow and DesertHeat are determined via existing daily dynamic weather producers, without fabricating static bonuses for nationalities, terrain, or latitudes.

The three native NMilitary defines detail gain variables, combat speed factors, and opposing climate loss rates without full formulas. The engine specifies: hourly base step is `ACCLIMATIZATION_SPEED_GAIN / 24` (0.15/24); local deep snow or desert heat increases corresponding progress, multiplied by `1 + template_gain`, and multiplied by `ACCLIMATIZATION_IN_COMBAT_SPEED_FACTOR` (3) when recorded in frontline battle ledgers. Opposing progress decreases hourly by base step * `ACCLIMATIZATION_LOSS_SPEED_FACTOR` (2); clear, mud, and monsoon rain reduce both by one base step. Each progress is clamped to 0..1. Opposing/general loss rates do not multiply template or combat factors, preventing efficient support from accelerating loss.

Template sources inspect SubUnits selected by owner/template_id for `acclimatization_*_climate_gain_factor`: line battalions average by battalion count, support companies sum; total is bounded below by -1, missing/non-finite sources default to zero. Unselected support, country-wide unlocks, or unassigned templates are not borrowed. Native `winter_logistics_support` gives cold gain 3, and `jungle_pioneers_support` gives heat gain 3, quadrupling growth when selected. Tech/national modifiers of the same name are not connected in this section.

Consumers apply across weather penalties: acclimatization linearly eliminates snow/heat organization recovery penalties, snow march speed penalties, and cross-province snow attrition. Organization recovery establishes baselines via integer rules, adding back `(weather_free_recovery - baseline) * acclimatization_ratio`; snow speed retains integer baselines before adding speed differences. Zero acclimatization retains integer roundings; full acclimatization restores normal values without generating excess organization, speed, manpower, or equipment. Normal movement org loss, supply attrition, and mud/monsoon attrition follow original paths. No direct attack/defense climate penalties are added.

Paid ability `heat_attrition_factor` scales down heat recovery penalties first, with heat acclimatization eliminating remaining shares; when abilities fully eliminate heat penalties, acclimatization provides no redundant bonus. Combat gains rely on `fought_at` frontline ledgers, independent of recovery/marching semantics. Full organization garrisons accumulate or decay without being skipped by idle optimizations. Sea/airborne units not yet landed do not accumulate climate acclimatization in transit.

Hourly updates evaluate starting province weather before recovery/movement; subsequent hours evaluate destination weather after crossing. Speed and cross-province attrition preserve worst weather choices between endpoints. Deterministic, single writer per division, fixed template order, no shared floating-point reductions. `World::division_acclimatization_info` provides read-only progress, template gains, and local weather.

Current format is VERSION 220, writing two f32s to Division Saveables, rejecting non-finite or out-of-bounds values. Regressions cover byte/checksum round-trips, save-continue consistency, 1/8 worker step_day consistency, idle garrisons, native template cases, zero gain, opposing/general decay, boundary conditions, province/weather transitions, recovery/snow marching/cross-province attrition, and ability coexistence; results defined by [current status](current-status.md).

Formal World path witnesses: uses unlocked synthetic zero-firepower training equipment, template aggregation, and deployment/Move commands to naturally produce `fought_at` on real frontlines without fake flags. Tests across dual frontlines, waiting reserves, full organization garrisons, and neutral divisions verify 3x frontlines vs 1x others, zero damage, 1/8 worker hourly and step_day runs, and post-save continuations. Results defined by [current status](current-status.md).
