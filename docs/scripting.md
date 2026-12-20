# Scripting Syntax and Execution Contracts

<a id="script-numbers"></a>

## Script Numbers (Engine Rule, 2026-11-28)

Every number that the engine reads exactly from content uses one fixed-point convention. This covers modifier values, `@constants`, scoped country variables, decision timers, `starting_compliance` and the numeric modifier layer.

- **Scale.** A script number is a signed 64-bit integer counting 1/100,000 units (`SCALE = 100000`, five decimal places).
- **Parsing.** There is one parser for literals and constants (`aoww_data::modifiers::ordinary_constant_raw`).
  - It accepts an optional sign, decimal digits without a leading zero, and an optional fraction.
  - The value is `whole × 100000` plus the first five fraction digits. Further digits are dropped, which truncates toward zero: `0.123456` is `0.12345`.
  - Exponents, `NaN`, malformed text and values outside the 64-bit range are unresolved, not zero.
- **Arithmetic.** Sums are exact.
  - Products and quotients of two script numbers are truncated toward zero to a unit. `multiply_variable`, `divide_variable` and weighted modifier sources all follow this.
  - `round_variable` rounds half away from zero to a whole number.
  - Any overflow leaves the value unresolved, never wrapped or saturated.
- **Whole units.** A script number used as a count of days (`days_remove`, `days_re_enable`, `timeout`) is truncated toward zero to a whole day.
  - A result outside the 32-bit range is an error, not a wrapped value.
  - The decision interface default `NGame.MISSION_REMOVE_FROM_INTERFACE_DEFAULT` follows the same rule.
- **Float views.** Gameplay that runs on floats reads the same content through its own float view. A float-only custom variable becomes exact again only when it is an exact multiple of the unit, for example a whole number of days.

### Shared arrays and nested starting templates

An explicit `global.name` or `GLOBAL.name` addresses one persistent ordered array shared by all countries. Its name is case-sensitive. Array inserts, removals, clears, membership, scope loops, state selection, indexed state references, generators and scorer targets use the shared store. Country resets leave it intact. Temporary arrays retain frame-local ownership. Empty keys, dotted subkeys, caret subkeys and empty elements fail save validation.

The starting roster imports the nested definition from `create_colonial_division_template` after ordinary templates. A three-character uppercase alphanumeric subject tag and nonempty regiments are required. Existing names keep their original slot. This project uses the issuing country's roster and deployment checks. The declaration alone creates no divisions and grants no subject manpower or territorial access.

<a id="temp-arrays"></a>

## Temporary Arrays (v214, Engine Rules)

- **Effects**: `add_to_temp_array`, `remove_from_temp_array`, `clear_temp_array`.
- **Syntax**: `add_to_temp_array = { name = THIS }` or `{ array = name value = THIS index = 0 }`; omitting value takes the current scope; explicit empty strings and uncontextualized reserved references are rejected rather than treated as literals or THIS. Omitting index appends to the end; explicitly listing an index inserts the element and shifts subsequent elements back. Persistent `add_to_array` uses the same ordered operations, and names can be complete existing scope chains or explicit country tags such as `ROOT.name` / `THIS.name` / `FROM.name` / `PREV.PREV.name`. Illegal or unknown owner/index leaves arrays unmodified.
- **Removal**: value removes the first matching element; index removes the specified element; omitting both pops the end. When both are specified simultaneously, the engine requires the value at that position to match, otherwise rejecting; this rejection rule avoids deleting the wrong element. Unknown references, non-integers, or out-of-bounds indices are rejected without filling holes. Unqualified temporary arrays are local to the evaluation. Qualified names resolve the country at access time. A scoped temporary array shadows the matching persistent array until cleared or the evaluation ends.
- **State Conditions**: `controls_state = CHI.mio_locations^7` reads the state ID in the actual ordered array element; `ROOT` / `THIS` / `FROM` are resolved from the calling scope, remaining unknown on missing data without falling back to an arbitrary country.
- **Stored Values**: State IDs or country tags obtained via `THIS` / `ROOT` / `FROM` / `PREV` chains; unbound reserved references are rejected. Existing country / global / temp numeric operands take values following original script_number rules; unbound general literals are preserved without guessing zero. Explicit valid country tags / defined aliases take precedence over normal numeric variables of the same name; to read numeric values of the same name, explicitly specify `var:name` or `temp_var:name` (engine rule).
- **Scope**: Valid only within the same effect execution, not persisted to saves; preserves ordering and duplicates (per the `add_to_temp_array` contract in local `effects_documentation.md`, correcting previous deduplication rules).
- **Reading**: `is_in_array` without dots checks temporary arrays first; war goal generators can also read them (see next section).

<a id="wargoal-generator"></a>

## Special War Goal Generator Syntax (v214, Engine Rules)

The `generator` of `create_wargoal` / `declare_war_on` accepts state IDs, state ID lists, country arrays, and additionally:

| Syntax | States Obtained |
| --- | --- |
| `owned_states`, `controlled_states`, `core_states` | States owned, controlled, or cored by the target country (`target`) of the war goal |
| `THIS`, `PREV`, `PREV.PREV`, `state_id`, and `{ PREV }`, `{ state_id }` in lists | The specific state when the scope chain points to a state |
| Temporary array name (e.g. `temp_states`) | State IDs within that array |

When scope points to a country, the array contains non-state values, or names cannot be resolved, grant is explicitly rejected with diagnostics logged as before, avoiding unbounded war goals.

<a id="script-army-rewards"></a>

## Focus Template and Unit Rewards

This batch moves `division_template` and `create_unit` from no-op branches into active handlers, adds the `has_template` condition, and fixes national focus country selection missing positive tags inside `OR` / `AND`. Vanilla basis stems from two effect specifications in local `game-data/documentation/effects_documentation.md` and `ITA_strengthen_ascari_corps` in `common/national_focus/italy.txt`.

<a id="script-army-rewards-已实现"></a>

### Implemented

- Country scope can create templates: reads names, repeated battalion entries, existing support companies, and reinforcement priority, updating combat stat caches; script rewards do not consume army design XP, and duplicate templates of the same name are not created.
- `has_template` reads actual national templates; vanilla conditions like "create only if no template exists" function normally.
- `create_unit` reads division text inside escaped quotes, target country, count, equipment ratio, and initial experience; template names reference existing templates of the target nation.
- State scope deploys onto land controlled by the target country in that state; country scope prioritizes the capital; `prioritize_location` or division `location` / `province` can designate controlled land. Default deployment selects deterministically by province ID, independent of thread execution order.
- New divisions enter existing combat, reinforcement, experience, and save cycles; scripted unit gifts bypass the training queue and do not deduct stockpile / manpower. This gift policy has not been numerically calibrated against deduction details across all vanilla scenarios.
- Invalid templates, targets, locations, ratios, non-integer counts, or overflows are audited, leaving effect state unmodified. Single creation is capped at 10,000 divisions, and national templates remain constrained by the existing 256 index ceiling.

<a id="script-army-rewards-国策树与旧存档"></a>

### Focus Trees and Legacy Saves

The vanilla Italian tree lists ITA / RSI / RDS within `OR` under country selection modifiers; legacy loaders missed these tags and defaulted to the generic tree. Now positive tags are recognized via `OR` / `AND`; `NOT`, inequalities, and tags from other country scopes are not treated as applicable countries. This fix preserves existing tree selection rules and is not yet a complete interpreter for country weights, DLC conditions, and arbitrary trigger scoring.

Save format increments to **v67**, where existing division and template fields directly persist rewards. In v66 and earlier saves, countries affected by this tree selection fix map completion records, current progress, and focus events by focus ID: items in the old generic tree that cannot map to the new tree are cleared / removed, while other rewards already generated are not revoked or replayed. Countries with unchanged tree selections preserve original progress. Please keep base data and DLC configurations aligned; save formats do not yet record a full data manifest.

Fixed synthetic fixture remains 10,849 bytes, v67 FNV hash `0xc2d9e56ab64e53ae`; writing the same world under v65 still matches prior fixed hashes.

<a id="script-army-rewards-验证范围与后续"></a>

### Verification Scope and Future Work

Deployment in enemy/allied territory, `country_score`, deleting script IDs, division commander experience, and complete OOB reward semantics remain limited. Camelry, grid layout, and named equipment have since been integrated by subsequent domain rules.

<a id="script-autonomy-levels"></a>

## Autonomy Levels: Rules, Overlord Trade Terms, Factory Transfers, and Colonial Divisions

`common/autonomous_states` contains 21 autonomy levels (puppet, colony, dominion, integrated puppet, imperial protectorate...), each carrying `rule = { }` (capabilities) and `modifier = { }` (terms toward overlord). The engine previously only read autonomy gain factors and "overlord can build".

<a id="script-autonomy-levels-依据"></a>

### Basis

Local wiki archive `17-Puppets` (official wiki puppet page):
- Puppets "can neither justify war goals nor declare war".
- Overlords importing resources from subjects enjoy discounts; standard purchases per civilian factory ("up to 8 units") expand: integrated puppets **80** per factory (-90%), colonies **16** (-50%), dominions **10** (-25%).
- "Extra trade": Added on top of subject trade laws, "**applying to unexported resources**". Example: output 200, export 160 (80%), dominion +25%: 160 + 25% × 40 = 170.
- Integrated puppets, imperial mandates / protectorates transfer a portion of civilian factories and most military factories to the overlord ("see chart").

<a id="script-autonomy-levels-做了什么"></a>

### Implemented

- **Rules**: `rule` blocks for each level are parsed. Country effective rule = script `set_rule`, else idea rules, else autonomy level rules (order detailed in [Country Rules](#script-country-rules)). Among engine-modeled rules, only `can_not_declare_war` is present: all vanilla levels are `yes`, except local data TAOG's combined dominion and WTT's imperial subject which are `no`; subjects of these two levels are no longer forbidden from justifying or being selected as war AI attackers. Subjects without rules remain restricted (as before).
- **Import Volume Per Factory**: `overlord_trade_cost_factor`. When overlords buy resources from subjects, one civilian factory buys 8 ÷ (1 + modifier) (rounded down) units; foreign purchases or subjects buying from overlords remain at 8. Convoy requirements calculate from actual units.
- **Extra Trade**: `extra_trade_to_overlord_factor`. Unexported subject output releases an extra share based on this factor, **purchasable only by the overlord**, consumed first by the overlord; displayed only to the overlord in player trade UI.
- The AI resource purchase loop covers "remaining deficit units" rather than trade transaction counts, as a single transaction may now purchase more than 8 units.
- **Factories Transferred to Overlord**: `cic_to_overlord_factor`, `mic_to_overlord_factor`. The subject's level transfers this fraction of civilian and military factories to the overlord (matching wiki charts: integrated puppet 25% / 75%, imperial mandate 25% / 65%, protectorate 25% civilian only, etc.). Dockyards are unaffected. Transfers compute on pre-transfer totals, rounded down, matching subject loss to overlord gain. Used in:
  - `economy()` / `economy_for_imports()` (civilian and military factories available for construction and trade, see [Factory Count](economy-supply.md#economy-count)),
  - Military industrial capacity in daily production (usable by overlord production lines, correspondingly reduced for subjects),
  - Monthly AI factory allocation to production lines.

<a id="script-autonomy-levels-殖民地师存档-v94"></a>

### Colonial Divisions (Save v94)

Basis (`17-Puppets`): Overlords can "recruit units using a mixture of overlord and puppet manpower (colony 70%, puppet 90%, integrated puppet 100%). Such colonial divisions are controlled by the overlord; templates draw from the puppet's template list (crown icon in recruitment/deployment menu)". Values correspond to `autonomy_manpower_share` of respective levels (0 for dominions and supervised states, which cannot be recruited this way).

- New command `Command::Economy(EconomyCommand::RecruitColonial { owner, subject, template, count })`, CLI `recruit-colonial SUBJECT TEMPLATE_ID COUNT`: places subject's N-th template into overlord training queue. When first using a subject template, the overlord copies it into its own template table (naming with subject tag, e.g. `Infantry (MAL)`), reused thereafter.
- On training start day, the subject supplies `round(division manpower × share)` and the overlord supplies the remainder; pauses if either side lacks manpower. Canceling ongoing training refunds respective manpower contributions. If the subject ceases to be a subject or the level's share becomes 0, queued colonial divisions are discarded.
- Equipment, training time, and deployment mirror normal training, with divisions belonging to the overlord. The wiki does not specify equipment sources; this engine draws from the overlord's stockpile.
- AI will not use it (wiki documents player menus only); command-line only, no GUI entry point.
- Save v94: Training queue items add "manpower-supplying subject" and "manpower already supplied by subject"; absent when loading v93 and earlier; writing worlds with colonial divisions to legacy formats is rejected. Checksums unchanged for worlds without colonial divisions.

<a id="script-autonomy-levels-没做"></a>

### Incomplete

- Remaining modifiers lack connected systems: `peace_score_ratio_transferred_to_overlord` (subject war score transfer not yet connected to peace budgets), `faction_influence_contribution_factor` (no faction influence), `conscription_factor` (no recruitable population modifier), `resistance_target`. `research_sharing_per_country_bonus_factor` is used in [Tech Sharing](country.md#technology-sharing), and `license_subject_master_purchase_cost` is used in [Production Licenses](equipment.md#production-licenses).
- Remaining rule keys: `can_decline_call_to_war` (war entry is automatic in engine), `can_be_spymaster`, `contributes_operatives`, `units_deployed_to_overlord`, `can_create_collaboration_government`.
- Trade UI still displays transactions in standard 8-unit increments; displays of "total factories" across top bars, overviews, and benchmarks continue showing owned factories excluding transfers.
- Refineries (wiki states "civilian factories include refineries") and energy stats do not account for transfers.
- Transfers operate only in stats and capacity; factory locations, bombing, and occupation remain with subjects.

<a id="script-branch-experience"></a>

## Naval and Air Script Experience and Doctrine Payments

`navy_experience` and `air_experience` were previously no-ops, and naval/air doctrine payments were rejected. Each nation now has independent Naval / Air XP pools, connecting script rewards, conditions, queries, doctrine payments, and saves.

<a id="script-branch-experience-規則與操作"></a>

### Rules and Operations

- XP stores as integers in hundredths of a point. Script constants, variables, and supported numeric expressions function as rewards; negative rewards deduct down to zero.
- Maximum caps read vanilla `NMilitary.MAX_NAVY_EXPERIENCE` and `MAX_AIR_EXPERIENCE`. Local data defaults to 500 XP, applied when definitions are missing.
- `has_army_experience`, `has_navy_experience`, `has_air_experience` evaluate per country scope; numeric expressions and `check_variable` read all three experience pools.
- CLI `experience` displays the three XP pools; `subdoctrine TRACK NAME` deducts according to `xp_type` / `xp_cost` of vanilla nodes. Rejection occurs on insufficient XP, unmet conditions, mutual exclusions, or duplicate choices; CLI returns errors and batch scripts halt.
- Scripted `set_sub_doctrine` retains free assignment rules without turning into paid player operations. Player payments of Naval or Air XP never consume Army XP.

Rewards follow Army script XP rules by granting specified amounts directly, without applying natural gain multipliers in this batch. Naval and air experience join world checksums so audits track reward-driven shifts.

<a id="script-branch-experience-存檔與相容"></a>

### Save Format and Compatibility

Format increments to **v84**, appending two national experience vectors to the end of the v83 payload; previous field ordering is preserved. Loading v83 and earlier formats initializes naval and air XP to zero, retaining Army XP and other state. Legacy v83 fixed saves remain verified by independent tests, with v84 verified by round-trip and payload prefix tests.

Writing non-zero naval or air XP to older formats is rejected to prevent silent loss. Reading and writing v84 checks vector lengths, negative values, and capped limits; truncated payloads are rejected. Legacy executables cannot read v84, and new saves require rebuilt binaries.

<a id="script-branch-experience-邊界與依據"></a>

### Boundaries and Basis

Basis stems from installed vanilla `common/defines/00_defines.lua`, `xp_type` / `xp_cost` in `common/doctrines/subdoctrines/`, and experience comparison syntax in `documentation/triggers_documentation.md`. Vanilla EXE comparisons were not executed.

<a id="script-character-traits"></a>

## Adding and Removing Character Traits and Character Scope

An advisor role's `allowed`, `visible` and `available` are asked of the person. Character triggers are decided about that person; any other trigger is asked of their country. The role can be hired only when all three are known to hold.

<a id="script-character-traits-做了什么"></a>

### Implemented

- **Character Scope**: `CHARACTER_ID = { ... }` in effects and triggers executes and evaluates inside that character's scope (character IDs from `common/characters`, recruitment not required).
- **Traits Belong to Specific Roles**, differentiated by `add_trait = { trait = X [slot = Y] [ideology = Z] }`:
  - `ideology = Z`: Country leader role. Trait is added to that character's entry in the succession line ([Country Leader Succession and Role Effects](#script-country-leaders)), recalculating leader modifiers. Unfound roles are logged as unknown effects.
  - `slot = Y`: Advisor role. When the country **employs this advisor**, added trait modifiers apply to the country and removed trait modifiers are deducted (using the same trait table and supported modifier keys); logged without application if unemployed. Roles missing the slot are logged as unknown effects.
  - Omitted (along with `add_unit_leader_trait`, `remove_unit_leader_trait`): General role. Changes are recorded, and `has_trait` reads "original traits + added - removed".
- **Timed Leader Traits**: `add_timed_unit_leader_trait = { trait = X days = N }` grants a general trait with an absolute deadline in character scope, where `has_trait` evaluates to true within the duration; `remove_timed_unit_leader_trait = { trait = X }` (also accepts `remove_timed_unit_leader_trait = X`) ends it early. Repeatedly granting the same trait **refreshes duration** rather than stacking a second entry. Durations settle hourly, expiring at the exact hour; entries clean up if the character loses general status, retires, or dies. Vanilla `on_deployed_leader_defeated` uses it to apply 90-day `wounded` to uncapturable leader commanders (Save Format).
- Changes persist per character across "added traits" and "removed traits" tables (advisors add slots). Adding pre-existing traits or removing absent traits leaves no trace. Timed traits persist their own expiration tables.
- **Save v95** appends these two tables; v94 and earlier load as empty; writing worlds with trait changes to older formats is rejected. Tables enter checksums (no impact when empty).

<a id="script-character-traits-没做"></a>

### Incomplete

- General trait impact on combat: engine combat does not evaluate general traits (never did), so adding/removing general traits currently alters only `has_trait` triggers.
- Remaining character effects like `add_random_trait`, `set_can_be_fired_in_advisor_role`, `add_advisor_role`.
- Scientist traits (`add_scientist_trait`, 4 instances in vanilla).
- Characters possessing multiple advisor roles distinguish only by slot, not separating two roles sharing a slot.

### Runtime effect audit

Set `AOWW_SCRIPT_AUDIT=counts` for a census of invoked, unrecognized and rejected effects. Use `AOWW_SCRIPT_AUDIT=1` for the more expensive before/after world checksums that also populate `changed_effect`. The counts mode omits that measurement entirely. Both modes accept `AOWW_SCRIPT_AUDIT_TOP` and a comma-separated `AOWW_SCRIPT_AUDIT_DETAIL` list. Unset the audit variables before performance runs.

An unknown key needs an interpreter implementation. A rejected request reached a handler but could not be applied. Examples include a missing deployment template, an unavailable variable target or an unresolved numeric operand. These requests still invalidate an atomic occupation callback. When comparing runs, inspect both categories and compare the actual saves. A zero unknown count does not show that every request succeeded.

State effects can enter the current `owner` or the capital province's `controller`. The state's civilian factory level and infrastructure remain accessible through `PREV.industrial_complex_level` and `PREV.infrastructure_level` inside those country scopes. `num_owned_states` counts ownership regardless of control. The occupation law effect checks the country's default and each existing override separately against the live law rules.

<a id="script-country-and-global-variables"></a>

## Country Reference Variables, `var:` Scope, and `global.` Variables

v137 backend update: Persistent / global variables can store strongly typed MIO references, preserving source nations across copies without mistaking negative numbers for organizations; arithmetic operations and clearing strip reference types, re-checking types and values after full save restoration. Indirect scopes and `design_team` variants share parsing entry points; complete MIO references for temp variables and event targets remain missing, see [Military Industrial Organizations](equipment.md#military-industrial-organizations). `has_opinion` uses supported real-time diplomatic relationship components and vanilla bounds without clearing unknown contributions; full unknown reports in audits below belong to earlier versions, as `opinion@TAG` expressions and full relationships remain partially connected, see [Diplomatic Relation Support](country.md#外交关系分数的后端支持范围).

Continuation of [Script Variables](scripting.md#script-variable-rewards): enabling variables to store "a country", allowing `var:NAME = { ... }` to switch scopes, and adding global variables. Initiated by actual reachable gaps observed from running runtime audits (`AOWW_SCRIPT_AUDIT=1 aoww chronicle --days 1100 --war dynamic`), rather than text frequency counts.

Re-running the same audit on 2026-10-06 revealed the most frequently evaluated unknown trigger was `command_power` (~210,000 evaluations across 39 decision files, raids, and abilities): the engine previously recognized only `has_command_power` (which does not exist in vanilla). `command_power` is now the primary name (preserving aliases, compared scaled ×100). Right-hand operands for country statistical triggers (`command_power`, `has_political_power`, etc.) accept variables parsed via `script_number`, remaining unknown on failure. Starting history variables (`find_variables`) process `set_variable` numbers, variable copies, and `add_to` / `subtract_from` / `multiply` / `divide` / `clamp` / `round_variable` in file order; uninitialized variables calculate from 0, skipping unparseable operands without guessing. Decisions for Finland, Germany, and Italy priced via historical variables now evaluate correctly.

Following items from the same audit: `has_id` (character scope) strictly matches `legacy_id` of `corps_commander` / `field_marshal` / `navy_leader` in character files (exact equality rather than numeric "at least"), used by Bulgarian focuses to pick generals; `has_core_occupation_modifier = { occupied_country_tag = T modifier = compliance_X }` reads thresholds (15/25/40/60/80) of `core_compliance_modifier` in `common/resistance_compliance_modifiers`, evaluating to true when average compliance across states owned by T and controlled by self reaches the threshold, false if no such states exist, and unknown for undefined modifiers. Approximation: vanilla `margin = 2` hysteresis is unmodeled, and state effects of modifiers are unconnected.

Scattered unknown effects (reduced from 261 to 167 in audit): value expressions support `party_popularity@IDEOLOGY` (0..1), `party_popularity_100@IDEOLOGY` (0..100), and `random`; added `set_variable_to_random` / `set_temp_variable_to_random` (`min`, `max`, `integer`). Random values use deterministic daily and country seeds matching `random_list` for multi-threaded consistency; identical random values for the same country on the same day represent an approximation. `modifier = { factor/add CONDITIONS... }` inside `random_list` branches now adjusts weights when conditions are met (unadjusted on unknown conditions), no longer executing as effects; integer weights continue using integer selection. `retire_character = PREV` / `THIS` resolves characters along scope chains (Soviet purges); `remove_country_leader_role = { ideology = X }` can omit `character` in character scope; `add_trait` / `remove_trait` can specify `character = X` in country scope. Deliberately preserved: `opinion@TAG` remains unknown like `has_opinion` (total opinion sources partially modeled); faction targets require corresponding systems (MIO, licenses, international market connected).

Re-running audit on 2026-10-07 (7,897 unknown calls, 7,544 from `has_attache_from`) added:
- `has_attache_from` and `recall_attache`: connected to [Military Attaches](country.md#military-attaches) (v126).
- `is_lend_leasing = TAG`: connected to [Lend-Lease](country.md#lend-lease) (v129; used by Spanish events). `lend_lease_tension` and `lend_lease_tension_with_overlord` modifiers connected.
<a id="game-rules"></a>
- `has_game_rule`: game rules (`common/game_rules`) parsed and configurable (v131, CLI `rule NAME OPTION`). Answers per settings (defaulting when unmodified), validating ~1,050 of 2,253 vanilla checks, primarily `obsolete_focus_branches_visibility = HIDE` (hiding obsolete focus branches, 1,013 checks). National AI behavior rules (names ending in `_ai_behavior`, 1,094 checks) also answer from their setting (since 2026-11-25), so historical AI strategy plans gated on `<TAG>_ai_behavior = DEFAULT` enable; rules absent from definitions (104 checks) evaluate to false.
- `create_production_license`, `is_licensing_to`, `is_licensing_any_to`: connected to [Production Licenses](equipment.md#production-licenses) (v130).
- `add_equipment_subsidy`, `send_embargo`, `break_embargo`, `give_market_access`, `is_embargoed_by`, `has_market_access_with`, and rule `can_access_market`: connected to [International Market](economy-supply.md#market) (v133); `send_embargo` and `give_market_access` were previously silently ignored.
- `add_ace` ([Aces](air.md#air-aces)) and `start_border_war`, `set_border_war_data`, `cancel_border_war`, `finalize_border_war`, `has_border_war`, `has_border_war_with`, `has_border_war_between` ([Border Wars](country.md#border-wars)): v132.
- `GLOBAL.NAME`: shares the same global variable as `global.NAME` (both syntaxes appear in vanilla, Nordic conflict variables use uppercase).
- Effect scopes `overlord = { ... }` and `var:NAME = { ... }` (country stored in variable; logged unknown if uninitialized).
- `add_equipment_to_stockpile` and `send_equipment` airframes and convoys: small airframes are fighters, CAS and medium airframes are ground attack, heavy fighters are fighters, large airframes are strategic bombers, matching historical OOB counting rules; naval bombers uncounted. `convoy` adds to convoys. `amount` can be constants or variables. `send_equipment` draws planes only from reserve stockpiles outside wings. Named models (`variant_name`) count by category.
- `promote_leader` / `demote_leader` / `remove_unit_leader_role` (character scope): promote to field marshal, demote to general, remove general status; demoted marshals leave army groups, removed leaders leave armies. Changes persist in v126 `leader_roles`, applying to character tables on load without modifying game files.
- `add_random_trait = { TRAITS... }`: selects an unheld trait from the list (deterministic seed by date and character).
- `add_province_modifier` / `remove_province_modifier`: province static modifiers (`the_great_wall`, `flooded`) stored in v126 `province_modifiers`. Connected `max_dig_in_factor`, `dig_in_speed_factor`, and `army_defence_factor`; backend follow-up connected `army_speed_factor`: when marching into target provinces, speed multiplies `max(0, 1 + total target province modifiers)`, zero modifier preserves speed, railway redeployment follows independent speeds. Hourly stages read pre-aggregated read-only lists without adding save fields; other keys like supply and attrition remain unconnected. Target province scope is an engine convention, not live checked per boundary against vanilla.
- `character_list_tooltip`: pure tooltip, excluded from audits.

2026-10-07 Province speed tests passed: script add/remove, hourly march speeds, zero modifier and target province scope, unchanged railway redeployment, v133 round-trip, and vanilla static speed modifier parsing. Records in Current Status.

Outcome at that time: unknown effects and triggers dropped from 7,897 to 301 (including 168 calls of `has_army_ledger`, subsequently connected above). This does not represent a new audit on HEAD. `promote_character` and various `create_unit` forms feature subsequent implementations; `get_highest_scored_country` (requires `common/scorers`), `PREV.opinion@TAG` in `set_variable`, `set_can_be_fired_in_advisor_role`, rare forms of `add_units_to_division_template`, and `set_occupation_law_where_available` still require auditing against runtime rejection details.

#### Initial Survey of C4 Static Gaps (2026-10-09)

Read-only scan of **literal keys** across root `.txt` files in `events`, `common/national_focus`, `common/decisions`, `common/scripted_effects`, `common/on_actions`; counts represent lexical occurrences, not unknown runtime calls, nor indicating zero support. Evaluations require 1100-day test runs under `AOWW_SCRIPT_AUDIT=1` categorizing by `unknown_trigger`, `unknown_effect`, and rejected scopes, rather than assuming legacy 301-count outcomes.

| Candidate Key / Syntax | Static Count | Assessment and Priority |
|---|---:|---|
| `create_unit` | 2210 | Substantial supported syntax mixed in; filter by rejection parameters/scopes rather than full rework |
| `promote_character` | 345 | Covered by `script::effects` and country leader tests; static occurrences not gaps, audits track rejections |
| `army_manpower_in_state` / `has_resources_amount` | 178 / 158 | Covered by `script::conditions_extra` and condition tests; audits track uncovered parameters |
| `has_unit_leader_flag` / `set_unit_leader_flag` | 96 / 95 | Reuses persistent `character_flags`; no new fields needed, preserves diagnostic logging |
| `add_units_to_division_template` | 60 | Only specific vanilla parameter combinations unsupported; verify via rejection logs |
| `distance_to` / `opinion@` variable right-hand values | 56 / 37 | `distance_to` requires explicit scopes on both ends; `opinion@` documented with `GER.opinion@ENG` examples, prioritize read-only and reject writes on unknown |
| `set_can_be_fired_in_advisor_role` / `any_state_in` | 21 / 16 | Former touches advisor dismissal status; latter supports subsets while `ai_area` remains unknown, verify via runtime logs |
| `get_highest_scored_country` / `set_occupation_law_where_available` | 9 / 7 | Former must read full `common/scorers` scoring without substituting fixed tags; latter verifies available law conditions |

Event reference audit (`audit_event_references.py`, removed 2026-11-07) yielded 6,967 definitions, 9,636 references, 19 errors (18 missing definition references, 1 parse error in `TSR_lingguang_incident_joint_branch.txt`), and 39 warnings. This tool **verifies event ID references only**, ignoring unknown triggers/effects/scopes; exit codes cannot represent script coverage results. Raw reports in `target/validation/c4-event-refs/`.

Diagnostic tool: `AOWW_SCRIPT_AUDIT_DETAIL=key1,key2` (paired with `AOWW_SCRIPT_AUDIT=1`) outputs first 10 rejected scopes and raw text per key to stderr.

<a id="script-country-and-global-variables-原版依据与做法"></a>

### Vanilla Basis and Approach

- Variables in vanilla scripts can store countries: `set_variable = { x = FRA }`, `= ROOT`, `= THIS`, `= PREV`, `= FROM`, followed by `var:x = { ... }` scoping to that country. In local scripts, `var:` scopes appear ~430 times (`common/scripted_effects` 198, `common/national_focus` 231), previously **silently ignored** inside effect blocks.
- The engine stores countries as numerical IDs (matching vanilla treatment of countries as integer identifiers): numeric parsing tries country tags, `ROOT`, `THIS`, `PREV`, `FROM` after testing numbers and known variables. THIS takes current; PREV reads scope stacks, preserving known boundaries.
- `var:NAME = { ... }` in effects and triggers retrieves variable values, requiring finite, non-negative, integer country IDs within range; otherwise effect blocks skip and log unknown, while triggers return unknown. Capitulated/deceased countries return false in triggers.
- `global.NAME`: adds a global variable table shared by all nations, defaulting uninitialized values to 0 (matching national variables). Supports `set_` / `add_to_` / `subtract_from_` / `multiply_` / `divide_` / `clamp_` / `round_` / `clear_variable`, `check_variable`, `has_variable`, and expression operands; `global.` does not support `temp` variables.
- Adding opinion modifiers to oneself (encountered when traversing "all countries") turns into a no-op rather than logging unknown; countries have no opinions of themselves.
- Single `=` in `check_variable = { x = 5 }` means "at least" (vanilla semantics); comparing country IDs requires `==`.

<a id="script-country-and-global-variables-存档v90"></a>

### Save Format (v90)

Appends `global.` variable table (name to finite float) after v89, included in checksums. v89 and earlier load as empty; writing worlds with global variables to formats prior to v89 is rejected; empty names or non-finite values are rejected on write. Save formats for country variables remain unchanged (country references are standard numbers).

<a id="script-country-leaders"></a>

## Country Leader Succession and Role Effects

<a id="script-country-leaders-依据"></a>

### Basis

Official wiki "Character modding": The **first recruited character** possessing a `country_leader` role within each ideology group becomes the leader of that faction at game start; `promote_character` (using `ideology` when characters have multiple roles) promotes the character; `add_country_leader_role` adds roles in-game; `retire_country_leader` removes the leader from the "succession roster" while preserving the character role; `retire_character` removes the character entirely. The wiki omits details on `create_country_leader` and government transition mechanics.

Subsequent [v111 Political Batch](country.md#national-politics-2026-10-04) supplemented multi-role handling, sub-ideology identities, and promotions across country / character scopes; the following represents historical v92 records.

<a id="script-country-leaders-现在"></a>

### Implemented

- Each country maintains a **succession roster** `World::leader_roster` divided by ideology groups: initialized at game start with characters holding roles in recruitment order, plus `create_country_leader` from history files. **The leading character in a group is that party's leader**.
- `country_leaders` remains the "current leader", recomputed from the roster and ruling party (`sync_leader`), recalculating national modifiers (leader trait modifiers detailed in [Country Leader Traits](#script-leader-traits)).
- Effects:
  - `set_politics`: changing ruling party updates leader to the first individual in the new ruling party's group; if empty, no leader is assigned.
  - `add_country_leader_role = { character = X promote_leader = yes country_leader = { ideology traits id } }`: adds to roster (replaces same-group role for same character); `promote_leader = yes` places at front, making leader; omitting `country_leader` block falls back to character's role in `common/characters`.
  - `promote_character = { character = X ideology = Y }`: places character's role at the front of that group. If character lacks the role, uses character's own role. Recognizes block forms with `character`.
  - `retire_country_leader = yes`, `kill_country_leader = yes`: removes current leader from roster, succeeding with the next candidate.
  - `retire_character = X`: removes all roles for that character across rosters.
  - `create_country_leader = { name ideology traits id }`: appends to roster end (does not assume immediate succession; paired with `retire_country_leader` or `promote_character` as needed).
  - Modifying leader traits (`add/remove_country_leader_trait`, `swap_ruler_traits`) alters the current leader's entry in the roster, persisting traits across party transitions.
- Mismatched effects (character lacking role, country without leader) log as unknown effects rather than being silently ignored.
- **Save v92** appends succession rosters. Saves v91 and earlier hold only current leaders: loading preserves opening rosters, placing saved leaders at the front of their groups.

<a id="script-country-leaders-没做"></a>

### Incomplete

Multi-role characters, government leader switching, and character scopes have subsequent support. Complete vanilla roles, runtime character creation, and modifiers remain uncovered, with country documentation maintaining current boundaries.

<a id="script-country-rules"></a>

## Country Rules: `set_rule`, `clear_rule`, and Idea `rule = { }` Blocks (Save v91)

102 vanilla files use `set_rule`, 24 idea files (laws, national spirits), and 21 autonomy level files contain `rule = { }` blocks. The engine previously lacked the concept of "country rules".

<a id="script-country-rules-依据"></a>

### Basis

Official wiki "Idea modding": `rule` "modifies a set of rules determining what a country can do", listing keys including `can_create_factions`, `can_join_factions`, `can_not_declare_war` ("cannot declare war", annotated **"prevents generating wargoals, but does not prevent using existing ones"**), `can_send_volunteers`, `can_decline_call_to_war`, `can_access_market`, etc. The wiki omits default values and merge behaviors across multiple ideas.

<a id="script-country-rules-做了什么"></a>

### Implemented

- Each nation maintains a script override table `World::country_rules`: written via `set_rule = { RULE = yes/no }`, deleted via `clear_rule = { RULE = yes }` (reverting to idea values).
- Idea `rule = { RULE = yes/no }` blocks take effect while holding the idea (parsed into `IdeaDef::rules`).
- **Effective Value** = script override; if no override, takes value from the **last** held idea providing that rule (unspecified by wiki, chosen by design); if none, imposes no restriction, preserving prior behavior for unrestricted countries.
- Currently recognizes the following five rules, logging remaining keys in audits as `unknown_effect set_rule:RULE_NAME`:

| Rule | Effective Location |
|---|---|
| `can_create_factions` | Stored and readable only. Engine lacks "create faction" diplomatic actions; `create_faction` effect is unrestricted (focuses can create factions for nations unable to do so themselves) |
| `can_join_factions = no` | Faction invitations and join requests evaluate to false for that country |
| `can_not_declare_war = yes` | Cannot justify war goals; war AI will not pick it as attacker; existing war goals remain usable; script `declare_war_on` is unrestricted |
| `can_access_market = no` | Cannot use international market: no market access (unless `give_market_access`), cannot list or buy (see [International Market](economy-supply.md#market)) |
| `can_use_kamikaze_pilots = yes` | v158 unlocks real kamikaze air missions, subject to mission/aircraft/range eligibility; defaults to disallowed without this rule, diverging from "unrestricted if unspecified" defaults |

- Save v91 appends script override tables; idea rules do not enter saves (idea lists are already saved). Tables enter checksums.

<a id="script-country-rules-还没做"></a>

### Incomplete

- Autonomy level `rule` blocks are connected in [Autonomy Levels](scripting.md#script-autonomy-levels).
- Idea `on_add` / `on_remove` connected in [Idea Lifecycle](scripting.md#script-idea-lifecycle), triggering `set_rule` and `clear_rule` declared there.
- Remaining rule keys (`can_send_volunteers`, `can_decline_call_to_war`, etc.) lack connected systems; market and kamikaze rules are connected per the table above.
- General rules default to "unrestricted" unless specified; kamikaze pilots require explicit unlock. Merge order of ideas and autonomy rules follows existing interpretations.

<a id="script-doc-coverage"></a>

## Script Documentation Coverage Audit

<a id="script-doc-coverage-依据"></a>

### Basis

Game installation directories (and `game-data`) provide automated lists in `documentation/`: `triggers_documentation.md` (596 triggers), `effects_documentation.md` (553 effects), `modifiers_documentation.md` (784 modifiers), listing supported scopes and syntax. Being more authoritative than the wiki, this batch adheres to them.

<a id="script-doc-coverage-本批实现"></a>

### Implemented in this Batch

Effects:

| Keyword | Handling | Usage |
| --- | --- | --- |
| `set_nationality` | Character scope `= TAG`, or country scope `{ character target_country }`: character leaves all roles in original country (`retire_character_fully`) and joins target country | 970 |
| `random = { chance = N ... }` | Executes on percentage; rolls determined by date, country, and block contents (deterministic replay and save/load) | 129 |
| `leave_faction` | Member leaves faction; leader departure disbands faction, unmodeled, logged in audit | 196 |
| `dismantle_faction` | Leader disbands faction, all members leave | 25 |
| `set_popularities` | Sets four parties by percentage, unlisted set to 0 | 101 |
| `remove_mission`, `add_days_mission_timeout` | Removes mission (skips completion/timeout effects), extends remaining days | 51 / 180 |
| `activate_decision` | Treated as taken: logged, enters active phase per `days_remove`, executes completion effects; **does not deduct costs** (docs state "activate", free cost is engine design) | 45 |
| `every_subject_country`, `random_subject_country`, `every_enemy_country`, `random_enemy_country`, `every_faction_member`, `every_allied_country` | Country loops in country ID order, supports `limit`; `random_` picks one with stable roll | 64 / 50 / 128 / 22 |
| `random_unit_leader` / `random_army_leader` | A valid domestic general; `random_navy_leader` does nothing (no naval leaders) | 58 / 30 |
| `add_skill_level`, `add_attack`, `add_defense`, `add_logistics` | Leader total skill level (not below file level, capped) and individual skills | 44 / 42 / 40 / 43 |
| `set_unit_leader_flag` (and `clr_`) | Replaced by `set_character_flag` per documentation, handled as character flags | 92 |
| `end_puppet` | Domestic subjects gain independence | 50 |
| `set_truce` | Truce with target for N days (overwriting existing truce) | 30 |
| `set_state_owner_to` | Modifies owner only, controller unchanged | 30 |
| `damage_building` | Civilian/military factories, infrastructure, dockyards, air bases accumulate fractional damage (shares `damage_state_building` with resistance sabotage); supports state scope or `state = N`; repair speed modifiers unmodeled | 196 |
| `remove_building` | Permanently removes specified buildings (except infrastructure) by `level` | 87 |
| `set_stability`, `set_war_support` | Decimals (`0.4`) or percentages (`80`) | 21 / 23 |
| `remove_wargoal` | v170 clears by type; all / omitted type clears all wargoals against target; legacy permanent claims not cleared by typed cancellations | 19 |
| `PREV.PREV` (and deeper) | As country value: traverses back corresponding scope levels | `set_nationality = PREV.PREV` 276 places, etc. |

Triggers:

| Keyword | Handling | Usage |
| --- | --- | --- |
| `skill` | Total general skill level comparison | 1305 |
| `has_unit_leader_flag` (and block `{ flag = X }`) | Identical to `has_character_flag`; latter now also accepts block forms | 88 |
| `political_power_growth`, `political_power_daily` | Daily political power (2 + bonus) × (1 + factor), can be negative; focus daily growth uses same function | 99 / 18 |
| `resistance`, `resistance_target`, `has_active_resistance` | State resistance and target (percentage) | 75 / 69 / 9 |
| `is_researching_technology` | Technology present in active research slots | 59 |
| `count_triggers = { amount = N ... }` | At least N sub-conditions met; unknown sub-conditions produce unknown only when capable of flipping outcome | 39 |
| `has_template_containing_unit` | Template contains specified unit type | 36 |
| `any_army_leader`, `any_unit_leader`, `any_character`, `any_navy_leader` | Matching general (or character) exists; `any_navy_leader` constantly false | 60 / 18 / 49 / 18 |
| `is_leading_army` | Character is commander of an army (not army group) | 12 |
| `has_ideology_group` | Character holds leader role for that ideology group in succession roster | 9 |
| `has_truce_with` | Active unexpired truce exists with target | 4 |
| `any_country_with_core` | Country with core on state meets conditions | 9 |
| `fuel_ratio` | Fuel / fuel capacity | 5 |
| `num_of_available_civilian_factories` | Available civilian factories (same as `free_civ_factories`) | 7 |

<a id="script-doc-coverage-第三批"></a>

### Batch 3

Effects:

| Keyword | Handling | Usage |
| --- | --- | --- |
| `unlock_national_focus` | Focus marked completed, **without executing** rewards. Basis: the original focus scripts use this effect so that completing a focus in one country also marks the matching focus of a second country as completed | 239 |
| `for_each_scope_loop = { array = [TAG.]name ... }` | Executes in scope of each element in array order (numbers for states, tags for countries); temp variable `break` (or `break = name`) halts when non-zero. Built-in arrays (such as state `core_countries`) are unsaved and evaluate empty | 183 |
| `retire` | Character scope: exits all roles and leaves country | 38 |
| `remove_advisor_role = { character slot }` | Dismisses advisor if currently serving; restrictions against re-hiring unmodeled | 34 |
| `set_political_party = { ideology popularity }` | Sets party to percentage, remaining parties share balance proportionally | 26 |

Triggers:

| Keyword | Handling | Usage |
| --- | --- | --- |
| `has_resources_amount = { resource amount [state] }` | State resource deposit; `delivered = yes` (actual delivered amount) unmodeled, returns unknown | 165 |
| `army_manpower_in_state = { state amount }` | Manpower of domestic divisions in state (template manpower × strength); returns unknown with `type` | 178 |
| `amount_taken_ideas = { amount [slots] [categories] }` | Selected ideas count, excluding national spirits (`country` category), hidden ideas, and laws; advisors counted by slot | 137 |
| `stockpile_ratio = { archetype ratio }` | Ratio of stockpile to equipment held by field divisions and training queues (by engine equipment slot); returns unknown on zero denominator | 68 |
| `can_research` | Unresearched, unblocked by mutual exclusions, prerequisites completed (`allow` conditions uncounted) | 28 |

<a id="script-doc-coverage-第四批存档-v103"></a>

### Batch 4 (Save v103)

Added `crates/core/src/sim/value_flags.rs`, persisting three states: flag values/set-dates/durations (`flag_info`), scripted victory points (`vp_extra`), and conditional timed resistance targets (`resistance_mods`).

| Keyword | Handling | Usage |
| --- | --- | --- |
| `set_country_flag` / `set_state_flag` parameters `value`, `days` | Previously recorded presence only; now records value (default 1), set date, and expiration; expired flags cleared daily. Re-setting same flag resets values and dates (engine design) | All |
| `has_country_flag` / `has_state_flag = { flag value days date }` | Previously ignored `value`, `days`, `date`; now compares per docs: value, days elapsed since set, set date; unrecognized fields return unknown | Hundreds |
| `modify_country_flag` / `modify_state_flag` | Increments existing flag value, does nothing if non-existent (per docs) | 38 / 65 |
| `add_victory_points = { province value }` | Adds to province victory points, sum not below 0; `st.vp` retains original values, `World::vp_of` returns sum, read by resistance targets, AI capitals, garrisons, naval priorities | 69 |
| `add_resistance_target` (number or `{ id amount occupied occupier days }`), `remove_resistance_target` | Adds `amount` percentage points to resistance target; `occupied`/`occupier` must match original owner/current controller, automatically expiring after `days`; `tooltip` ignored | 37 / 0 |

Incomplete: `start_resistance` (requires "resistance enabled" flag on core states), `add_field_marshal_role` / `create_corps_commander` (character tables are static), `distance_to` (distance units unconfirmed), `any_state_in` (strategic regions/continents absent in static state data).

Checksum `22b789736089e961` (2,176 divisions vs previous `50bde5c8a7d014d6` with 2,170): flags evaluate by value and days, altering event paths. Full tests: 768 passed, 14 ignored; strict Clippy passed; 8 threads `same`. Saves: checksums include only flags with values/durations, extra VP, and resistance targets; plain flags excluded; legacy loads initialize as empty, treating flags as "set today, value 1".

<a id="script-doc-coverage-第五批存档-v105"></a>

### Batch 5 (Save v105)

Resistance:

| Keyword | Handling | Usage |
| --- | --- | --- |
| `force_enable_resistance` / `force_disable_resistance` (`= TAG` or `{ clear occupier occupied }`) | Records per state: force permits or forbids resistance when occupier and resisting country match (unspecified = any); enable takes precedence over disable. `clear = yes` strictly removes matching state/type/country pairs without adding, requiring identical countries on clearing. Eligibility and Restrictions | 17 / 2 |
| `start_resistance = TAG \| yes` | When country specified, resistance operates on behalf of that nation (laws, surrender evaluate against it); if inactive, starts at `NResistance` initial resistance. Core states require `force_enable_resistance`, per docs | 32 |

Resistance checks previously scattered across five locations checking "occupier has no core" are unified under `World::resists(state, occupier)`; original owner unified under `World::resisting_country(state)`. In the absence of rules, both function identically to prior implementations. Core states have 100% starting compliance, suppressing resistance targets to 0; vanilla scripts (e.g. Poland-Danzig) pair with `set_compliance = 30`, mirrored in tests.

Query States by Area:

| Keyword | Handling | Usage |
| --- | --- | --- |
| `any_state_in = { strategic_region \| continent \| array ... }` | Strategic regions by province region (static data adds `region_ids`, air zone → strategic region ID); continents follow `is_on_continent`; arrays evaluate domestic, `TAG.` and persistent `global.` arrays. `ai_area` remains unknown | 17 |

Intelligence:

| Keyword | Handling | Usage |
| --- | --- | --- |
| `has_intelligence_agency` | **Previously constantly false** (141 places), now true if agency constructed | 141 |
| `create_intelligence_agency = yes \| { name icon }` | Instantly constructs, bypassing construction days and factories; completes in-progress builds; block form selects agency by name table or logo, else uses national historical agency | 73 |
| `upgrade_intelligence_agency = X` | Instantly adds one level up to max; requires completed agency | 86 |
| `create_operative_leader = { bypass_recruitment = yes ... }` | Ready operative joins next free slot (can exceed upgrade capacity). `bypass_recruitment = no` (58 places) adds to recruitment pool, unmodeled, no-op; operatives are anonymous, ignoring names, portraits, traits | 94 |
| `agency_upgrade_number`, `num_of_operatives` | Total upgrade levels; operative count (captured operatives included, remaining with home nation) | 9 / 27 |

<a id="script-doc-coverage-仍未覆盖运行时用量最高的"></a>

### Still Uncovered (Highest Runtime Volume)

Lacks comprehensive support for MIOs, tech sharing gameplay / production licenses, full OOB rewards, aces, balance of power / faction influence / exile / border wars / relationship rules, runtime character creation, and `distance_to`. Civil wars / dynamic nations, targeted decisions, and per-ship identities are connected; current gaps follow `current-status.md` and corresponding chapters. This list does not constitute a coverage statistic.

<a id="script-effects-completion"></a>

## Decision and economic reward continuation

Source evidence: installed game-data v1.19.3 `documentation/effects_documentation.md`, `common/decisions/AST.txt`, `AFG.txt`, `_generic_decisions.txt`, `_exiled_governments_decisions.txt`; local wiki Effects, Decision modding and Modifiers. External Effects retrieval was blocked (401), so this work uses the installed documentation and local wiki snapshot.

<a id="script-effects-completion-connected-runtime"></a>

### Connected runtime

Ordinary decision `modifier` retains its existing saved removal-timer rule. Targeted decisions instead read preserved raw sources and their active instances ([targeted decision lifecycle](country.md#targeted-lifecycle-rule)); active/taken/cooldown UI lists are derived. An unresolved retained instance returns an error from the exact selected provider; legacy floating-point projections diagnose unsupported contributions rather than claiming a known raw zero. Supported country modifier keys still use the existing CountryMods mapping and actual consumers. Relation modifiers are read live, with no cache ([relation publication](country.md#relation-publication-rule)). Activation ROOT/PREV now use represented typed frames (covered by the activation-scope regression batch); missing or unsupported frame types remain Unknown, with no owner/current-country coercion. Engine rule: political_power_cost is a separate flat daily cost, outside the [targeted lifecycle](country.md#targeted-lifecycle-rule). Unsupported weekly gains remain diagnosed.

`targeted_modifier` attack_bonus_against, defense_bonus_against and breakthrough_bonus_against remain derived per actor/opponent. Ordinary decisions use their existing active timer; targeted decisions use their active instances, including timed definitions, rather than excluding everything labelled a mission. ROOT/THIS in the existing combat selector resolve to actor, FROM to a country target, and literal tags through tag_lookup. This selector is separate from the activation effect and is not a complete target resolver. Targeted removal/cancellation moves the instance to cooldown instead of erasing it ([lifecycle](country.md#targeted-lifecycle-rule)).

`activate_targeted_decision = { decision = ID target = ... }` is a distinct effect from `activate_mission`. It accepts exactly one decision and one target with `=`; country actors can use canonical country tags, valid state IDs, THIS, FROM, ROOT or PREV, and general scoped expressions remain unresolved. A missing instance is created available; an instance in cooldown becomes available again with a fresh timer (the timeout for a timed instance, otherwise 0). Available and active instances are unchanged. Category `available` uses a fresh owner-only scope; category/definition visibility and callbacks keep the target as FROM. Taking a decision runs `complete_effect` before the instance becomes active and `days_remove` is read; if that later evaluation is unknown, the committed prefix is kept and the command reports partial application, not atomic rejection. Instances then follow the daily update, once a day in country order, with timers in whole days: see the [targeted decision lifecycle](country.md#targeted-lifecycle-rule) (engine rule).

`add_building_construction` accepts exact province IDs or an `all_provinces=yes` block. Coastal, naval base, national border, named border country and victory point filters intersect. `limit_to_border=yes` checks adjacent land with a different state owner. `limit_to_border_country=TAG` additionally requires that owner to match. `limit_to_victory_point=yes` selects positive live points, including scripted changes. A comparison such as `limit_to_victory_point > 5` further restricts those points. A rejected placement rolls back the whole multi-site effect. For `damage_building`, a tag selects generic physical stock present at the requested location, while an explicit ID remains mandatory when supplied.

Instant infrastructure and state anti-air rewards reserve space for queued levels and grant only the remaining levels up to five. A single instant `bunker`, `coastal_bunker` or `naval_base` reward likewise respects the local terrain cap. Repeating a grant at capacity has no effect. An existing supply hub also satisfies an instant one-level reward at that exact controlled site. Multi-site grants still require every placement to succeed.

Two legacy Java rewards use state 335 after a map split. For these three province building types, an instant reward with a literal province and no explicit `state` follows province 7381 to state 1058 or 4608 to state 1051. Both states must have the same owner and holder, and that owner must control the site. Explicit mismatches still fail.

For generic catalog buildings, `remove_building` deducts a positive level count from physical stock at one location. This lets a control change replace a landmark and later restore the original variant without accumulating duplicate levels.

`set_building_level` handles state military/civilian factories, dockyards, air bases and provincial land/coastal forts. It sets current operational arrays, so factories feed existing daily production and resource demand. Provincial selection handles numeric province, all_provinces, repeated id, and level comparisons using the previous fort level. A province must belong to the state scope. Unsupported buildings/filters and non-instant construction are rejected visibly, without mutation.

`send_equipment` handles existing land category stock with equipment/type, amount (including actor variable), and target. Transfers are capped by available source stock and target capacity; tracked named lots retain design identities. Aircraft, ships, trains, and individual unnamed model selection are rejected rather than silently substituted. Concrete land models with matching tracked design lots can be transferred exactly. The established land inventory still aggregates unnamed equipment by category; exact model/producer selection remains outside this slice.

`give_resource_rights` stores grantor, receiver, state and resource bitmask; omitted resources means all seven modeled resources. The latest grant replaces overlapping rights from the same grantor. Resource production routes effective deposits to the receiver only while the grantor controls that state and receiver is alive. The grantor is the country script scope (rather than forcibly the legal owner). Deposits retain the grantor/controller occupation efficiency and sabotage; whether vanilla concessions instead use receiver-specific efficiency has not been established from the available sources; the resulting supply feeds existing trade and production shortage consumers. Rights are suspended when controller changes, and revive if the grantor regains control. Synthetic refinery output is outside deposit concessions in this implementation. `remove_resource_rights` in receiver country scope removes that receiver's rights from the state. Save v119 stores/validates concessions; older saves initialize none; empty concessions leave checksum unchanged.

<a id="script-effects-completion-explicit-limits-and-evidence"></a>

### Explicit limits and evidence

Unknown parameters/scope/building/filter, unsupported equipment families/model selection, unsupported modifier keys, and targeted legitimacy/exile/economic modifiers produce a country-attributed transient reward-failure diagnostic for game UI and JSON plus an unconditional first-occurrence stderr message. The per-world list is deduplicated by country/key and bounded to 64 entries; it is excluded from saves/checksums. AOWW_SCRIPT_AUDIT additionally records unknown_effect counts. Tooltips and intentionally cosmetic no-ops retain their existing handling. This is not complete HOI4 effect or modifier syntax support.

<a id="script-equipment-designs"></a>

## Equipment Design Rewards and Named Production

This document records the v68 script design batch; "unimplemented" below describes the scope at that time. Subsequent named stockpiles and combat, player tank designer and XP, slot rules, module tech, and upgrade tech have been integrated separately, indexed in [Documentation Index](README.md). Naval per-ship models, MIOs, and design validity boundaries are detailed in [Comparison Report](data.md#historical-inventory).

Subsequent v69 connected army model counts and training/reinforcement allocations, see [Army Model Inventory](equipment.md#named-equipment-inventory). The v68 acceptance and gap descriptions below are preserved as historical batch records; [Actual Model Weighted Combat Stats](equipment.md#named-equipment-combat) has since been integrated.

This batch connects `create_equipment_variant` and `add_equipment_production`. Design rewards register to owner countries, searchable by design name for production; modules and upgrades impact IC costs, resource requirements, and shortage penalties of named production lines.

<a id="script-equipment-designs-支持范围"></a>

### Supported Scope

- Reads chassis/equipment, parents, default modules, slot categories, required slots, and upgrade definitions from local `common/units/equipment`, `modules`, `upgrades`.
- Records name, type, version, name group, model, and icon identifiers; `parent_version` inherits modules, upgrades, and art identifiers of designs of the same type. Non-existent parent versions start from default designs.
- `modules` replaces specified slots, `empty` clears; designs lacking required modules can register but cannot commence production. Unknown slots, mismatched module categories, and exceeding maximum upgrade levels reject rewards.
- Combines base attributes, additions, and multipliers by ordered keys to generate IC and resource costs. Upgrade resource thresholds select highest reached tiers non-cumulatively per original definitions.
- Defaults to waiting for corresponding equipment tech; `allow_without_tech = yes` enables immediate production. Natural research completion or script `set_technology` grants unlock pending designs.
- Duplicate grants of identical names and types do not duplicate registrations. `obsolete` prevents new production lines; `mark_older_equipment_obsolete` retires older versions of the same type upon new design activation, allowing existing lines to continue.
- `add_equipment_production` supports domestic `equipment = { type / version_name / creator }`, `requested_factories`, `progress` (0 to 1), and optional `amount`. Finite limits set factories to zero and cease production upon completion; monthly AI preserves reward lines, allocating remaining factories to standard category lines.

<a id="script-equipment-designs-cli"></a>

### CLI

Query IDs of domestic rewarded designs using `designs`; returns empty if no designs have been awarded.

```text
designs
produce-design 1 3
production
design-set 9 1
design-set 9 none
```

`produce-design DESIGN FACTORIES` initiates a new named line; `design-set LINE DESIGN|none` switches existing lines. IDs should follow query results in the current save. Switching designs resets line production efficiency and in-progress work. Standard `produce` continues using original category models.

<a id="script-equipment-designs-存档与验证"></a>

### Save Format and Verification

Save format upgrades to **v68**, adding national design registrations, design IDs, production line design references, and remaining quantities. In v67 and earlier saves, new registrations initialize as empty, and standard lines maintain category production; byte-hash assertions for synthetic campaigns in v65 and v67 are preserved. The v68 synthetic save is 10,945 bytes, hash `0x90a35c26954e5312`.

Real data tests cover design inheritance, non-cumulative resource thresholds, natural tech unlocking, unarmed production rejections, unmodified state on invalid rewards, finite-run shutdowns, AI reward line preservation, new save reloads, corrupted reference rejections, and v67 migrations. Direct extracts from vanilla Chinese focus `CHI_organise_the_200th_division` for `T-26TU mod. 1933` design sub-blocks verify turret, weapon, radio, and upgrade combinations. This test executes specific design sub-blocks and **does not constitute end-to-end acceptance of full focus paths or DLC conditions**.

Release and fast binaries are built; fast builds use `cargo build --profile fast --no-default-features`. Full test coverage conclusions stem from Release acceptance runs.

Comparing with pre-rebuild v67 Release binaries, 30-day checks across all three war modes remain identical, and focus/event logs align after stripping execution timers. New 30/90 day runs match across 1/4 threads. Short single runs show slight performance variations insufficient to distinguish noise from overhead; no speedup is claimed. User German day 20 saves load read-only with political power, focuses, research, and dates intact; original file SHA256 remains `E67C1D5300FD917B4ED3EE2EC5562AB55F8E9AEEC1F8561E1F0E524D17B61836`.

<a id="script-equipment-designs-后续缺口"></a>

### Subsequent Gaps

Full MIOs, multi-purpose/module/attribute coverage, and vanilla cost rules remain limited. Named army units, aircraft, and naval vessels feature runtime ledgers and CLI/GUI access; early unintegrated branches cannot be treated as current gaps.

<a id="script-flag-names"></a>

## `@Scope` in Script Flag Names

Vanilla scripts frequently interpolate scope tags into flag names, e.g. `PRC_infiltration_@ROOT`, `seen_@FROM`. The engine previously treated the entire string (including `@ROOT`) as a literal flag name, causing reading and writing failures.

<a id="script-flag-names-现在的行为"></a>

### Current Behavior

| Syntax | Handling |
|---|---|
| `@ROOT` | Replaced by ROOT country tag |
| `@FROM` | Replaced by FROM country tag (unknown if no FROM) |
| `@THIS` | Replaced by current country tag in country scope; unknown in other scopes |
| `@PREV` | Replaced by country tag if parent scope is country (see [`PREV` Scope Tracking](#script-prev-scope)); unknown if state or no parent scope |
| Other suffixes | **Unknown**: reads return unknown, writes do not store and log `unknown_effect` in audits |

Applies to `has_state_flag`, `has_country_flag`, `set/clr_state_flag`, `set/clr_country_flag`.

<a id="script-flag-names-说明"></a>

### Notes

`@PREV` was initially unimplemented due to missing scope stack tracking; subsequently added via [PREV Scope Tracking](scripting.md#script-prev-scope).

<a id="script-for-offsite"></a>

## For Loops and Offsite Building Rewards

`for_loop_effect` connects numeric iteration; `add_offsite_building` connects national-level civilian factories, military factories, and dockyards. Both accept variables and numeric expressions supported in prior batches.

<a id="script-for-offsite-for-迴圈"></a>

### For Loops

`start` defaults to 0, `end` defaults to 0, `add` defaults to 1, resolved upon entry. `compare` defaults to `less_than`, also supporting `less_than_or_equals`, `greater_than`, `greater_than_or_equals`, `equals`, `not_equals`. When comparison succeeds, executes body and increments step; equality comparisons use the 1e-6 tolerance of variable queries.

`value` specifies temp variable for current iteration, defaulting to `v`; `break` specifies abort temp variable, defaulting to `break`, cleared on entry. Setting non-zero stops after completing the current iteration; iteration value and break flag cannot share names. Control fields use lowercase matching vanilla files.

Example: start=-3, end=10, add=3, compare=less_than_or_equals executes sequentially for -3, 0, 3, 6, 9. Decrementing steps require `greater_than` comparisons. Zero steps or mismatched directions may hit iteration caps; for and while loops share a 4,096-iteration budget per invocation chain. Unknown operands, comparison types, or corrupted control fields reject execution; addition overflow terminates loops. Temp values clear upon completion of the independent invocation chain.

<a id="script-for-offsite-離圖建築"></a>

### Offsite Buildings

Country scope supports `industrial_complex`, `arms_factory`, `dockyard`. `level` must be a finite integer, accepting negative values; removal clamps at zero. Other building types, state/character scopes, unknown values, and fractional counts log as unsupported rather than pretending success.

Offsite counts do not occupy state building slots, nor are they transferred by state occupations or destroyed by strategic bombing. Civilian factories connect to `economy` / `economy_of`, construction, and free factory calculations, adhering to existing consumer goods and trade deductions; military factories and dockyards feed existing production pipelines. Military offsite factories provide base capacity, subject to existing tech, efficiency, and resource rules; dockyards use existing aggregate shipbuilding approximations.

Country factory conditions and `industrial_complex` / `arms_factory` / `dockyard` queries include offsite counts; state queries evaluate state-only buildings. GUI introduces no new offsite detail panels. Capped at 1,000,000 per nation per category; this is an engine protective bound, not a vanilla building ceiling.

<a id="script-for-offsite-存檔與邊界"></a>

### Save Format and Boundaries

v86 appends offsite counts to the end of v85; legacy loads initialize to zero, preserving XP and state. Writing non-zero offsite counts to older formats is rejected to prevent data loss. Vector lengths and non-negative bounds are checked on read/write, and offsite counts enter checksums. Legacy executables cannot read v86.

Vanilla sources stem from loop/offsite entries in `effects_documentation.md` and positive/negative offsite rewards in `common/national_focus`. Vanilla EXE comparisons were not run; abort timing, iteration lifecycles, and protective limits represent explicit engine behaviors.

<a id="script-idea-lifecycle"></a>

## Idea Lifecycle: `on_add` / `on_remove`, Timed Ideas, and `cancel`

<a id="script-idea-lifecycle-依据"></a>

### Basis

Official wiki "Idea modding": Ideas execute `on_add` / `on_remove` upon being granted or removed; "executes only for ideas added after game start, not those granted via history files or start bookmarks"; idea cancellations (`cancel`) also trigger `on_remove`. `add_timed_idea = { idea = X days = 365 }` grants timed ideas; the wiki omits details on expiration handling.

<a id="script-idea-lifecycle-现在"></a>

### Implemented

- `World::grant_idea` / `revoke_idea` (`crates/core/src/sim/politics/idea_lifecycle.rs`) acts as unified entry point for idea additions and removals: runs `on_add` on addition, runs `on_remove` and deletes timers on removal, then recalculates country modifiers. No-op if idea already held (on add) or not held (on remove).
- Routes through unified entry: `add_ideas`, `remove_ideas`, `swap_ideas`, `add_timed_idea`, player law changes (`CountryCommand::SetLaw`). When laws are replaced by new laws of the same group, old laws execute `on_remove`.
- **Ideas granted via opening history files do not execute `on_add`**, matching vanilla behavior.
- `add_timed_idea = { idea = X days/months/years = N }`: idea is added, recording expiration dates (months = 30 days, years = 365 days). Adding an already held timed idea resets duration without re-executing `on_add`; permanently held ideas do not convert to timed. Forms lacking durations log as unknown effects rather than silently adding permanently.
- Daily: Expired timed ideas are removed and execute `on_remove`; held ideas whose `cancel` conditions evaluate to true are cancelled and execute `on_remove`. Unknown conditions do not cancel.
- **Save v93** appends timed idea tables (country, idea, expiration date). Loads of v92 and earlier lack timed ideas (previously treated as permanent); writing worlds with timed ideas to older formats is rejected. Tables enter checksums.

<a id="script-idea-lifecycle-没做"></a>

### Incomplete

- Opening held ideas whose `cancel` conditions are already met are removed on day 1 (executing `on_remove`)—generally aligned with game behavior, though un-audited case by case.
- Timed idea expiration details unmentioned by wiki: removed on the day of expiration.
- Advisor (character) ideas follow legacy paths without firing `on_add` / `on_remove` (character ideas lack these blocks).
- Special cases of countries holding duplicate ideas of the same name concurrently.

<a id="script-leader-traits"></a>

## Country Leader Traits

<a id="script-leader-traits-现在"></a>

### Implemented

- Trait tables (name → modifier) reside in `Static::leader_traits`. For traits held by a national leader, `refresh_country_mods_of` applies trait modifiers following the same mappings as focuses and ideas (`CountryMods::add`); unmodeled keys are ignored.
- `add_country_leader_trait = X`, `= { trait = X }`, and `remove_country_leader_trait` modify the leader's trait list and recalculate country modifiers immediately. Standard additions do not displace or stack existing traits; political role removals fill holes with tail items and delete all matching entries. Character scope can specify group roles via `ideology`; native lookups use exact group keys without auto-converting subtypes to groups. Omitting groups accepts unique political roles only.
- `swap_ruler_traits = { remove = A add = B }` operates on the country's current leader; `swap_country_leader_traits` must operate in character scope on political roles, accepting `ideology`. `ideology` (including leader roles in `add_trait` / `remove_trait`) accepts ideology groups or subtypes, picking roles by group (vanilla Canadian focus specifies `ideology = liberalism`); unregistered names select no role (2026-10-25 user decision). Both append B first, remove all A, then recalculate. B is appended even if already present, permitting duplicates; A=B removes all instances. Missing fields or unknown traits do not execute, avoiding vanilla null-pointer crashes on malformed ruler payloads. The two are distinct operations, not aliases.
- Traits reside within existing persistent `country_leaders`; **no new save fields added, save version unchanged**.

<a id="script-leader-traits-没做的"></a>

### Incomplete

Complete character roles and all vanilla trait effects remain uncovered; leader succession and advisor traits feature subsequent paths. Character / role rules are detailed in country documentation.

<a id="script-event-id-case"></a>

## Event ID Case Sensitivity (Vanilla Case-Insensitive)

`country_event = { id = X }` / `news_event = { id = X }`, on_action event lists, and scripted events resolve via `EventData::index_of`: **matches original casing first, falling back to case-insensitive matching if unfound**. `index` retains original file casing, while `index_folded` mirrors lowercase entries in identical scan order (duplicate IDs take the last entry); when two definitions differ only by case, exact casing takes precedence. `EventData::insert()` is the single entry point maintaining both tables, used when adding events in fixtures.

Basis: Vanilla data mixes casing—`events/Poland.txt` references `nsb_news.1` as `NSB_news.1`, `common/on_actions/13_goe_on_actions.txt` references `PER_ssb_events.8` as `PER_SSB_events.8`, `common/national_focus/soviet.txt` references `NSB_news.200` as `nsb_news.200`, across 13 locations (evidence in [Data Tools](data.md#data-audit-tools-事件引用歸因)); vanilla fires these regardless, requiring engine matching. Lookups are hash-table queries without introducing floating point or order indeterminism across threads.

Boundaries: Only **literal** IDs follow this path; variables, `@` constants, and scoped prefixes remain unknown. Unfound IDs are not scheduled (`schedule_script_event` returns false and logs unsupported effect) without crashing or guessing. Country events, state events, and on_actions share this rule; `OperativeEventData` is an independent namespace using exact matching.

<a id="script-on-action-firing"></a>

## on_action Hooks and Periodic Pulses

Engine-triggered on_actions: `on_startup` (scope none approximated as root=0), `on_declare_war` (convergence point for `declare_war`, ROOT=attacker, FROM=defender), `on_capitulation` / `on_annex` (surrender and annexation hooks), `on_nuke_drop` (`fire_state_on_action`, FROM=bombed state), `on_exile_government_reinstated`, five ace hooks, `on_deployed_leader_defeated` (native HQ defeat hook), and operative hooks (`dispatch_operative_on_action`). Event delivery rules: event keys inside `effect` blocks route via script effects (all four event types supported, block forms with `days`/`hours` delays enter hourly queue); scalar IDs in `events = {}` lists enter daily queue, block forms with delays enter hourly queue, zero-delay delivers same day as scalar; root-level hooks are also read.

War and Regime Hooks (connected 2026-10-11, wiki "On actions" semantics): `on_war_relation_added` (ROOT=attacker, FROM=defender) and `on_war` (only the party transitioning from peace to war, THIS=country) fire uniformly via `declare_war_relation` across all seven war creation sites and script civil war declarations (historical opening wars and eval seeding do not fire); `on_capitulation_immediate` (ROOT=surrendering nation, FROM=victor) fires at the start of capitulation pipelines before peace conferences and exile branches, not repeating while awaiting conferences; `on_civil_war_end_before_annexation` (ROOT=civil war victor, FROM=annexed party, both alive) and `on_civil_war_end` (after `on_annex`) connect to country surrender partition and script annex paths, gated by `civil_war_between`; `on_uncapitulation` (ROOT=country) fires when peace conferences restore previously capitulated nations.

`random_events = { WEIGHT = ID ... }` Semantics (connected 2026-10-11): Each trigger selects exactly one candidate with weights representing relative probabilities; vanilla idiom `17000 = 0` denotes "fire nothing"; selected via deterministic daily/country rolls independent of thread counts. Executed via a generic dispatcher across weighted lists of all connected actions (including ace promotion/death); existing pulse/mutual-kill sites share this path to avoid duplicate rolls. Two primary sites: `on_justifying_wargoal_pulse` (daily pulse for wargoal justification, ROOT=justifier, FROM=target, fired in `finish_justifications` for active justifications) and `on_aces_killed_each_other` (both aces killed on same day treated as mutual kill, once per country pair; wiki PREV scope uncarried, events deliver with ROOT=ace nation, FROM=enemy nation).

`on_new_term_election` (GLM3 + Codex integration, 2026-10-11): Native `set_politics` parsing for `last_election` / `election_frequency` (months) / `elections_allowed`, date core, World dynamic configuration, and daily ticks are connected. Normalization anchor is the first expiration date, advancing deadlines prior to firing; same-day retries do not re-fire. `has_elections` reads dynamic allowed, `set_politics` partial updates preserve absent fields, and `hold_election = TAG` triggers immediately for specified countries. v169 saves original dates and next terms; legacy loads and post-suspension resumptions schedule future terms without back-issuing passed terms. Missing Turkish frequencies are not guessed or scheduled. 23 direct and weighted event references are handled by the dispatcher. ROOT=FROM=country, ticks placed before daily pulses; scopes/ordering and manual reset details are listed as engine deductions in [Elections](country.md#elections).

`on_wargoal_expire` (GLM3 / Codex, 2026-10-11): **Hook not yet fired**, World type/deadline lifecycles connected in v170 candidate. Native type defaults of 60 / 730 are distinct from `create_wargoal` expire overrides: [Effect](https://hoi4.paradoxwikis.com/Effect#Diplomacy) entries specify default/0 as permanent, positive values as days. Scripts preserve types, checked expirations, and multi-type relations; unknown/malformed/overflows do not mutate the world in advance. Generator state lists parsed and persisted via v172 candidate; special tokens, wartime propagation, and complete peace semantics remain incomplete. Full paths and constraints in [Source Contract](country.md#wargoal-sources).
- States and Transitions: Granting, declaring war, typed/all cancellations, and national reclamation sync ledgers; expiration removes only that type, retaining other typed/legacy rights. Expiration receipts fire once per entry without deducing sending scopes.
- Scopes: [On actions (oldid 102346)](https://hoi4.paradoxwikis.com/index.php?title=On_actions&oldid=102346) lists FROM=wargoal holder; ROOT is unlisted, requiring native specs or live checks. Previous guesses of FROM=target country are revoked, avoiding treating symmetry with justify pulses as proof.
- Save Format: v170 tail persists typed/untyped; legacy saves lacking dates treat targets as permanent without guessing sources; non-empty rejects downgrading, corrupted files reject atomically.
- Call Sites: Scans before daily AI and at day-end new dates; pure eligibility queries do not mutate state in advance. Acquisition date + days, boundary unreachability, and active resubmissions not extending deadlines are engine conventions; whether truces/NAPs pause expiration requires live verification.

`on_state_control_changed` (connected 2026-10-11, wiki: ROOT=new controller, FROM=old controller, FROM.FROM=state): Vanilla fires immediately upon control flipping; since our flips occur inside threaded team combat phases, execution triggers once per state index on **net changes** during daily serial phases (A→B→A on same day does not fire, documented approximation); uncontrolled states do not fire. Hook immediate conditions, effects, state parameters, and numeric/array parameters support FROM.FROM (also accepts FROMFROM); FROM remains old controller. Nested hooks clear state context temporarily, restoring on return. Daily/hourly queues and pending player events persist secondary FROM states since v168; delivery triggers, immediate, option conditions/effects, and after-blocks use it, inherited by downstream scheduled effects. Events lacking secondary sources clear caller temporary contexts to prevent cross-contamination; player queries, command validation, and selections restore callers. This does not expand arbitrary multi-level sources for generic events. Each World stores holders from previous pulses, establishing baselines on initialization; clones retain pending changes, and saves replace original history with file history. v167 preserves pending changes, with legacy saves establishing baselines from loaded controllers; only pending differences enter checksums. Pulses lock current controllers at start; transfers caused by hooks apply in subsequent rounds.

Periodic Pulses (wiki "On actions", connected 2026-10-11): `on_daily` / `on_daily_TAG` daily, `on_weekly` / `on_weekly_TAG` at start of days divisible by 7 (per wiki), `on_monthly` / `on_monthly_TAG` monthly—wiki omits monthly anchors, **adopting 1st of each month as documented approximation**. Each surviving country fires in index order, with ROOT and FROM both set to that country (assigning `fire_only_once` flags to the pulsing nation). Covers 16 actions / 61 references in this dataset: 22 imperial faction events in `on_monthly_JAP` gated behind `random_list` (skipping months when conditions like `JAP_any_faction_is_tier_3_at_least` fail, matching vanilla), 11 in `on_daily_AST`, 6 in `on_daily_ITA`, etc. TAG variants match raw country tags (normalized lowercase).

## Remaining Unknown Conditions and Unexecuted Rewards in Scripts

<a id="script-more-keywords-这一批实现的"></a>

### Implemented in this Batch

| Keyword | Scope | Behavior | Dataset Usage |
| --- | --- | --- | --- |
| Trigger `any_subject_country` / `all_subject_country` | Country | Evaluates block over alive subjects (`overlord` is self); tri-state logic matches other `any_` / `all_` | 232 |
| Trigger `has_focus_tree = id` | Country | Current national focus tree ID | 80 |
| Trigger `has_rule = rule` | Country | Rule currently active: when unset, `can_` rules are true, `can_not_declare_war` is false; unmodeled rule names return unknown | 56 |
| Trigger `num_faction_members`, `num_divisions`, `num_researched_technologies`, `num_of_naval_factories` | Country | Comparison operations; dockyard count sums `state_dock` across all states | Tens |
| Trigger `divisions_in_state = { size > N state = ID }` | Country | Number of domestic divisions standing on provinces in that state; `state = PREV` unresolvable, returns unknown | 102 |
| Trigger `has_resistance = yes/no` | State | Resistance value greater than 0 | 117 |
| Trigger `is_island_state` | State | Land provinces in state do not neighbor land provinces of other states | 14 |
| Trigger `is_army_leader`, `is_navy_leader`, `is_advisor`, `is_hired_as_advisor` | Character | Has general role; engine has no naval leaders, `is_navy_leader` constantly no; has advisor role; advisor idea in country's held ideas | 24 / 22 / 20 / 109 |
| Trigger `not_already_hired_except_as = slot` | Character | True unless the person holds an advisor office of another slot | 24 advisor roles |
| Trigger `has_event_target`, `has_global_event_target` | Any | Whether name has been saved | 78 |
| Effect `add_claim_by`, `remove_claim_by` | State | Adds/removes country from state claims (ordered, unique) | 930 |
| Effect `add_compliance`, `set_compliance`, `add_resistance`, `set_resistance` | State | Percentage points (internally hundredths of a percent), clamped in 0–100% | 500 |
| Effect `white_peace = TAG` / `{ tag = TAG message = KEY }` | Country | Engine rule: concludes the bilateral war with a truce of the `BASE_TRUCE_PERIOD` define (180 days in the content) and runs the peace hooks; no-op when at peace, notifications unwired | 204 |
| Effect `give_military_access = TAG` | Country | Grants military access to target (same direction as `has_military_access_to`) | 100 |
| Effect `remove_from_faction = TAG` | Country | Target leaves shared faction; faction leaders cannot be removed this way (logged in audit) | 166 |
| Effect `remove_country_leader_role = { character ideology }` | Country | Removes character's role in that ideology group from succession roster | 96 |
| Effect `swap_country_leader_traits = { remove add ideology? }` | Character | Targets specific political role, appending before removing; multi-role requires group specification | 81 |
| Effect `set_capital` (`= N` or `= { state = N }`) | Country | Capital switches to capital province of that state | 164 |
| Effect `uncomplete_national_focus = { focus uncomplete_children }` | Country | Clears completion flag; with `uncomplete_children = yes`, also clears focuses listing it as prerequisite | 93 |
| Effect `set_state_controller`, `set_state_controller_to` | State | Controller of all land provinces in state changes to target, owner unchanged | 171 |
| Effect `save_event_target_as`, `save_global_event_target_as`, `clear_global_event_target` | Any | Saves current scope under name (country, state, character) | 497+ |
| Scope `event_target:NAME = { ... }`, value `event_target:NAME` | Trigger, effect, country value | Block evaluates/executes in saved scope; unsaved names: conditions false, effects enter audit; country values take state owner or character nation | 1058 references |
| Pure Display Effects `play_song`, `show_effect_tooltip`, `show_modifiers`, `show_mio_tooltip`, `unlock_mio_trait_tooltip`, `unlock_military_industrial_organization_tooltip`, `show_state_in_tooltip`, `set_province_name`, `set_state_name`, `set_portraits` | Any | Cosmetic effects without gameplay impact, excluded from audits | Hundreds |

Event Target Saves: `event_targets` (v100, kind, name, ID), legacy loads read as empty; enters checksums. Local and global targets are not differentiated, with later writes overwriting earlier ones; vanilla local targets expire at chain end, while here they persist until overwritten, preventing targets from expiring prematurely in script chains while risking collision if reused.

<a id="script-more-keywords-仍然没做按本机数据里的用量"></a>

### Still Unimplemented (by Dataset Frequency)

- Triggers: `has_resources_amount` (154, national scope meaning ambiguous), `army_manpower_in_state` (150, vanilla syntax undocumented), `has_unit_leader_flag` (78) and corresponding `set_unit_leader_flag` (29), `faction_influence_ratio` (78, no faction influence), `is_military_industrial_organization` and all MIO conditions and `add_mio_*` effects, `has_legitimacy` / `add_legitimacy` (exile government legitimacy), `distance_to`, `is_in_tech_sharing_group` / `add_to_tech_sharing_group` (270, tech sharing), `any_war_score`, `stockpile_ratio`, `can_be_country_leader`. `has_army_ledger` / `has_navy_ledger` / `has_air_ledger` connected: checks if character has corresponding ledger per `triggers_documentation.md`; advisor `ledger = army|navy|air` in character files matches (used by Soviet purge scripts to target military figures). `ledger = military` (2 places) counts as none.
- Effects: `create_ship` / `transfer_ship` (per-ship navy), `start_civil_war` / `end_civil_wars` (337 / 181, no civil wars), `create_intelligence_agency` / `upgrade_intelligence_agency` (script entries), `add_victory_points`, `damage_building` / `remove_building`, `delete_unit_template_and_units`, `unlock_national_focus`, `transfer_troops` / `transfer_units_fraction`, `create_dynamic_country`, `set_cosmetic_tag` / `drop_cosmetic_tag` (853 / 223, alias reading only, no setting cosmetic tags), `add_resistance_target`, `load_focus_tree`, `set_division_template_cap` / `division_cap`.
- Scopes: `any_state_in`, `any_war_score`, and rare unmodeled iterators.

<a id="script-opinion-decay"></a>

## Diplomatic Opinion Decay, Bounds, and Trade Opinions

Connecting remaining four keys in `common/opinion_modifiers` on top of [Timed Opinions](scripting.md#script-timed-opinions): `decay`, `min_trust`, `max_trust`, `trade`. 822 of 823 definitions in local data now load, with only `guarantee` remaining unknown (below).

<a id="script-opinion-decay-原版依据"></a>

### Vanilla Basis

- Data: Header comments in `game-data/common/opinion_modifiers/*.txt` list key names; 37 definitions feature `decay` (0.125, 0.5, 0.6, 0.8, 1, 2, 3, 5, requiring decimals), 54 feature `trade = yes`, 1 has `min_trust = -10`, 1 has `max_trust = 100`.
- Semantics: Section "Opinion modifiers" in local wiki `Modifiers - Hearts of Iron 4 Wiki.md`. `decay = N` is "monthly decay rate toward zero", defaulting to 0; `min_trust` / `max_trust` clamp modifier bounds; `trade = yes` directs modifier to trade opinion rather than diplomatic opinion; `days` / `months` / `years` define durations, with months at 30 days and years at 365 days.

<a id="script-opinion-decay-引擎的规则"></a>

### Engine Rules

- Decay calculates in 30-day tiers from addition (or refresh), rather than calendar months, aligning with duration conversions (month = 30 days): `|value| = max(0, |defined value| - decay × elapsed months)`, preserving sign and never crossing zero. Single 1/1000 fixed-point integer calculation: `decay` stored in thousandths of a point (0.125 → 125), rejecting finer precision.
- `min_trust` / `max_trust` clamp after decay; requires min ≤ max when both exist.
- Re-adding same direction and ID restarts decay and resets duration (following timed batches); removal clears starting dates. Modifiers decaying to zero remain "present" (`has_opinion_modifier` true) until duration expires or removed; whether vanilla auto-removes at zero is un-audited.
- `script_opinion` sums non-trade modifiers; `script_trade_opinion` sums `trade = yes` modifiers; both sum thousandth-point values and truncate toward zero. Direction remains directed and represents script contributions only, not full national relationships.

<a id="script-opinion-decay-存档v89"></a>

### Save Format (v89)

Appends decay modifier starting dates table `(from, to, id, start_day)` after v88 durations, included in checksums. v88 and earlier load as empty (older versions rejected decay definitions); writing worlds with decay modifiers to formats prior to v88 is rejected to prevent loss. Read checks: sorted and unique by (from, to, id); start day not later than current day; corresponding modifier exists and definition has `decay`; each decay modifier must possess a start day.

<a id="script-opinion-decay-未覆盖"></a>

### Uncovered

- `guarantee` is defined twice, the second carrying undocumented `target = yes`, rejected as an unknown key, returning unknown when added via script.
- Full relationship scores (base relations, factions, ideology, guarantees, trade, improving relations), `has_opinion`, AI acceptance, and CLI/GUI details remain pending. Trade opinions are saved and summed without connecting to trade mechanics (`RELATION_TRADE_FACTOR`, etc.).

<a id="script-permanent-opinions"></a>

## Permanent Diplomatic Opinion Modifiers

Initial support connects `add_opinion_modifier`, `reverse_add_opinion_modifier`, `remove_opinion_modifier`, and `has_opinion_modifier`. Modifiers are directed states between nations, persisted and included in checksums; complete diplomatic relationship scoring is unmodeled.

<a id="script-permanent-opinions-已支援"></a>

### Supported

Reads `.txt` files in `common/opinion_modifiers`, applying same-name overrides sorted by filename. Initial support accepts only permanent modifiers defined with a single finite integer `value`; other definitions remain unsupported rather than coerced into permanent effects.

Country A executing `add_opinion_modifier` with `target = B` records A's opinion of B; `reverse_add` inverts direction. Re-adding identical country pairs and IDs does not stack; `remove` deletes specified direction and ID. Abnormal countries, self-targets, unknown IDs, corrupted formats, and extra control fields reject and log `unknown_effect`. Effect blocks support `target` and `modifier`; general country tags, `ROOT`, and supported tag references reuse existing parsers.

`has_opinion_modifier` returns true for active supported IDs, enabling focuses/events to gate rewards. Unsupported IDs or targets return unknown. `script_opinion` computes the sum of stored script modifiers only, not serving as total diplomatic relationship scores.

Subsequent [Timed Opinions Batch](scripting.md#script-timed-opinions) connects durations without decay, with saves at v88; this page preserves v87 batch scope and verification.

<a id="script-permanent-opinions-邊界"></a>

### Boundaries

- Dynamic values, multi-modifier lists, and complete diplomatic relationship models remain limited; durations, decay, trade, and trust bounds detailed in subsequent sections.
- Underlying models for shared ideology, wars, factions, territorial claims, and relation improvement remain missing; diplomatic AI acceptance rules and trade impacts do not yet consume these scores. No new GUI/CLI relationship inspection endpoints.
- `has_opinion` previously fixed to false now returns unknown, preventing unmodeled relationship conditions from evaluating as known failures. Existing caller handling of unknown conditions remains unchanged, which may shift focus/event branches.
- PREV uses scope stacks, boundaries detailed in corresponding sections.
- Non-stacking on duplicate additions and directionality represent rules adopted in this batch; vanilla EXE verification was not run.

Vanilla Data Basis: Local `effects_documentation.md`, `triggers_documentation.md`, `common/opinion_modifiers/00_opinion_modifiers.txt`, and `target` / `modifier` syntax in focuses. Paradox Wiki Modifiers requests returned 401, avoiding internet reproductions in place of live semantic evidence.

<a id="script-permanent-opinions-存檔"></a>

### Save Format

v87 appends modifier lists sorted by country pairs and IDs after v86; v86 and earlier load as empty, preserving existing world state. Writing non-empty lists to older formats is rejected. Reading/writing verifies country ranges, non-self relations, IDs, ordering, and duplicates; values reload from game data. Changing datasets may alter item values; complete data/DLC save fingerprints remain unimplemented. Legacy executables cannot read v87.

<a id="script-prev-scope"></a>

## `PREV` Scope Tracking

Previously, `PREV` equated to current scope (state owner in state scope), causing `PREV` in `any_other_country = { 595 = { ... = PREV } }` to resolve to the state owner rather than the outer country.

<a id="script-prev-scope-规则"></a>

### Rules

- Each thread maintains a scope stack (`SCOPE_TRAIL` in `script.rs`). Entering trigger blocks (`all`) and effect blocks (`effects_with_previous`) pushes onto the stack if the scope differs from current; `NOT`, `OR`, `limit` do not switch scopes and do not push, leaving `PREV` unchanged.
- `PREV` = previous scope level in stack; `PREV = { PREV = { } }` steps back iteratively.
- The stack exists only within a single script computation (popping at block end), independent per thread, invariant across thread counts.
- The outermost script level lacks a previous level: `PREV` retains legacy behavior (equaling current scope), reading `@PREV` flags as unknown.

<a id="script-prev-scope-用到-prev-的地方"></a>

### Usage Locations for `PREV`

| Location | Change |
|---|---|
| Country reference (`target = PREV`, `add_opinion_modifier`, `PREV` in variables, via `tag_index`) | Resolves to country of previous scope (state takes owner, character takes country) |
| `PREV = { ... }` trigger | Switches to previous scope itself (can be a state) |
| `PREV = { ... }` effect | Previously unhandled; now switches to previous scope, logging unknown effect if missing |
| Flag name `x_@PREV` | Replaced by tag if previous scope is country; unknown if state or missing |

<a id="script-prev-scope-已知的边界"></a>

### Known Boundaries

- Switching to a scope identical to current (e.g. `ROOT = { }` inside ROOT) does not push, leaving `PREV` pointing to an earlier scope, whereas vanilla points to self.
- Nested triggers (`trigger()`) called within effects inherit caller stacks, where outermost `PREV` may point to caller scopes absent in vanilla.
- `add_state_core = PREV` continues using the legacy `previous_state` method.

<a id="script-resource-rewards"></a>

## Focus and Event Resource Rewards

This batch implements vanilla `add_resource`, previously routed to a no-op branch. Basis stems from STATE / COUNTRY specifications in local `game-data/documentation/effects_documentation.md` and `ITA_prospect_for_oil` in `common/national_focus/italy.txt`. Wiki returned 401; unread wiki texts are unreferenced.

<a id="script-resource-rewards-实现范围"></a>

### Implementation Scope

- Country scope designates targets via `state = VANILLA_STATE_ID`; state scope can omit `state`.
- Supports seven resources (including coal), integer additions/subtractions, permanent effects, and timed effects via `days`. Timed effects expire at `current day + days`, stacking independently before clamping resources at zero.
- Permanent resource deposits and timed variations persist separately; resistance sabotage deducts independently. Resources belong to states, gathered by current controllers under existing occupation efficiency.
- Dynamic resources feed output, daily trade, and production deficit calculations; resource condition triggers, CLI `state`, render snapshots, and resource maps read updated deposits.
- CLI `state` resource array order: oil, aluminium, rubber, tungsten, steel, chromium. State parameters use engine indices, distinct from vanilla state IDs in scripts.
- Invalid states, unknown types, decimals, or out-of-bounds parameters audit as unsupported, leaving resource states unmodified. Variable amounts, variable durations, and dynamic state selectors are unsupported; `show_state_in_tooltip` does not alter simulation.

Resource scripts update production caches immediately, with trade allocation and production deficits updating on the next daily settlement. Retains existing occupation, resource modifiers, and trade rules without claiming full vanilla equivalence.

<a id="script-resource-rewards-存档"></a>

### Save Format

Format increments to **v66**, persisting permanent resources and timed variations. Loading v65 and earlier initializes resources from vanilla state data with empty timed variations; un-triggered focus rewards in legacy saves are not replayed retroactively. Reading rejects mismatched resource array lengths, negative permanent deposits, and out-of-bounds indices.

Fixed synthetic fixture v66 is 10,849 bytes, FNV hash `0x4003054f75cbfc9b`; writing under v65 serializes to `0x746c531b7dfabb60`, differentiating save fields from simulation changes.

<a id="script-resource-rewards-验证与后续"></a>

### Verification and Subsequent Work

8 specialized tests passed: resource output / conditions / snapshots, timed expiration and round-trip saves, control and sabotage, positive/negative temporary effects, unchanged state on invalid parameters, legacy save migration, corrupted save rejection, and +8 oil after parsing full vanilla Italian focus rewards.

User save `target/My Save.aoww` loaded at day 20 (1936.01.21), saved to new format, advanced 2 days, and reloaded at day 20; original SHA256 unchanged. Prior v65 external DLC fixtures load under identical configurations, retaining 40 registered names. GUI mouse acceptance unperformed.

The vanilla test verifies resource effects and state flags without verifying all named effects in the focus or naturally completing the Italian focus tree. DLC resource attachments, template/unit creation, equipment variants, parameterized scripted effects, and other vanilla mechanics require subsequent work.

<a id="script-state-partition"></a>

## State Scripting and Molotov-Ribbentrop Partition Audit

A `State` contains multiple `Provinces`. Focuses, events, and decisions evaluate ownership, add buildings, grant cores, or transfer territory by state ID; troop movement, combat, and map pixels resolve by province. Map province boundaries and script state semantics are distinct checks.

<a id="script-state-partition-实际数据与执行链"></a>

### Data and Execution Chain

Vanilla `GER_molotov_ribbentrop_pact` in `common/national_focus/germany.txt` sends `germany.11` to the Soviet Union. Soviet acceptance sets `sov_yes_pact` global flag and replies with `germany.12`. These events do not transfer Poland immediately.

`germany.14` in `events/Germany.txt` checks random event conditions when the pact is accepted, the USSR exists, Germany is not at war with the USSR, and conditions of ownership / post-surrender control of specified Polish states are met. When Germany honors the pact, `MR_pact_transfer_state_effect` in `common/scripted_effects/GER_scripted_effects.txt` transfers the following regions by state ID. `SOU` resolves to USSR via tag aliases.

| State ID | Province Count |
| --- | ---: |
| 89 | 7 |
| 91 | 10 |
| 93 | 10 |
| 94 | 16 |
| 95 | 11 |
| 96 | 7 |
| 97 | 9 |
| 784 | 4 |
| Total | 74 |

Data adheres to `id`, `name`, `provinces` in files; historical filenames preserving archaic names cannot be used to judge regions.

`World::transfer_state` updates `state_owner`, all land province `controller`s, and compliance ownership/values. Buildings remain in states, national factory counts shift with state ownership, and political map colors update with province controllers. State owners and province controllers persist in saves.

Vanilla branches include: dishonoring clears pact flags and sends `germany.16`; meeting Lithuanian conditions transfers state 784 to Lithuania; allied occupation of specified states sends `germany.1002`, transferring via `MR_pact_transfer_faction_state_effect` upon agreement.

<a id="script-state-partition-本次修正"></a>

### Implemented Corrections

State effect loops in `crates/core/src/script/effects.rs` previously filtered by capital province controller, causing `every_owned_state` / `random_owned_state` to mistake occupation for ownership and `random_owned_controlled_state` to omit ownership checks. Now:

- `every_owned_state` / `random_owned_state` filter by `state_owner`.
- `every_controlled_state` / `random_controlled_state` filter by capital province controller.
- `random_owned_controlled_state` requires both ownership and control.

Applies to focuses, events, and decisions using these loops. Standard Molotov-Ribbentrop scripts list state IDs directly and possessed transfer paths prior to this fix; new regression verifications should not be described as implementing the entire treaty from scratch.

<a id="script-state-partition-回归证据"></a>

### Regression Evidence

`crates/core/src/script/state_transfer_tests.rs` adds 5 real data regressions:

1. Completing loaded German focus rewards, traversing USSR/German event choices, Polish surrender settlement, random event polling, and German compliance options, verifying the eight states, all land provinces, unchanged external provinces, preserved buildings, map colors, and save reload.
2. Germany dishonors pact: territory does not transfer, pact flags clear, USSR receives rejection event.
3. Lithuanian exception: state 784 and its land provinces transfer to Lithuania, remaining seven states transfer to USSR.
4. Hungarian allied occupation: territory does not transfer upon German consent until Hungary accepts `germany.1002`.
5. German owned-occupied, owned-controlled, and occupied-foreign states, testing owned / controlled / intersection loops and `limit`.

These scenarios bypass focus prerequisites and durations, establishing occupied Poland scenarios; executing loaded rewards, events, triggers, surrenders, scripts, and commands without claiming AI inevitably picks this path in natural 1939 playthroughs. Polling tests isolated unrelated random events. 5 tests passed, logs in `target/verification/state-partition-20261002/real-events.log`; pre-fix failure logs preserved in `before-fix.log`.

<a id="script-state-partition-仍有边界"></a>

### Remaining Boundaries

- General state "control" evaluates by capital province; "full control" verifies all land provinces. Evaluates existing semantics without claiming identical behavior across all vanilla edge control cases.
- Random state effects select ordered by infrastructure rather than vanilla random draws. Events execute in daily queues, with hourly delays not yet dispatched hourly.
- When un-signed, un-triggered, or dishonored, surrenders follow [General Post-War Partition](country.md#war-partition); general partition rules do not automatically draw historical treaty borders.
- Baltic special countries / cosmetic tags branches have not been individually regressed; conclusions cannot extend to all state scripting being complete.

<a id="script-tag-aliases"></a>

## Country Tag Aliases

`common/country_tag_aliases/tag_aliases.txt` defines 21 three-letter tags that "point conditionally to different countries", e.g. `SPA` = Spain with nationalist flag (`SPR`), `RSI` = Italy with civil war flag. The engine previously recognized only `SOU` / `SOP`, unconditionally pointing to the USSR, treating other aliases (like `SPA`) as unknown.

<a id="script-tag-aliases-现在的行为"></a>

### Current Behavior

- `crates/core/src/tag_aliases.rs` parses aliases; `World::tag_index` resolves aliases when not matching standard tags, and `is_tag` recognizes aliases.
- **Original Tag + Trigger** (`SPA`, `SPB`, `SPC`, `SPD`, `BUZ`, `BUF`, `RSI`, `RDS`, `FNO`, `VIC`, etc.): resolves to original tag only if the country exists and triggers evaluate to true in its scope (calling scope is `PREV`).
- **Variable Aliases** (`SB1`–`SB4`, `MOT`): retrieves country ID stored in variable; `SWI.xxx` reads Swiss variables. If variable is unset or invalid, alias does not exist.
- **Scored Aliases** (`SOU`, `FGR`): single country mapping with minimum score 1 degenerates to "country exists".
- `fallback`: used when no matches occur.
- When aliases fail to match, `ALIAS = { ... }` triggers evaluate to false (making `NOT = { SPA = { } }` true); effect blocks perform no operations.

<a id="script-tag-aliases-没做的"></a>

### Incomplete

- Aliases requiring `has_cosmetic_tag` (`SOS`, `SOT`, `SOB`, `SOP`): historical boundary resolved in [v104 Cosmetic Tags Follow-up](country.md#cosmetic-tags); four aliases evaluate per cosmetic tags, and `SOP` no longer unconditionally points to USSR.
- Aliases with `targets`, `target_array`, event targets (absent in vanilla data, skipped during load).
- Individual `modifier`s in scoring are un-evaluated (no impact on outcomes, per above).

<a id="script-timed-opinions"></a>

## Timed Diplomatic Opinion Modifiers

Building upon permanent modifiers, adds `days` / `months` / `years` durations in definitions with daily expiration removal. Decay, trade, and trust bounds have subsequent implementations; full relationship scores and diplomatic AI remain limited.

<a id="script-timed-opinions-規則"></a>

### Rules

- Defined `value` requires finite integers. Time parameters must be non-negative integers, total not exceeding u32 representable days.
- Uses engine MTTH event conversions: days + months × 30 + years × 365. This uses fixed time units without computing variable calendar months; un-audited against vanilla EXE.
- Zero duration or unspecified time represents permanent modifiers; missing or zero decay is accepted. Non-zero decay, trade, trust, and unknown fields log as unsupported.
- Adding an N-day modifier on Day D sets expiration to D+N; reaching that date invalidates presence conditions and script sums. Cleared daily after advancing dates.
- Re-adding same direction and ID does not stack scores, restarting duration from current day. Removals delete durations; reverse additions follow independent directed durations.
- Overflow on expiration addition rejects new rewards without mutating records. Extra `days` override fields in script effects remain unsupported; this batch handles times declared in data definitions.

Example: vanilla `protest_action_strong` has -50 with `months = 12`, expiring after 360 days in this engine. `protest_action_light` contains non-zero decay, remaining unknown/unsupported without ignoring decay to apply durations prematurely.

<a id="script-timed-opinions-存檔"></a>

### Save Format

v88 appends expiration dates per country pair/ID after v87 opinion lists, included in checksums. v87 and earlier clear durations on read, preserving permanent modifiers; if legacy records map to definitions converted to timed modifiers lacking expiration dates, loading rejects to prevent extending or treating as permanent.

Writing timed records to older formats is rejected. Read/write validates sorting, duplicates, non-zero expirations, duration-modifier alignment, existing definitions, and mandatory expirations for timed modifiers. Older executables cannot read v88, requiring consistent vanilla data.

<a id="script-timed-opinions-驗證與剩餘範圍"></a>

### Verification and Remaining Scope

Duration refresh / expiration is data-grounded; complete relationship models do not claim live vanilla verification. Decay, bounds, and trade opinions follow rules in the diplomatic opinion decay section.

<a id="script-variable-rewards"></a>

## Script Variables and Calculated Rewards

Numeric expressions accept one `min`, one `max`, or both in either order inside `clamp`. An empty block, a repeated bound, an unknown key or a non-finite operand invalidates the expression.

Records initial v83 variable work; Naval and Air XP were subsequently connected in [Batch 2 v84 Work](scripting.md#script-branch-experience), while other unsupported effects follow boundaries below.

Previously, several loaded vanilla named effects were intercepted by legacy no-op branches; variable additions/subtractions only accepted constants, while multiplications and temp variables were unexecuted. Loaded named effects now execute preferentially, with computed results available for existing numeric rewards.

<a id="script-variable-rewards-接入範圍"></a>

### Connected Scope

- Persistent country variables: set, add/subtract, multiply/divide, clamp, round, clear. Supports shorthand and `var` / `value` formats, other variables as operands, and `ROOT` / `FROM` / `THIS` / country tag prefixes.
- Temp variables: identical operations execute in effects and conditions; shared across scopes and named effects within the same evaluation chain, clearing upon completion. Never written to national variables, saves, or world clones; thread-isolated.
- Numeric expressions: sequentially evaluates `value`, `add`, `subtract`, `multiply`, `divide`, `min`, `max`, `round`, `floor`, `ceil`, `abs`, `clamp`. Supports nested operands.
- `check_variable` shares numeric parsing, checking multiple conditions in shorthand; unknown right-hand operands return unknown without defaulting to zero.
- Numeric rewards like political power, command power, stability, war support, manpower, fuel, convoys, Army XP accept variables or expressions. Manpower / fuel / convoys and major numeric pools use saturating addition to prevent integer overflows.
- Named effects support `$PARAMETER$` substitution, including keys, parameters in strings, and complete expression blocks; missing parameters reject the named effect with diagnostics logged. Recursion exceeding 64 levels terminates that branch, continuing remaining caller effects.

Example: setting `base = 5`, calculating temp `bonus` as `base × 2`, then running `army_experience = bonus` grants 10 XP. Vanilla Bulgarian loyalty increments and 0–100 clamping now execute original named effect bodies.

Division by zero, non-finite values, unknown right-hand values, or unknown country prefixes leave variables unmodified; variable effect blocks parse fully before committing to avoid partial writes. `clamp` limits max first, then min, per documentation.

<a id="script-variable-rewards-依據與邊界"></a>

### Basis and Boundaries

Syntax basis stems from local vanilla `game-data/documentation/effects_documentation.md`, `triggers_documentation.md`, `script_concept_documentation.md`, and scripts in `common/scripted_effects/BUL_scripted_effects.txt`. Executable result comparisons were not run.

Persistent variables reuse existing national storage; state/character scopes map to owner nations without independent variable pools; global variables feature subsequent save and scoping rules. This batch supports listed dynamic values (`num_armies`, political power, Army XP, implemented count queries); other dynamic values, full math functions, and numeric semantics remain limited; country reference variables and PREV are connected in subsequent chapters.

Values follow engine f64 variables, not yet aligned with vanilla fixed-point algorithms. Naval/air XP, offsite buildings, opinions, and character roles feature subsequent paths, while full rewards remain limited; named effects execute bodies while unhandled internal keys retain gaps.

Save format remains v83, serializing persistent country variables using original logic. Audit classification of `changed_effect` relies on world checksums which exclude country variables; modifications to variables may not appear under `changed_effect`, requiring inspection of downstream rewards or variable values rather than treating classifications as coverage metrics.

<a id="script-while-loops"></a>

## Conditional Loop Script Effects

`while_loop_effect` transitioned from no-op handling to active execution, utilizing existing ROOT / current scope / previous_state and temp variable chains. Introduces no persistent fields; current writer is v120.

<a id="script-while-loops-規則"></a>

### Rules

- Must provide `limit` condition block; re-evaluates before each iteration. Halts when condition is false, halting and logging `unknown_loop_condition` on unknown conditions.
- Loop body executes sequentially, capable of updating variables, invoking named effects, and paying supported rewards. `limit` and `break` are control fields, not executing as normal effects.
- `break` designates temp variable name, defaulting to `break`. Cleared to zero on loop entry; if body sets it non-zero, halts after completing current iteration. Nested loops controlling outer breaks should use distinct names to prevent inner initializations from resetting outer flags.
- All nested / named effect loops within the same invocation chain share a 4,096 iteration ceiling. Exceeding limits halts the loop, logs `loop_iteration_limit`, and continues remaining caller effects. The next invocation chain resets limits and temp values; original 64-level recursion limits remain active.
- Execution caps represent engine protective rules; reaching caps preserves executed results without rolling back scripts.

Example:
```text
set_temp_variable = { i = 0 }
while_loop_effect = {
    limit = { check_variable = { i < 3 } }
    add_to_temp_variable = { i = 1 }
    navy_experience = i
}
```
Sequentially awards 1, 2, 3 Naval XP, totaling 6 XP.

<a id="script-while-loops-依據與範圍"></a>

### Basis and Scope

Basis stems from `while_loop_effect` in local `game-data/documentation/effects_documentation.md` and conditional loops in `common/scripted_effects/SWI_scripted_effects.txt`. Break flag initialization and timing were unverified against vanilla EXEs; above represents explicit engine rules.

Historical v85 record; subsequent [For Loops and Offsite Buildings](scripting.md#script-for-offsite) added `for_loop_effect`, with saves at v86. Character/state filtering and unhandled loop effects retain gaps. Vanilla Swiss regressions check `SWI_infantry_template_level` advancing to target values without claiming template additions are entirely correct.

<a id="balance-of-power"></a>

## Balance of Power

`crates/core/src/bop.rs` (data), `crates/core/src/sim/power_balance.rs` (simulation, v141), and `crates/core/src/script/power_balance.rs` (triggers and effects). Triggers and effects implement per syntax in game `documentation/`.

- **Data**: Reads all definitions in `common/bop`, including initial values, left/right sides, ranges per side (min, max, modifier, on_activate, on_deactivate), middle range, and `decision_category`. Reads static modifiers in `common/modifiers` for `add_power_balance_modifier`.
- **Activation**: `set_power_balance = { id left_side right_side set_default set_value }`.
  - When country has no active balance or another balance is active, switches to this balance with value `set_value` or defined `initial_value`.
  - When same balance is active, swaps sides, updating value only if `set_value` is provided.
  - `set_default` unmodeled. Countries hold at most one balance concurrently.
  - `set_power_balance` in country history (Denmark, Finland, Ethiopia, Communist China) executes at start.
- **Values**: Range -1 to 1.
  - Daily change: `power_balance_daily` + `power_balance_weekly` ÷ 7. These keys stem from ideas, leader traits, active range modifiers, and static modifiers attached to balance.
  - `add_power_balance_value = { id value }` adds/subtracts directly. Legacy `set_power_balance_value` remains usable.
- **Ranges**: Range containing value takes effect; when spanning multiple ranges, selects narrowest, breaking ties by file order.
  - Range transitions execute old range `on_deactivate` first, then new range `on_activate`, both in country scope.
  - Active range modifier applies to country modifiers.
- **Direct Modifiers (Engine Rules, 2026-11-06)**: `modifier = { ... }` blocks declared in balance itself or `side`.
  - Balance blocks: active throughout balance duration.
  - Side blocks: active when current range belongs to that side, matching `is_power_balance_side_active`; middle range belongs to neither side, keeping both side blocks inactive.
  - Active blocks apply to country modifiers like range modifiers, where `power_balance_*` keys alter daily change. Token consumers like opening compliance, spirit costs, and ideology acceptance read sources in order: "balance, side, range, static modifier"; unknown tokens are rejected.
  - Switching balances recalculates country modifiers even if entering no range, leaving no residue from old balances.
  - `@constants` in modifier blocks resolve per definitions in same file; duplicate keys take last value without adding (matching raw token parsing). Authorized ideology acceptance scoring reads same sources, remaining unknown if values exist but raw tokens are missing.
- **Static Modifiers**: `add_power_balance_modifier` / `remove_power_balance_modifier = { id modifier }`. `power_balance_*` keys modify daily change, other keys apply to country modifiers.
- **Removal**: `remove_power_balance = { id }`.
- **Triggers**:
  - `has_power_balance = { id }`, `has_any_power_balance`.
  - `is_power_balance_in_range = { id range }`: value within range.
  - `is_power_balance_side_active = { id side }`: current range belongs to side. Middle range belongs to neither side (engine estimate).
  - `power_balance_value`, `power_balance_daily_change`, `power_balance_weekly_change` = `{ id value > x }`.
  - `has_power_balance_modifier = { id modifier }`.
  - Triggers evaluate false if country lacks the balance.
- **Unmodeled**: `set_power_balance_gfx` (icon only, engine lacks balance window), balance decision categories, `tooltip_side`.
- **Save Format**: v141 persists country balances, sides, active ranges, and static modifiers. Values use legacy fields.
  - Legacy saves containing bare undefined values clear on read.
  - Saves containing balances reject older formats; excluded from checksums when no balance exists.

Validation (committed, executed uniformly per user request):
- Synthetic tests: activation, triggers, range transition effects and modifiers, daily change, static modifiers, bounds, removal, v141 round-trips and write rejections.
- Real data tests: Italian balance definitions; Denmark starting with balance at -0.1.

## War Goal Expiration Event Initial Scope

Engine hook contract: `on_wargoal_expire` starts with ROOT and FROM as the holding country and PREV as the target country; [Wiring Status, Evidence, and Boundaries](country.md#wargoal-expiry-scope-v197). PREV in delayed event options cannot be directly inferred from initial hooks.
