# Countries, Politics, Diplomacy, and Intelligence

For historical batch validation and version migration records, see Country Validation History.

<a id="state-recruitment"></a>

## Direct State Modifiers and Regional Manpower (Daily Mobilization)

Integrated native STATE `add_state_modifier = { modifier = { local_non_core_manpower = value } }`, where repeated executions accumulate, and negative values reduce bonuses. The entire modifier is validated before write-in; erroneous scopes, unknown keys, block-type values, or non-finite numbers are explicitly rejected. In this section, `local_non_core_manpower` retains a dedicated micro-share (parts-per-million) ledger; other integrated native state keys use [Complete Direct State Modifiers](direct-state-modifiers.md), no longer limited to a single NCC key, and do not repeatedly store or distribute manpower.

Each state stores mobilized manpower (in millionths of a person) broken down by beneficiary country; this includes deployed and spent shares and is not equal to free manpower. Initial state, conscription laws, and occupation thresholds now read from the same ledger, rather than issuing manpower separately. The real-time `state_holder` determines recruitment eligibility; merely altering the legal owner does not transfer the ledger or the free pool.

Core states use the conscription law ratio. The accessible ratio for non-core states is clamp(`LOCAL_MANPOWER_ACCESSIBLE_NON_CORE_FACTOR` + direct bonus + valid state dynamic modifier same key + `compliance_effect_base` same key + `compliance_effect` same key × compliance, 0, `MAX_NON_CORE_MANPOWER_FACTOR`). Local defines default to 0.02 and 1.0; loading missing values keeps them Unknown. Dynamic sources isolate STATE ROOT and re-check enable / remove_trigger; unknown values reject settlement, and daily remove_trigger=true permanently removes the attachment. The target ratio is clamp(((conscription law ratio × accessible ratio × (1 + state recruitable_population_factor) × non-core multiplier) + state recruitable_population) × local population multiplier, 0, 1). The non-core multiplier only reads `max(0, 1 + non_core_manpower)` in non-core states; the local population multiplier reads `max(0, 1 + local_manpower)`. State sources include original thresholds, actual buildings, and direct modifiers; the total mobilized amount remains bounded by actual population capacity. Ratios are rounded to millionths and multiplied by population, using fixed-precision integer settlement. This is an engine rule and does not claim to duplicate vanilla formulas bit-for-bit.

All states are fully resolved first, and then the pending target differences earned through elapsed real days and constrained by the current day's budget/spent are distributed in state order, increasing the holder's claims by the same amount; refunds are then processed in state order. Today's new target waits for subsequent mobilization days and is not instantaneously filled. Refunds are capped at min(excess, holder's own claims, country's actual free pool), deducting from the free pool and reducing claims by identical amounts. When the free pool is depleted, unrefunded claims are retained; lowering and then raising conscription laws cannot re-claim this manpower. A previous holder's claim still consumes regional capacity but does not deduct from a new holder's funds. Distributing before refunding ensures cross-state funding completes within the same settlement cycle without requiring unrelated commands to re-run.

The game starts by establishing claims with the same target (computed after the country modifiers are in place: granted before them, a target the modifiers then lowered was refunded from the reserve at the first reconciliation, which took France's whole opening reserve and half of Britain's and the United States'), followed by deducting estimated deployed army manpower; the 50,000 floor only applies to new games as an exogenous initial reserve, preserving fractional remainders above the floor. Combat casualties, weekly manpower, and other existing free pool sources do not invent fake soldier identities.

Civil wars divide each state's claims according to size, leaving the total unchanged. A single successor country receives the annexed country's remaining anonymous free pool, fractional remainders, and claims; actual garrison reserves are refunded first, followed by a single merge. Scripted annexations specify the recipient country; AI direct annexations assign to the primary victor; and defeated countries completely eliminated in peace conferences assign to the conference primary victor; when multiple countries acquire land, the same claim is not re-divided. Deployed claims do not convert into new funds due to disbanding defeated armies. This is an explicit rule modification to the earlier vanilla behavior where normal annexations did not transfer manpower. Before dynamic tags are reused, orphan claims without successors are marked NONE to keep capacity reserved, preventing new identities from claiming them again.

This section describes the merged daily rules; validation progress and results are documented in [Current Status](current-status.md). The following v219 numbers are historical evidence of earlier real-time rules and cannot be used as new mechanism outcomes. The state panel only displays target rights, mobilized amounts (including active service), and local bonuses to the holder; foreign countries see no ledger or error details. The regional claim ledger was initially introduced in v219; the current daily budget format exclusively reads and writes VERSION 220 without migrating older saves. The state manpower batch passed native HOL true focus, initial population independent accounting, threshold actual payment / refunds, re-claim prevention, full Header, and 1/8 threading; the batch's initial run and affected re-validations totaled 4,057 passed / 80 existing ignored, not another uninterrupted full suite, see Batch Evidence. HOL utilizes explicit mid-term setup / near-completion fixtures and formal annexation scenarios rather than natural start acquisition of all conditions.

<a id="native-cipher-journey"></a>

## Native Capture Cipher Journey (v219 Validation Scope)

GER/ENG utilizes local actual `operation_capture_cipher`: formally establishing the agency, upgrading `training_centers` / `form_department`, recruiting across two slots with identical player admission, and generating and executing commands via shared player query. Native `visible` has been independently verified as true; its display conditions and existing hard preparation admission are preserved separately. Upon completion, it correctly proceeds to the native extra +10 categorized intel branch, verifying positive factors, uncapped state, and true direct level increases; not merely inspecting raw rewards. Full Header / 1-8 threading, resumption after load, and non-repeated distribution passed, see Evidence.

This is a bounded mid-game scenario: agency / upgrade / recruitment and operations utilize near-completion timing, researched mechanical computing, and existing completed network fixtures, using pure counter RNG / native planner read-only selection of deterministic reachable preparation and completion dates. Selected phases are native zero-resource / zero-factory paths without falsified payments; this does not imply all paid phases or probability distributions have been verified. Agencies and operatives are acquired via formal commands without injected rewards, cipher keys, decryption ratios, or modifications to the native outcome tree. Natural campaigns and desktop runs are verified separately; coordinated strikes have the formal Runtime native journey witnessed below.

<a id="native-covert-journey"></a>

## Native Coordinated Strike Player Journey (v219 Validation Scope)

GER/ENG real world establishes the agency under formal player Runtime, upgrades `training_centers`, recruits across two operative slots, and selects legal sources from actual named aircraft batches in the OOB and true airfields / berthed fleets. Base changes, `port_strike` missions, and explicit coordinated strikes all undergo player preflight checks, receipts, and `World::apply`. A normal complete day settlement correctly debits the native primary cost of 15 civilian factories × 5 days, the selected `infiltration_diplomatic` additional 1 factory × 15 days, and 200 support equipment; wait limits are derived from the entire frozen bill, all tasks and resources must be paid in full, without directly editing payment / progress fields.

Upon completion, war is formally declared, with 12 six-hour windows sequentially incurring positive fuel debits and sorties, with at least one record inflicting hull damage before and after the true covert consumer; end-of-day damage from ordinary port strikes cannot serve as proxy verification. Full Headers, 1/8 daily resumption bytes match identically across preparation, launch, and outcomes; resending saved player requests or continuing runs after completion will not trigger duplicate windows or re-debit costs. Code rules, persistent fields, and versions remain unchanged; actual testing and layered coverage are documented in Round Evidence.

Explicit scenario setup: agency / upgrade / recruitment and operation near-completion timing, established geographic networks, supported war declaration target effects, and read-only native risk / counter deterministic completion dates. The positive test temporarily switches to the target player, issuing a formal `FleetHold stay` to true fleets already docked, confirming positions are unchanged, preserving manual intent via ManualFocus, and then switching back to GER; this is not an acceptance of natural enemy AI quality. An earlier test without target anchoring terminated with "no reachable physical targets" after 4 real paid hits, leaving 8 windows remaining; without differentiating movement or losses ship-by-ship, that FAIL was preserved as-is without being altered to success. No airframes / hulls were added, and no positions / ranges / HP / fuel or native definitions were altered. Remaining phases, native maritime strike variants, probability distributions, natural starts, and desktop runs are verified separately.

<a id="conscription-modifiers"></a>

## Conscription, Training, Stability, and Justification Modifiers (Engine Rules, 2026-11-08)

The following modifiers are heavily used in vanilla data but previously lacked read endpoints in the engine. These rules are self-designed, interpretable engine rules and do not claim equivalence to vanilla; modifiers originate from ideas, doctrines, technologies, and decisions, aggregated per-country via `CountryMods`, and are not saved to disk (recalculated on load). Adding a new modifier only requires adding a row to the `country_mods!` table in `crates/data/src/modifiers.rs` (field name and vanilla key name); struct fields, `add` key mappings, and `supports` are generated from this table; only keys requiring special handling (such as setting flags simultaneously) are written separately in `add`.

| Modifier | Rule |
| --- | --- |
| `conscription_factor` | Multiplied onto conscription law recruitable ratio (`1 + value`, not less than 0) |
| `conscription` | Added to overall recruitable ratio; `conscription` from conscription law ideas is not counted twice (that ratio is already provided by the law enumeration) |
| `training_time_factor`, `training_time_army_factor` | Summed to scale division training days, floored at 10% of original days and at least 1 day; recruitment, AI, subject templates, batch additions, redesigns, and player queries all share `country_training_days` |
| `stability_weekly`, `war_support_weekly` | Modifies base stability / war support every seven days (`day % 7 == 0`), where 0.01 represents 1 point, bounded within 0..=1000 |
| `justify_war_goal_time`, `enemy_justify_war_goal_time` | Scales justification days for war goals (own plus target's, at least 1 day) |
| `generate_wargoal_tension` | Scales world tension generated during war goal justification |
| `surrender_limit` | Surrender VP threshold is reduced from 30% baseline (0.1 means 20%), not less than 0 |
| `land/air/naval_doctrine_cost_factor` | Scales sub-doctrine cost based on experience type, checking and deducting via shared `sub_doctrine_cost` |
| `autonomy_gain`, `subjects_autonomy_gain` | Adds daily points from self and overlord (multiplied by `1 + tier and self autonomy_gain_global_factor`) to subject autonomy; processed via `add_autonomy_score`, sub-point fractions remain in stored remainder |
| `agency_upgrade_time` | Scales agency upgrade construction days (floored at 10% of original days), reading ideas and agency upgrades via `agency_modifier` |
| `guarantee_tension` | Scales world tension generated when a guarantor joins a war (baseline 20) |
| `enemy_declare_war_tension` | Scales world tension generated when declaring war on this country |
| `air/army/navy_advisor_cost_factor` | Scales political power cost to appoint air, army, navy advisors and military high command (floored at 10%, at least 1 point) |
| `party_popularity_stability_factor` | Ruling party popularity (0..1) provides up to 150 stability bonus per 100% based on this coefficient (can be positive or negative) |
| `operative_slot` | Operative slot capacity bonus, directly increasing intelligence agency operative capacity |
| `enemy_operative_capture_chance_factor` | Chance factor for enemy operatives active locally to be captured or suffer negative status |
| `send_volunteer_divisions_required` | Scaling factor for minimum domestic divisions required to send volunteers |
| `send_volunteer_size`, `send_volunteer_factor` | Fixed extra additions and proportional scaling for volunteer division limits |
| `trade_opinion_factor` | Scaling effect of bilateral opinion on import contract fulfillment priority |
| `war_stability_factor`, `defensive_war_stability_factor`, `offensive_war_stability_factor` | Wartime / defensive war / offensive war stability modifier coefficients, multiplied with base stability (`1 + value`) to calculate effective stability |
| `weekly_casualties_war_support` | War support loss scaling caused by weekly casualties during war (multiplied by `1 + value`) |
| `army_leader_cost_factor` | Army leader recruitment cost scaling (multiplied by `1 + value`, minimum 10%, at least 1 PP) |
| `annex_cost_factor`, `puppet_cost_factor` | Cost scaling for Take and Puppet in peace conferences (multiplied by `1 + value`, not less than 0) |

Not integrated due to lack of corresponding engine systems: `monthly_population`, `minimum_training_level`, `drift_defence_factor` (the engine lacks ideological infiltration). Tests: `sim/gap_modifier_tests.rs`.

<a id="detection-modifiers"></a>

## Encryption and Occupied Operative Detection (Engine Rules, 2026-10-26)

- **`encryption_factor`**: Multiplies national cipher strength by `(1 + value)`; other countries require more points to decrypt.
- **Operative detection in occupied states**: When an operative operates in a state occupied by the target country (legal owner is another country), adds:
  - The occupation law's `enemy_operative_detection_chance_over_occupied_tag` (offset);
  - The target country's own `..._over_occupied_tag` offset and factor.
- **`local_intel_to_enemies` (Engine Rule)**: Read from valid definitions in that state's `state_dynamic_mods`; STATE ROOT isolates call context and re-checks `enable` and `remove_trigger`. If values or conditions are unknown, that state's information fails and is closed. After daily country / script / mission phases end and before cleanup, only state attachments explicitly listing this key are processed: remove_trigger=true permanently deletes that attachment, and it will not revive even if conditions return to false later; unknowns are preserved with general transient diagnostics, keeping the query closed. This lifecycle does not extend to other dynamic types; queries also immediately exclude sources that are already true before reaching the daily cleanup point. Legal owners do not provide observation rights; the target is the real-time capital `state_holder`, applicable only to observers who are at war with the holder and are not allies. A fraction of 0.25 adds 25 percentage points to all four intel categories, summing positive and negative sources first, then adding to existing country results and clamping to each category's `COUNTRY_LEVEL_INTEL_MAXIMUMS` (all four default to 100 locally); negative values can drop to 0, and unknown country categories do not become known due to local sources. The ceiling is an information precision ceiling; custom data with low ceilings can still make corresponding high thresholds unreachable; this is consistent with existing country consumers. Local values do not feed back into national intel, ally sharing, or neighboring states. Zero sources / zero totals bitwise preserve existing results.
  - Actual consumption: factory count and anti-air information in `state_intel_inspection`, state panel factory counts, province division counts with existing contact, and map division counters. Raw contact / identity / strength bars are not generated through this, and foreign visiting troops in that state do not inherit holder bonuses; state population, resources, and damage remain hidden under existing permissions. UI clearly distinguishes local factory intel from national intel, without displaying hidden modifier values or names.
  - Local text sources only contain 5 valid dynamic modifier occurrences (bba two at 0.25/0.15, mun three at 0.10/0.25/0.25); commented 10 in static modifiers is not a rule or valid source. No country/building/idea state sources have been added, as there are no valid local instances; custom files must first establish their source lifecycle rather than faking state attachments with country modifiers. Existing state attachments / control are already saved; this is pure derivation and does not add new save fields.

<a id="military-spirits"></a>

## Military Spirits Selection (Engine Rules, v218 Round Patch)

The nine spirit slots in the Officer Corps use categories, slots, types, and base costs from local `common/idea_tags`, with options drawn from actual idea definitions; slots without native options remain blank. Selection consumes army / navy / air experience specified by the idea ledger without deducting political power. Existing visible, allowed, and available triggers must evaluate and pass; malformed syntax, duplicate conditions, and unknown conditions are explicitly rejected. JSON `military_spirits` query, `military_spirit_set` action, Officer Corps selector, and Core commands share authoritative validation.

Pricing follows existing engine hundredths-unit rules for ability costs: using explicit idea cost if present, otherwise category cost; payment amount is round(base cost × (1 + service branch cost factor sum) × 100). Valid national modifiers, technologies, doctrines, advisors / leaders, agencies, BOP, dynamic modifiers, and active decisions are read in stable source order; dynamic variables must have known sources. Unknown prices / conditions, negative effective multipliers, and overflows are rejected, never defaulting to free. Unmodeled BOP direct / side cost eligibility and ambiguous duplicate decision sources are explicitly rejected. This is an interpretable engine pricing rule and does not claim exact rounding formula parity with vanilla binaries.

New selections undergo complete validation first, followed by a single XP deduction for the correct service branch, revoking the old item in the same slot according to existing idea order, and granting the new item while preserving on_remove / on_add; independent clear operations or guessed removal_cost fees are not supported. Re-selecting already held items, contradictory same-slot states, or insufficient XP leaves state unchanged. Existing ideas and experience saves are reused without adding persistent fields or legacy compatibility; compilation, payment / resubmission, full Headers, and resumption evidence follow [Current Status](current-status.md).

<a id="occupation-engine-rules"></a>

## Occupation Compliance Engine Rules (2026-10-25, v209)

Approved on 2026-10-25. Values are sourced from local NResistance:

- **Retention on Controller Change**: When a state changes control between two occupying countries, new compliance = max(initial value, old value × (1 + `COMPLIANCE_FACTOR_ON_STATE_CONTROLLER_CHANGE`)), defaulting to retaining half.
  - Resets to zero when recaptured by the resisted country (original owner); set to 100% when the controller has a core.
  - Compares previous day's controller against today's controller; returning to original controller within the same day does not count as a controller change.
- **Lost State Memory**: When an occupier loses a state, compliance at that time is recorded. Memory decays daily by `STATE_COMPLIANCE_DECAY_FOR_LOST_STATES` percentage points until reaching 0 and being deleted. When recaptured by the same country, compliance takes the larger of memory and retention value, deleting that memory entry. Legal owners and core holders do not record memory. Saved in `compliance_memory`.
- **High Compliance Resistance**: Daily growth adds `COMPLIANCE_DECAY_AT_MAX_COMPLIANCE × compliance / 100`. Compliance plateaus at an equilibrium point where growth equals decay; under default growth this is ~90%, higher with additional bonuses. Multiplied by garrison coverage like other growth.
- **Initial Owned States**: Non-core states owned at game start begin with compliance at `INITIAL_HISTORY_COMPLIANCE` (70%).
- **Capitulation and Core Occupation Modifiers**:
  - Capitulation in engine means annexation or exile capitulation. `has_capitulated`, resistance target "capitulated" entries, and capitulation "collaboration to compliance" (`COMPLIANCE_PER_COLLABORATION`) read this state without separate flags.
  - `has_core_occupation_modifier` reads daily scheduled threshold ledgers (see [Threshold Schedule](#occupation-threshold-schedule)).
- `NO_COMPLIANCE_GAIN_ENABLE_LIMIT` is not used: occupation laws are set country-to-country, making ratios either 0 or 1, rendering this threshold ineffective.

<a id="occupation-threshold-schedule"></a>

## Daily Threshold Modifier Schedule (Engine Rules, 2026-10-25)

After daily compliance and resistance changes and spread, processed in order:

1. **Install State Context**: Each state's occupier = capital controller, occupied = engine resisted country.
   - If controller has a core or the state does not resist, no context is installed.
   - When the context's country pair changes, the old context is refreshed with minimum values to run disable effects of old thresholds, then replaced with an empty new context.
   - Identity directly uses the engine's resisted country, skipping vanilla candidate selection.
2. **Core Groups**: Core groups without members disable all thresholds first, then rebuild groupings based on today's contexts; new groups start from empty lists.
3. **Refresh**: Each group refreshes state thresholds for member states in order, then refreshes core thresholds using group average resistance and average compliance.
   - Enable and disable margins, `visible` / `enabled` conditions, and on_enable / on_disable effects reuse existing transition services.
   - If a group refresh encounters an error, submitted portions are retained, reporting once per run.
4. **Consumption**: Fetches the state's current occupier state thresholds and core thresholds, summing their `state_modifier` keys for consumption (Engine Rules):
   - `local_factories`, `local_resources`: Added with same-named values from occupation laws for output, resources, and [Energy Consumption](economy-supply.md#occupied-energy-factories).
   - `required_garrison_factor`: Added with law value for garrison requirements; total ≤ −1 indicates no garrison required and full coverage.
   - `resistance_damage_to_garrison`: Added with law value for resistance attrition to garrisons.
   - `resistance_garrison_penetration_chance`: Ratio of resistance activity that bypasses garrisons. Pass rate = 1 − coverage × (1 − penetration), floored at `RESISTANCE_ACTIVITY_MIN_GARRISON_PENETRATE_CHANCE`.
   - `recruitable_population`, `recruitable_population_factor`: Modifies recruitment targets in conjunction with conscription laws, state core / non-core admission, and geographic sources, sharing the [Daily Mobilization Ledger](#daily-state-mobilization).
     - New quotas can only spend budget earned through elapsed days, not immediately filling differences on threshold switches. Refunds from target reductions are bounded by own claims and actual free pool.
     - Losing a state or changing holder does not claw back spent manpower out of thin air; national claims are retained, and subsequent quotas and daily budgets are isolated by true holder.
     - Conscription laws and thresholds share target and funding flows, avoiding fixed 0.1 multipliers or duplicate distributions.
   - `enemy_operative_detection_chance`: Added to enemy operative detection chance in that state, summing with national modifiers.
   - `local_supplies_for_controller`: Multiplies local supply in each province of the state by (1 + value), applied during hourly supply calculation without overwriting base supply cache.
   - `army_speed_factor_for_controller`, `attrition_for_controller`, `disable_strategic_redeployment_for_controller`: Affects only divisions belonging to the state holder.
     - Movement speed multiplied by (1 + value) when entering provinces in that state.
     - Hourly attrition added when situated in state provinces, sharing equipment attrition with province `attrition`.
     - Strategic redeployment by rail is disabled when origin or destination is in that state.

Ledger format reuses v201; scheduling only updates content, with saves remaining v209.

<a id="truce-nap-clocks"></a>

## Truce and Non-Aggression Clocks (Engine Rules, 2026-10-25, v209)

- **Single Record**: Each pair of countries holds exactly one truce record (Country A, Country B, Expiration Day, Start Day), sorted by country pair.
  - White peace, peace conference end, limited peace, and faction expulsion route through `add_truce`: taking the later expiration date and inheriting the start date of the retained record.
  - Scripted `set_truce` is an explicit assignment and replaces the entire record.
  - Expired records are cleared daily.
- **War Declaration**: Neither party can declare war during a truce. Player commands, AI, and scripted `declare_war_on` behave identically; blocked scripts are logged in audit.
- **War Join Costs**: Calls to arms, overlord protection, guarantees, and faction calls route through `settle_war_join`.
  - Joining war against a truce partner requires paying `TRUCE_BREAK_COST_PP` × remaining days / total days in political power. If PP is insufficient, the country cannot join; upon payment, the truce is invalidated.
  - If the target is within the unbreakable period of a Non-Aggression Pact, the joiner's war support is multiplied by (1 − `JOINING_NAP_WAR_PENALTY`). The treaty is immediately dissolved (and dissolved likewise if past the unbreakable period).
- **Independent Clocks**: Truces do not extend NAPs, and NAPs do not pause truces.

<a id="targeted-modifier-source-order"></a>

## Targeted Modifier Source Order and Refresh Contracts

Ideas, standard decisions, and character traits retain the original order of each `targeted_modifier` block, source ID / filename, original scalar, and exact `@constant` strings; traits pass into Static via GameData. When subsequent files override traits, old sources must be cleared even if the new definition lacks targeted blocks. This data is separate from general national modifiers; recruited characters do not turn all advisor definitions into active sources.

Standard decision queries and targeted runtime queries return the **first full block matching the target**; if the first block lacks a numeric key, subsequent blocks for the same target are not borrowed from. Targeted decision consumers read [active instances](#targeted-lifecycle-rule); an unresolved instance returns an error to precise queries rather than being skipped as a known zero. Data retention for ideas / traits does not imply bilateral permissions and compliance consumers are finished.

Advisor appointment collections keep their own order. Removing and re-adding a trait moves it to the end of its source's list.

<a id="relation-publication-rule"></a>

**Relation publication (engine rule, 2026-11-28).** Static relation modifiers are not cached or published.
- The store holds `(owner, target, id)` rows in sorted order.
- Every consumer, for example licence acceptance and price, reads the rows when it asks. It evaluates each row's `valid_relation_trigger` at that moment and sums the numeric values per [modifier aggregation](#modifier-aggregation-rule).
- A relation added or removed by a script, or a condition that changes, is therefore visible to the next reader on the same day.
- There is no day-boundary refresh, dirty checksum or synchronisation step.
- Political leader succession paths and occupation initialisation are separate gaps.

<a id="limited-peace-v178"></a>

## Limited Peace Conference Entry (Current v213 Engine Rules)

`start_peace_conference` has an independent script entry that does not require total capitulation or elimination of defeated armies. Vanilla `documentation/effects_documentation.md` specifies COUNTRY scope, actor as victor, `tag` as defeated, and `score_factor` as the proportion of conference score allocated to the victor; 0 signifies white peace. A positive factor multiplies existing total conference score before allocation by actual war contribution, rather than multiplying contribution and being neutralized by normalization. Missing factor lacks explicit vanilla text and requires explicit finite 0-1 values or known script variables; zero contribution still yields zero score.

`LIMITED` encompasses the primary nation and recursive subject tiers; default `LIMITED_FACTION` adds faction members and their descendants when the primary nation is leader. `FACTION` roots at the highest overlord of the primary nation and faction members, including full hierarchical families. Only living members actively participating in the selected bilateral war enter the conference; overlord cycles, invalid identities, and overlap between victors and defeated are rejected before any hooks. Territory may be ceded to victor subjects across tiers; puppet creation and final settlements pre-check that entire requirement sets do not create overlord loops. War scores use raw contribution snapshots and transfer only once to immediate overlords based on autonomy tier, without forwarding scores received in the same conference further upward.

<a id="complex-peace-engine"></a>

`ALL` adopts an explicit engine war source ledger: independent war declarations create numbered bilateral contexts; formal calls to allies, overlord defense, bilateral faction entries, and guarantees join the same side following the caller's / enemy's original context. Each bilateral pair belongs to exactly one context; existing third-party wars are not re-hooked, and opposing members cannot join one's own side. `ALL` selects the context via the primary pair, and using `ALL` on either side only terminates actual pairs matching the other side's scope. Relations with unknown sources in initial fixtures are handled as independent bilateral pairs, observing only the pair's independent identity upon selection; alliance connectivity is not inferred from war graphs, and neutral relatives cannot join unentered wars via family identity. These are current engine rules and do not claim bit-for-bit replication of vanilla internal war-side models.

Upon creation, ordered unique warring pairs and respective context generations are frozen; player / AI reuse formal bidding, reserved score, bid submission, and completion entries. Three hooks follow victor / loser scopes, re-validating scopes, nations, scores, and original generations after `on_before`, which can only narrow frozen sets rather than expanding newly joined wars from hooks. Invalid inputs or hooks creating illegal conferences trigger full rollbacks; when hooks lawfully terminate main wars or create other conferences, their effects are preserved without duplicate creation. Transient Worlds share recursive identity with the original world, preventing A→B→A hooks from bypassing reentrancy protection.

Settlement only removes selected pairs still belonging to the original generation, their war declaration sources, logs, and bidirectional war scores; third-party wars are retained. If the primary pair has declared war anew after separate peace, the old conference is voided, avoiding territory transfers, new war terminations, or new truce creation; when secondary defeated parties no longer have original generation wars, their old territorial demands are dropped. Territorial transfers preserve third-party wartime occupations still valid against new owners, and finally dispatch to `return_control` for settlement under surviving wars. Unbid subjects of annexed overlords retain their nearest surviving ancestor or become independent if orphaned, rather than being gifted to annexers; deeper tiers remain attached to surviving parents. Limited conferences do not treat healthy losers as collapsed, and existing capitulations in other wars are not wiped; dynamic country identities referenced by conferences must not be recycled or reused.

A 0 ratio immediately executes white peace on selected pairs with native base truce durations, skipping 30-day bidding setups with zero allowances. Positive ratios follow engine conference duration / settlement contracts; if a true collapse in a third-party war occurs during this period, it waits for current transactions with the same loser to complete, avoiding duplicate defeated lookup keys and daily re-firing of capitulation hooks. Scheduling, full clocks / truces for positive ratio peace, and transient conference query contexts lack vanilla binary parity. `message` localization keys are parsed, but popups, recipients, and bindings are not implemented, avoiding dispatch as national events.

v213 Save records ordered context numbers, bilateral members, actual pairs, non-rewinding number allocators, and pending pair / generation mappings. Serialization rejects duplicate sources, side overlaps, out-of-bounds countries, inactive registry pairs, and mismatched frozen generations. Accepts current formats only without legacy migration. Cases and execution results for pending positive ratios, actual demands, player completion, and save/load resumption are documented in [Current Status](current-status.md).

Vanilla fee `war_of_independence_crushed` requires reverse war cause directions. Only when observing "neither party had existing wars and one declared war directly with explicit types" is the defensive direction stored, without fabricating reverse annex goals. Under native `has_war_with_wargoal_against` directional contracts, any / type queries for this isolated defender resolve to false; this is **documented-direction inference**, not binary parity. Queries do not infer false from empty ledgers; legacy saves, raw relations, and untyped war declarations remain Unknown. Central war additions / terminations permanently invalidate observations touching endpoints, without rebuilding when third parties exit; adding or merging causes clears observations for the pair. v178 saves this observation without backfilling old versions; full world validation requires directional source consistency. Bilateral peace thus utilizes true vanilla fee tables, while coalition war adjudications await native war-side models.

Evidence is in `target/validation/limited-peace-v178/verification.json`. Six categories and full vanilla peace remain unfinished; full suites, long-run tests, per-DLC tests, external saves, and desktop acceptance remain for final phases.

<a id="research"></a>

## Technology Research Eligibility, Operations, and Preview

The current research pipeline connects to scripts, player commands, CLI, AI, and GUI, beyond mere `can_research` checking tech `allow`. Normal research reuses existing fields; v134 introduced explicit MIO team assignments, with latest localized validation in [Current Status](current-status.md).

<a id="research-資格與操作"></a>

### Eligibility and Operations

`crates/core/src/tech.rs` retains `allow: Option<Script>`: differentiating missing blocks from empty blocks, replacing constants on load. `World::research_eligibility` uniformly returns Allowed, AlreadyResearched, PrerequisiteMissing, XorBlocked, AllowDenied, AllowUnknown, or Invalid; checking validity, researched status, mutual exclusivity, and prerequisites before evaluating allow. Script entry `research_eligibility_in_scope` preserves caller ROOT / FROM context; unknown conditions remain Unknown, never defaulting to allowed.

Player commands additionally inspect slots and duplicate research. Rejections do not consume bonuses or modify world state; CLI reports reasons, and AI only selects Allowed. Successfully started research does not halt if allow later evaluates to false. Vanilla `supersonic_small_airframe` with `always = no` covers rejection tests across entries.

<a id="research-天數獎勵與介面"></a>

### Duration, Bonuses, and Interface

`preview_research_days` and `preview_research_bonus_desc` are pure queries. Preview and start share calculations; `matching_research_bonus` selects the first matching bonus in list order without re-sorting by category specificity. Only successfully starting research consumes a use count.

Active production licenses add standard research speed (+20% vanilla) to technologies that directly unlock licensed variants, summing with national / optional MIO speeds, followed by limited bonuses and tech sharing. Normal, MIO, and AI actual research durations follow identical rules; bonus descriptions explicitly tag `license +20% speed` without consuming bonus uses. AI selection retains existing heuristics; precise model scopes and post-start fixed durations are in [Production Licenses](equipment.md#production-licenses).

Snapshots provide current player eligibility, duration, and bonus descriptions, displaying unavailable when player mismatches. GUI displays lock reasons and estimated days, showing tags only when bonuses exist. Duration localization uses formatting fallbacks, preventing ENGINE names from leaking when vanilla keys are missing.

MIO research design teams can be explicitly designated via `ResearchWithMio` and CLI, with `preview_research_days_with_mio` sharing bonus calculations with start commands; deducting daily political power per slot and granting organizational funds upon completion. Teams are released when research is canceled or replaced with standard research. GUI and AI research selection retain original operations; eligibility, formulas, saves, and mid-course alteration limits are detailed in [Military Industrial Organizations](equipment.md#military-industrial-organizations).

<a id="focus-country-selection"></a>

## New Game Focus Tree Selection (Engine Rules)

In a new game, after initial country data is created and before derived modifiers and mission initialization, native `country` base / factor and sequential modifiers are evaluated; conditions use matching World triggers, selecting the highest finite positive score, breaking ties by fixed source order, falling back to default only when no candidates qualify. Unknown, malformed, and non-evaluable conditions are explicitly rejected, never treating tag-only or Unknown as true. Declared aliases without targets like RSI / RDS do not match; missing dynamic references remain Unknown. With all DLCs enabled, RAJ acquires `indian_focus_goe`, obtaining quinine via true focus completion. This is an interpretable engine focus selection rule, not claiming bit-for-bit replication of vanilla binaries.

The selected tree becomes both the Static default and the new game's current tree; explicit switches via `load_focus_tree` and saved tree / focus IDs retain original semantics. The focus panel and CLI read the current tree; static bookmark icon tag lookups remain for icon rendering without acting as dynamic selection rules. No new save fields are added.

<a id="weekly-manpower"></a>

## Weekly Manpower (Engine Rules)

`weekly_manpower` applies signed additions and subtractions to the free manpower pool. At the start of each day, the full country modifier source pipeline is read once, encompassing spirits, technologies / doctrines, characters / advisors, active agencies / attachés / BOP sources, active standard / targeted decisions, and country dynamic modifiers; decisions, dynamic variables, and enable triggers are evaluated live daily, eliminating double counting from derived caches. Unknown raw metadata, variables, shapes, or indeterminate eligibility for selected keys reject with country / source errors, avoiding mixing in unrelated unknown values. Static syntax that cannot be reliably represented is explicitly rejected; unmodeled BOP direct / side eligibility is not assumed true.

Fixed 7-day weekly amounts are quantized to `FULL × 1000` (currently 1,000,000) fractional units per person, allocated across daily portions via adjacent integer division differences indexed by `d = day % 7`; 7-day sums of fixed amounts are exact, avoiding randomized or unverified vanilla formulas. This is a custom rule following the engine calendar. All living countries validate inputs prior to settlement; each country uses current manpower plus free manpower remainder pools, clamping negative values to zero without debt retention, and protecting positive values against representable overflows. Fractions share existing pools with earned hospital returns, with saves retaining day index and balance, keeping saves at v218 without persistent field additions.

<a id="national-politics-2026-10-04"></a>

## Focuses, Events, and National Politics Continuations

2026-10-04, Save v111. This batch integrates three political pipelines declared in vanilla data; it does not imply all national politics or event chains are completed.

<a id="national-politics-2026-10-04-完成的流程"></a>

### Completed Workflows

`load_focus_tree` operates on runtime trees per country, with focus eligibility, daily progress, effect queries, CLI, player semantic interfaces, and GUI reading the same selection. Completion status migrates by focus ID: retaining completed shared focuses by default; `keep_completed = yes` preserves shared IDs of normal focuses; `copy_completed_from` copies shared IDs from the specified country's current tree. Tree switching issues no rewards and cancels in-progress work; reloading the same tree behaves identically. Unknown trees, invalid sources, or parameters reject before maintaining original state. Old indices are abandoned after switching trees within completion rewards. Completion notifications preserve original IDs.

The character directory retains each `country_leader` role and full ideology IDs. Supports scalar / block `promote_character` in country scopes, and yes / ideology / block syntax in character scopes; character scopes may omit the character parameter in `add_country_leader_role`. Ambiguous promotions must specify roles, avoiding picking first guesses. Retired unrecruited characters cannot implicitly return via directories; leader and country trait modifiers update in tandem.

Event delays sum hours, days, months (30 days), supporting random_hours, random_days, and legacy random aliases. Sampling uses saveable deterministic sequences; invalid events, negative values, non-finite values, overflows, and unsupported fields do not schedule or consume sequence numbers. Event execution temporarily clears state FROM, using saved country FROM, restoring upper country / state contexts upon termination.

<a id="national-politics-2026-10-04-邊界"></a>

### Boundaries

Events are still delivered daily: zero-delay events deliver on the next day, and hour delays map to daily boundaries; hourly delivery or vanilla RNG equivalence is not guaranteed. Focus historical conditions, manual bypasses, capitulation completion rules, additional unknown triggers / effects, leader term expiration, uncovered civil war branches, balance of power definitions, and national specific events remain pending. Reloading the same tree canceling in-progress tasks is current engine behavior, not yet verified against vanilla runtime binaries.

<a id="elections"></a>

## Elections: Native Data, Scheduling, and Persistent Configuration

2026-10-11, GLM3 Batch 1 (common baseline `f3abc3b`, branch `glm3/country-intel-special`) delivered native parsing and date cores; Codex integration added World, daily hooks, partial update effects, and v169. Actual candidate validation results are in [Current Status](current-status.md).

### Native Data (Read-only Audit)

- Vanilla elections are driven entirely by three fields in country history `set_politics`: `last_election` (last election date), `election_frequency` (term months), and `elections_allowed`. `common/defines` has no election defines, and `common/ideologies` contains no election settings.
- Reading 364 history files via engine parsing rules (first depth-first non-dated block value, matching `ruling_party` rules): **195 countries allow elections, 161 explicitly declare `elections_allowed = no`, and 8 omit election fields entirely**. Frequencies are dominated by 48 months (358 out of 417 `set_politics` blocks including dated entries), with remaining values at 36 / 60 / 72 / 96 / 84 / 120 / 108 / 42 / 12 / 10 / 7 months across 1-21 instances each. Anchor years span 1926-1939; countries with anchors after 1936.1.1 (such as SPA 1936.2.16) trigger first on that in-game date.
- **The only country allowing elections without a frequency is TUR**: its `election_frequency = 60` sits inside a `1939.1.1` dated block (skipped by engine rules), while the 1936 history only has `last_election = "1935.2.8"` and `elections_allowed = yes`. Turkey's 1939 history pins `last_election` to 1939.2.8, exactly 1935.2.8 + 48 months—suggesting vanilla's internal default for missing frequencies might be 48 months, though direct evidence is absent. Under the "no invented coefficients" rule, **the engine does not guess missing frequencies: TUR schedules no elections until scripted frequencies are backfilled** (pending verification).
- Countries with pre-1936 anchors advance full terms into the 1936 calendar: `World::day_of` silently clamps pre-1936 dates to the same month and day in 1936, losing term increments if days are read directly. Advancement matches historical records—FRA 1932.5.1 + 48 months → 1936.5.1 (Popular Front election), MEX 1934.7.1 + 72 months → 1940.7.1 (the 1940 Mexican election referenced in `mexico.18`), LIT 1926.5.8 + 120 months → 1936.5.8, LAT 1931.10.3 + 10 months × 6 → 1936.10.3.
- Wiki "On actions" states on_action runs only after game start: terms anchored exactly on 1936.1.1 do not fire on start day.

### Implemented (`8aa3774`, Local Tests Passed)

- `CountryHistory::elections` (`crates/core/src/game_data.rs`): Parses the three fields; missing all fields → `None`; `frequency_months` / `last_election` retain original values (can be missing). Synthetic tests cover dated block ignoring, HAW shapes (`no` without frequency), missing fields, and missing `last_election`. Real data tests verify USA / FRA / HUN / GER / LIT / HAW / TUR shapes, 195 allowed countries, and pin "the only allowed country without frequency is TUR". Prohibited / missing counts stem from audits, not asserted as tests.
- `World::initial_election_anchor(last_election, freq)` and `World::next_election_day(last, freq, day)` (`crates/core/src/sim/national_politics.rs`): Anchor normalization (pre-1936 dates advanced by full terms) and "first term date strictly later than day"; reusing the NAP `add_months` calendar (365-day year, no leap years, month-end clamping).

### Codex Integrated (v169)

World stores `ElectionState` per country (`sim/elections.rs`): allowed, term months, original last date, and next term day. Vanilla contains 446 runtime `set_politics` statements modifying election fields, precluding purely static derivation.

1. Allowed field initializes from history (false if missing); missing term is 0 without invented defaults. Incalculable next day defaults to u32::MAX.
2. The first normalized anchor entering campaigns is the **next term day**, not treated as completed terms plus one. FRA triggers first on 1936.5.1, USA on 1936.11.8; terms prior to start day and save load day are silently skipped.
3. Prior to triggering, last date updates to current day, advancing next day by one term; duplicate settlements and save retries do not re-fire. Date math checks ranges and overflows, avoiding infinite loops on abnormal dates. Dynamic country recycling clears old identity settings.

- **Saves**: v169 addition; v168 delivered event sources and cannot be overwritten. Old saves rebuild from history and skip elapsed terms; non-default configurations reject down-writing. Checksum includes non-default settings of suspended election countries, as re-enabling affects the future; all-default worlds preserve old hashes.
- **Daily Call Hook**: `self.tick_elections();` is placed before `fire_periodic_on_actions()`, queuing election events with daily pulses on the same day; this ordering is a documented approximation without explicit vanilla evidence.
- **Tick Semantics**: Every living country in index order triggers if allowed and matching saved next term day, with ROOT=FROM=country (periodic pulse convention). The dataset's 23 direct + weighted event references (00_on_actions usa.6–12, spain.9, lar_spain.1, election.2–15 three random_events sets, mtg mexico.18, aat denmark_political_events.3, sea 1 instance, taog AST effect blocks) are handled by existing dispatchers.
- **Effects**: `set_politics` updates fields partially, retaining present values if omitted (DEN events write allowed only, BUL focuses write all three); changing ruling_party alone leaves terms untouched. Re-allowing elections skips missed terms without replay. `hold_election = TAG` triggers immediately for specified living countries and resets anchor to today (vanilla 2 instances: hungary two trees; wiki lacks details, anchor reset and manual call under suspension are engine derivations). Manual elections without terms do not schedule subsequent elections.
- **Triggers**: `has_elections` reads saved allowed status. HUN (neutrality + yes) flips from false to true; political ideologies no longer masquerade as election switches.

### Explicitly Pending / Under Audit

- Elections do not directly modify popularity, leaders, or government forms—all handled through event options (`election.2–15`, etc.), belonging to existing event systems left untouched in this batch.
- Wiki does not document election exclusions for war / puppet / civil war states; vanilla suspends elections in wartime via events setting `elections_allowed = no` (the history data leaves the wartime pause to an event), and the engine follows the single allowed switch without adding inferred exclusions.
- Vanilla internal defaults for TUR missing frequencies (see above, pending audit).
- War goal types / durations have integrated v170 candidates under verification; initial ROOT / FROM / PREV for expiration events `on_wargoal_expire` follow the engine's hook contract, with subsequent wiring in [Expiry Scope](#wargoal-expiry-scope-v197). See [Source Contract](#wargoal-sources).

<a id="wargoal-sources"></a>

## War Goal Sources and Validity Periods

2026-10-11, GLM3 Batch 3 `c41e032` components and Codex v170 integration candidate. Vanilla `game-data/common/wargoals/00_invasion.txt` provides default `expire` for types: `take_state=60` (line 25), `take_state_focus=730` (52), `puppet_wargoal_focus=730` (74), `liberate_wargoal=730` (212). The native loader strictly reads positive integers, defaulting to permanent only when omitted; malformed values do not round or silently become permanent. The main repo adds typed / untyped ledgers, daily scanning, all grant / cancel / consume paths, and v170 save/load; candidate results are documented in Current Status, precluding component tests from claiming World behavior passes.

Six categories in the same file (claim / core / annex / civil war / coup / independence) lack expire, matching the non-expiring behavior in the [War goal](https://hoi4.paradoxwikis.com/War_goal) table. **Type defaults cannot be directly applied to scripted grants**: inspecting the [Effect create_wargoal entry](https://hoi4.paradoxwikis.com/Effect#Diplomacy), omitted expire or 0 indicates permanence, while positive values represent days; local focuses and decisions also feature expire=0 / 90 / 720. The Batch 2 inference that "take_state_focus type tables cause all matching scripted grants to expire in 730 days" is retracted. Wikis are not runtime evidence of fixed local versions; date boundaries, duplicate grants, and NAP / truce clocks still require verification.

### Acquisition Channels (All Engine Write Endpoints)

| Source | Location | Vanilla Validity Period |
| --- | --- | --- |
| Justification Complete (`finish_justifications`) | `crates/core/src/country_ai.rs` | Current justification lacks type selection, explicitly mapping take_state for native 60 days; full state / type selection unmodeled |
| `create_wargoal` Effect (Focus / Event / Decision / History) | `crates/core/src/script/effects.rs` | Preserves type, duration follows effect expire; omitted / 0 is permanent, positive value is checked days. Permanent legacy without type is accepted; positive duration without type is atomically rejected due to lack of representable type |

Multiple types coexist against the same target, and resending active identical types does not extend duration; grant day + days is an absolute expiration day, unusable on boundary days, representing an engine date convention pending binary verification. Generator state lists are saved via v172 Metadata candidates; full wartime / peace terms remain unhooked. Unknown types do not guess default durations, but explicit effect expires can be saved.

### Consumption and Removal

- Player war declaration `player_declare`, AI daily `use_wargoals` (target dead, already at war, or allied → silently discarded; truce or NAP active → retained).
- `remove_wargoal` with specified type clears only that category; all / omitted type clears all entries for that target; dynamic country recycling clears self and entries targeting that country.
- Existing consumers: `has_wargoal_against` trigger, `operation_coordinated_strike` eligibility, NAP signing eligibility, lend-lease AI.

### Processing Requirements (Acceptance Corrections)

Old save goals lack recoverable types / dates and remain permanent. Adding typed goals for the same target preserves old permanent rights; expiring typed goals will not accidentally clear legacy entries. Scans occur daily before AI and at day-end; player / script eligibility is a pure duration query, preventing use of expired entries even prior to scanning. AI war declarations do not overwrite callback-added targets. v170 saves both categories, rejecting down-writing when non-empty; expiration returns stable receipts, clearing targets only when removing the last right. Wiki [On actions](https://hoi4.paradoxwikis.com/index.php?title=On_actions&oldid=102346) lists FROM=holder without ROOT, which originally left hooks unconnected; matching native static audits verified initial scope criteria, with status detailed in the next section.

<a id="wargoal-expiry-scope-v197"></a>

### Expiration Event Initial Scope (Engine Rule)

Engine hook contract: for `on_wargoal_expire`, initial THIS / ROOT / FROM are all the war goal's holder, and PREV is the target. The target country is never passed as FROM. This is how the content's expiry scripts read: they act on the holder and name the target through PREV.

Integrated independent temporary scope frames and per-receipt notifications; 66 core tests, Core / App compilation, and single-day 1/24 consistency passed without adding save fields. Batch Verification. This basis only proves initial hook effect scopes; PREV conversion / persistence in delayed event options, native clocks, and engine day mappings remain under audit. Vanilla employs reverse sequential removal followed by synchronous callbacks; the engine follows batch removal followed by stable receipt-order callbacks, without claiming identical reentrancy order. World mutations caused by script effects are not rolled back.

<a id="focus-event-lifecycle"></a>

## Conditional Lifecycle of Focuses and Events

This batch adds rules declared in vanilla data but unused in execution pipelines. Together with [Decision Lifecycle](country.md#decision-lifecycle), this forms the first batch of focus / event / decision continuations; not all script keywords are yet covered.

<a id="focus-event-lifecycle-國策"></a>

### Focuses

- Retains `cancel`, `cancel_if_invalid` (default yes), and `continue_if_invalid` (default no). With `continue_if_invalid`, progress continues whatever the active `available` answers, an unknown answer included (engine rule). Otherwise an explicitly false `available` cancels according to the cancel settings or pauses preserving progress, and an unknown one pauses. If `cancel` explicitly holds, the focus is canceled and completion rewards cannot be obtained.
- Unknown `available` prohibits selection and pauses in-progress focuses, without guessing true or false; AI previously required known true, and player entries now follow the same criteria.
- Retains `bypass_effect`, `enable_automatic_bypass` (default yes), and `bypass_if_unavailable` (default no). Automatic bypass applies to both players and AI, executing only bypass effects upon completion without granting completion rewards; bypassed focuses do not re-execute effects. In-progress focuses also evaluate bypass conditions.
- `bypass_if_unavailable` triggers only upon explicit invalidation; unknown conditions do not trigger bypasses.

Four real-data tests on the German tree verify cancel / pause / continue, explicit cancellation, player bypass executing effects once, and unknown conditions preventing selection while preserving progress.

<a id="focus-event-lifecycle-事件"></a>

### Events

- All scheduled events re-check `trigger` upon delivery, including original `FROM`. Invalid or unknown triggers cause discarding without executing `immediate`, displaying options, or consuming one-time flags.
- Events load `after`, executed with identical ROOT / FROM after option effects conclude. They do not execute prematurely while players wait to choose, and repeated clicks on removed options do not re-execute.
- Options with unknown `trigger` are not presented to players or drawn by AI. Options lacking conditions remain selectable.
- `FROM` operations across event conditions, immediate effects, options, and AI weights restore pre-call values without clearing upper contexts to empty.

Four real-data tests cover re-triggering after delayed invalidation, player option and after order / FROM, unknown conditions, and loading of at least eight vanilla `after` blocks.

<a id="focus-event-lifecycle-依據與邊界"></a>

### Basis and Boundaries

Based on local vanilla `common/national_focus`, `events`, and locally archived [National focus modding](https://hoi4.paradoxwikis.com/National_focus_modding) and [Event modding](https://hoi4.paradoxwikis.com/Event_modding). Never granting rewards on unknown conditions is the engine's conservative policy; condition parsers still require completion to prevent valid vanilla event chains from being blocked by unsupported conditions.

Subsequent [v111 Political Batch](country.md#national-politics-2026-10-04) added focus tree switching and saveable random delay sampling. Pending: full historical conditions, capitulation completion rules, manual bypass entries, additional unknown conditions / effects, runtime character creation, and uncovered civil war branches. Events still operate on daily schedules; hourly delivery, vanilla RNG parity, cross-country global semantics of one-time events, and state / operative events remain under audit or integration. This batch does not claim complete vanilla fidelity.

<a id="decision-lifecycle"></a>

## Decision and Mission Execution Lifecycles

This batch rectifies execution lifecycles after focuses / events invoke decisions: previously cancellation conditions and cancellation effects were unloaded, missions only timed out, and variable costs / days were treated as zero. Regression confirmed for Bulgarian `BUL_cooperation_zveno_speech` cancellation, where seven days originate from country history variables; faction elimination ends the decision and clears domestic busy flags.

<a id="decision-lifecycle-已接入"></a>

### Integrated

- Standard decisions load `custom_cost_trigger`, `cancel_trigger`, `cancel_effect`, `remove_trigger`, and `cancel_if_not_visible`. Extra cost triggers only verify eligibility, while actual deductions are handled by vanilla `complete_effect`, avoiding duplicate deductions.
- Decision cancellation executes `cancel_effect`; premature removal or timer expiration executes `remove_effect`. When cancellation and removal coincide on the same day, cancellation takes precedence; this priority is an engine design choice without vanilla runtime verification. Unknown conditions are not treated as true, and unknown visibility does not trigger cancellation.
- Non-manual missions execute `complete_effect` when `available` explicitly holds; omitted `available` defaults to true per documentation. Cancellation executes `cancel_effect`, while expiration without success / cancellation executes `timeout_effect`. Old missions are removed before executing effects, preventing new missions started via callbacks from being dropped.
- Decision costs, durations, re-enable days, and scalar mission durations can reference country variables, reading current values at execution time; unknown values do not default to zero. The decision interface displays actual political power costs. Active durations remain fixed, unaffected by subsequent variable changes.
- `days_remove = -1` is stored as a permanent timer, terminable via conditions or scripts; date additions saturate to prevent overflow.
- `remove_decision` removes active decisions and clears execution / cooldown records without running finish or cancel effects; `remove_decision_on_cooldown` clears records of inactive decisions without affecting active timers. Based on local vanilla `documentation/effects_documentation.md`.

<a id="decision-lifecycle-存檔與冷卻"></a>

### Saves and Cooldowns

v107 adds per-country `decision_cooldowns`. Cooldowns start from the actual cancel / remove / normal end day, and permanent timers can re-enable after ending; one-time decisions remain restricted by execution records. Non-empty cooldown states fold into checksums, with serialization rejecting out-of-bounds or duplicate decisions.

Inactive decisions from v106 and earlier reconstruct old cooldown expiration dates from execution days, static durations, and re-enable days; active decisions preserve original timers, creating new cooldowns upon ending. Old versions cannot persist new cooldown fields. The shared workspace includes equipment policies in v108; the current overall version follows `crates/save/src/lib.rs`.

<a id="decision-lifecycle-手動任務完成"></a>

### Manual Mission Completion

`World::mission_completion_eligibility(owner, mission)` is a pure query. Validates country validity and survival, mission validity, active status, selectable flag, remaining duration, cancellation conditions, and available status in sequence. Explicit cancellation takes priority in rejection; visible cancels only when cancel_if_not_visible is true and explicitly invisible. Active missions do not re-check startup allowed criteria; missing available defaults to true, while unknown available rejects.

`Command::Country(CountryCommand::CompleteMission { owner, mission })` and `mission complete ID` (numeric index or string ID) remove old active entries before executing complete_effect upon success. Effects can restart the same mission, so the CLI does not determine success by "active table must lack this ID". Helpers do not execute effects when active entries are absent; repeated invalid actions do not alter checksums.

Named rejection reasons include InvalidCountry, InvalidMission, NotActive, NotSelectable, Expired, Cancelled, Unavailable, and Unknown. The GUI uses the same eligibility query, providing completion buttons and rejection reasons on selectable active items, see [Manual Mission Completion Interface](gui.md#gui-selectable-missions).

<a id="decision-lifecycle-邊界"></a>

### Boundaries

The second stage of days_remove after mission completion, categorized cancellation conditions, dynamic days with conditions, and 180-day fallbacks remain limited. Decision active modifiers and targeted_modifiers feature v119 execution / expiration / serialization; targeted decisions read targets and FROM context, though gaps remain regarding Unknown dynamic sources and full vanilla semantics.

<a id="targeted-decisions"></a>

## Targeted Decisions

Decisions featuring `targets`, `target_array`, `state_target`, or `target_trigger` are handled by dedicated data and candidate layers. World entries reside in `crates/core/src/sim/politics/targeted_decisions.rs`; instances and their daily update are in `targeted_runtime_state.rs` / `targeted_runtime_step.rs`, following the [targeted decision lifecycle](#targeted-lifecycle-rule).

<a id="targeted-decisions-資料"></a>

### Data

787 real data entries: 308 Complete, 7 Partial, 472 Unknown. Complete denotes only that candidate sets are exhaustive, not that execution is permissible; known portions of Partial cannot be treated as complete candidates. `TargetId::Country(u16)` and `State(u32)` (vanilla state ID) are not conflated, translating to internal indices upon entering World.

<a id="targeted-decisions-遊戲內規則"></a>

### In-Game Rules

| Item | Behavior |
| --- | --- |
| FROM | For country targets, FROM is that country; for state targets, FROM is that state (`World::script_from_state`). Recognized state parameters include `FROM = { ... }`, `FROM.owner`, `FROM.controller`, `owns_state = FROM`, and `transfer_state = FROM`. Upon unbinding, FROM reverts to original state. |
| Candidates | `World` provides country tag lookups, all states, `any_owned_state` / `any_controlled_state`, continents, and `ROOT.core_states`. Other filters remain Unknown, avoiding assuming completeness. |
| Preview | `World::targeted_preview`: One outcome per candidate target (Allowed / Rejected / Unknown), containing `target_root_trigger`, `allowed`, target conditions, costs, days, and cooldowns; dead country targets are uniformly rejected. |
| Launch | `CountryCommand::TakeTargetedDecision` re-previews, charges the cost, creates the instance if missing and takes it: `complete_effect` sees the available instance and its old timer, then the instance becomes active and `days_remove` is read. Preflight rejection leaves state untouched; unknowns after callbacks preserve applied prefixes, reporting partial application. See the [take command](#targeted-lifecycle-rule). |
| Missions | The timeout keys, `days_mission_timeout`, `selectable_mission` and `is_good` are read separately. Manual completion of an available selectable mission is the take command; automatic completion and timeout lead to the [mission outcome](#targeted-lifecycle-rule). |
| Update | `tick_targeted_decisions` runs the [daily lifecycle](#targeted-lifecycle-rule) once a day, countries in index order: available → active → cooldown with timers in days. Finished instances go to cooldown rather than being deleted; unknown conditions and timers are kept. |

<a id="targeted-decisions-介面"></a>

### Interface

- **CLI**: `targeted list [filter]` lists decisions with at least one selectable target; `targeted active`; `targeted take category decision target`; `targeted complete category decision target`. Targets can be country tags or state IDs.
- **GUI**: The decision panel lists player in-progress targeted decisions and missions under respective categories, displaying names (target names interpolated into text), remaining days, and status; manually completable missions feature completion buttons, displaying reasons when blocked.

<a id="targeted-decisions-存檔v110"></a>

### Saves

Old anchors are preserved for existing links; the current format stores the instances and the AI usage history, with active / taken / cooldown lists rebuilt on load ([saves and continuation](#targeted-lifecycle-rule)). Old formats are not read.

<a id="targeted-decisions-尚未完成"></a>

### Pending

The GUI can launch targeted decisions, and national AI daily selects conservatively available options in stable order. Unknown candidate sources conservatively reject; full array / event_target dynamic sources, full target syntax, and broader AI mission strategies remain limited. AI does not automatically complete selectable missions.

<a id="targeted-decisions-2026-10-06-候選準備成本"></a>

### 2026-10-06 Candidate Preparation Cost

World preview now prepares only candidate tables actually read based on `TargetDescription`: country tags, state IDs, designated state filters, or `ROOT.core_states`. Each evaluation reads real-time World, following existing candidate parsing, triggers, AI decision order, and effects; other runtime adapters reuse full contexts. No persistent caches or save fields were added. Execution entries and verification boundaries are in [Development and Verification](development.md#validation).

<a id="targeted-decision-gui-ai"></a>

## Targeted Decision GUI Launch and AI Narrow Slice

<a id="targeted-decision-gui-ai-gui"></a>

### GUI

The decision panel follows vanilla categories and row components. Each parsed, valid target whose `target_trigger` and `visible` explicitly hold has an independent launch button; the row displays target name, political power cost, duration, configured cooldown, and current eligibility. Unknown values display `?` and are not treated as free. If no valid visible targets exist, a reason row is displayed; FROM dependencies or unknown visibility do not expose the decision. Categories, allowed triggers, or target_root_triggers yielding unknown or negative outcomes do not output targets.

Launching dispatches the existing `CountryCommand::TakeTargetedDecision`. GUI snapshots are previews only; runner and Command handler share `World::apply_targeted_command`, which re-invokes real-time backend validation. If eligibility or resources change prior to clicking, preflight rejection occurs without cost deduction. The command also reports "partial effects applied; subsequent conditions unknown", distinguishing post-callback failures; the runner treats this outcome as world mutated. The GUI protocol publishes stable identifiers `targeted-launch/<category>/<decision>/<target-key>`; `none` rows cannot be launched.

<a id="targeted-decision-gui-ai-ai"></a>

### AI

`country_ai` invokes `ai_targeted_decisions` following `expire_decisions`. Processes only living nations that are not `human_country`; each nation launches at most once per day. Uses the identical visible target set and eligibility / resource validation, evaluating in fixed order by country index, category ID, decision ID, and target ID; highest positive weight wins, breaking ties by earliest appearance. Command execution re-validates. No decision commands are dispatched on behalf of player nations.

Reads `ai_will_do` from loaded `raw_body`, preserving FROM. Supports `base` and `factor` with numeric / existing resolvable variables, and script-ordered `modifier` triggers, `factor`, and `add`. Root base multiplies factor before modifiers apply. Decisions without ai_will_do are not autonomously selected; unknown triggers, unknown / non-finite numbers, duplicate values, and other root keys return `TargetedAiWeight::Unsupported(reason)` and are skipped. This is a deterministic positive weight sort, not claiming replication of vanilla random draws, AI strategies, dynamic target_arrays, or all script triggers. AI currently launches targeted decisions / missions; AI automatic completion of selectable missions remains unadded.

<a id="targeted-decision-gui-ai-每目標冷卻与保存"></a>

### Per-Target Cooldowns and Persistence

`targeted_uses` still stores `(category, decision, target, launched_day, ready_day)`, used solely for AI daily usage records; actual selection and cooldown eligibility are determined by instance state / timers, not derived from ready_day. Instances for separate targets are independent. When dynamic Dxx retire / are reused, local instances and instances pointing to that country from other nations are cleared, preserving unrelated targets.

Only the current format is read; old saves are not loaded or projected. GUI feedback is non-persistent, while applied instance prefixes and unknown reasons are persisted.

<a id="operative-recruitment"></a>

## Named Operative Recruitment

Named operative candidates, operatives undergoing recruitment, and delivered operative identities created via `create_operative_leader` are held by World and persisted in Save v110. The intermediate layers are `crates/core/src/operative_recruitment_pool.rs` (candidate pool) and `crates/core/src/operative_recruitment_runtime.rs` (pool entry → recruiting → delivered), with World logic in `crates/core/src/sim/intel/operative_recruitment.rs`.

<a id="operative-recruitment-遊戲內流程"></a>

### In-Game Workflow

| Entry | Behavior |
| --- | --- |
| Starting History | Undated `create_operative_leader` calls in `history/countries` are loaded alongside outer `if` limits (e.g. `has_dlc = "La Resistance"`). At game start, executed only if all limits hold. Vanilla contains 28 instances, all inside `if` without `else` branches. |
| Script Effects | `bypass_recruitment = no` enters the country's candidate pool. `yes` joins the agency immediately as a ready operative, occupying the lowest vacant slot; as before, this can exceed slot capacity granted by upgrades. Missing or unrecognized `bypass_recruitment` takes no action (unspecified in vanilla), matching previous behavior. |
| Player Recruitment | `Command::Intelligence(IntelligenceCommand::RecruitCandidate { owner, candidate })`. Requires an established agency, vacant slots, and candidate belonging to that country; upon success, candidate leaves pool, occupying lowest vacant slot. Rejections do not alter state. |
| Daily | In `tick_intel`, recruiting operatives count down in sync with anonymous operatives; pausing together during agency upgrade construction. Duration is `NOperatives.AGENCY_OPERATIVE_RECRUITMENT_TIME` (30). Upon expiration, joins agency as ready operative, with `Operative.identity` pointing to identity. |
| Anonymous Recruitment | Existing `RecruitOperative` cannot occupy slots reserved for named operatives in recruitment. |

Slot capacity is uniformly computed by `World::operative_slot_capacity`: 1 base slot plus `new_operative_slot_bonus` per upgrade level. Commands, GUI, and recruitment workflows share this function.

<a id="operative-recruitment-介面"></a>

### Interface

- **CLI**: `intel candidates` lists candidates (ID, name, traits, nationality) and operatives in recruitment; `intel hire ID` recruits candidates, displaying reasons upon rejection; `intel show` displays names alongside operatives.
- **GUI**: The agency panel operative slots display named operative names or "Recruiting: Name · N days remaining". A new "Operative Candidates" section displays 3 candidates per page with pagination, each featuring a "Recruit · 30 Days" button; buttons disable when slots are full or upgrades are under construction.

<a id="operative-recruitment-存檔v110"></a>

### Saves (v110)

- `Operative` adds `identity`. Loads from v109 saves default to `None` without fabricating identities.
- Appends `state_operative_recruitment` section to `state_all`, saving sequentially: candidate ID generator, candidate pool, operative ID generator, in-flight records, and delivered identities.
- Each candidate specification stores only raw scripts (`raw_items`), source, and diagnostics, reconstructing other fields via `from_script` upon loading. Tests verify reconstructed vanilla candidates match pre-save states identically.
- Upon loading:
  - `OperativeRecruitmentRuntime::restore` validates IDs, references, and countries, failing entire save load on errors;
  - Each operative's `identity` must belong to delivered identities of that nation, with no duplicates.
- Checksums fold in recruitment state only when non-empty (tag 110).

<a id="operative-recruitment-尚未建模"></a>

### Unmodeled

Records limits of the v110 sub-batch at the time; candidate refresh, capture durations, and progression were subsequently integrated in v156, with loaded numeric traits and playable flows documented in v161 Intelligence Delivery. Named AI auto-recruitment and the complete vanilla intelligence matrix remain open; captured / retired states are kept separate from active, delivered history ledgers.

<a id="intel-agents-2026-10-05"></a>

## Operative Identity and Traits Sub-batch

This sub-batch continues existing named recruitment from baseline `e8563fbfcd06237b02c774d9bcccaf7da1ec7201`. This is not a complete recruitment refresh or death lifecycle. Save format remains v117, without adding World state, binary fields, or daily runner interfaces.

<a id="intel-agents-2026-10-05-可操作範圍"></a>

### Operable Scope

- `RecruitCandidate`, anonymous `RecruitOperative`, CLI, and GUI candidate previews share living country / established non-upgrading agency eligibility. Named recruitment cost remains slot reservation and defined recruitment days; no PP or factory deductions were added. Anonymous recruitment follows existing rules.
- Scripted `bypass_recruitment = yes` maintains original instant delivery contracts, deliverable during upgrades and exceeding normal slot capacity.
- `Command::Intelligence(IntelligenceCommand::RetireOperative { owner, slot })` and `intel retire SLOT` remove uncaptured living operatives; canceling preparations requiring them and removing them from network assignments, cleaning up empty assignments. Captured operatives cannot be retired.
- Original captured / ready / days_left countdowns remain capture models. Capture countdowns are no longer frozen by agency upgrades; operatives are released if capturing nations cease to exist. Training pauses during upgrades.
- Daily operation cleanup excludes nonexistent, training, or captured personnel, and deceased targets; commands also reject captured operatives abnormally flagged ready.

Identity query `operative_identity_status(country, id)` derives `Ready`, `Training`, `Captured(captor)`, or `Removed` from saves. `Removed` **signifies solely that delivered identities lack live links**. Historical identities preserve names, raw scripts, and original slots; subsequent same-slot recruitment will not resurrect them. CLI displays `Removed (no live link; cause unknown)`. Retirement command names denote immediate actions, without saving retirement or death causes; no automated death, capture death chances, or death/retirement history queries exist.

<a id="intel-agents-2026-10-05-特質的明確支援範圍"></a>

### Explicit Support Scope for Traits

`IntelData.operative_traits` reads `modifier` inside `leader_traits` with `type = operative` from sorted `common/unit_leader` files. Data uses BTreeMaps, avoiding accumulating in HashMap iteration order. All finite numbers are retained; unparsed or unconsumed modifiers are listed as unsupported. Unknown trait IDs are explicit, with CLI `intel candidates` and `intel show` displaying diagnostics while candidate raw scripts remain unchanged.

| Modifier Prefix | Applicable Operations | Consumed Suffix |
| --- | --- | --- |
| `operation_infiltrate` | civilian, armed_forces_army / navy / airforce | `_risk`, `_outcome` |
| `operation_steal_tech` | civilian, army / navy / airforce | `_risk`, `_outcome` |
| `operation_capture_cipher` | capture_cipher | `_risk`, `_outcome` |
| `operation_rescue_operative` | rescue_operative | `_risk`, `_outcome` |

For each operative in an operation, deduplicated and ID-sorted trait values are summed, with anonymous operatives contributing 0; then averaged across all participants. Execution probability is `clamp(base_probability * (1 + mean_modifier), 0, 1)`. Empty sets return base probability without division by zero. **Multi-operative averaging and multiplier integration into simplified probability models are explicit approximations, not claiming identical settlement algorithms to vanilla.** `_outcome` influences extra outcome rolls, while `_risk` influences capture rolls; zero base probability remains zero.

Vanilla seducer / infiltrator infiltration multipliers, safe_cracker tech theft / decryption multipliers, escape_artist rescue risk multipliers, and commando decryption risk / outcome multipliers are consumed within this scope. These represent execution points at the time of the v117 sub-batch; v156 integrated progression, with subsequent v161 integrating loaded numeric traits including detection, actual costs, sabotage gains, counter-intelligence, and extraction, detailed below. Traits lacking numeric effects retain original definitions without fabricated bonuses. CLI preparation requests with unknown / unsupported operation IDs are explicitly rejected.

<a id="intel-agents-2026-10-05-存讀與兼容"></a>

### Saves and Compatibility

Validation added to `state_operative_recruitment` load sections: living identities must belong to that nation with consistent original slots; living slots must not duplicate or collide with recruiting slots; recruiting records cannot lose agencies; captured operatives cannot be simultaneously ready, and captor nations cannot be self or out-of-bounds. Load operates on staged Worlds; errors leave caller worlds untouched.

Does **not** validate scripted over-capacity operatives against normal slot limits, nor reject historical delivered identities lacking live links, preventing breakage of valid older v117 saves. Captor nations that have disappeared can still load, releasing operatives on the next day. Field orders and pinned synthetic world serialization contents remain unchanged.

<a id="intel-agents-2026-10-05-驗證與目前限制"></a>

### Verification and Current Boundaries

Named AI auto-recruitment, full trait effects, and complete operation visibility remain limited; v156 candidate refresh, death, and progression wire as described below. Historical sources and external save checks focus on save files, avoiding treating ignore or controlled captured states as genuine legacy captured fixtures.

<a id="intel-agents-2026-10-05-後續候選刷新時鐘提案尚未實作"></a>

### v156 Operative Lifecycle and Candidate Refresh

After waiting `AGENCY_OPERATIVE_RECRUITMENT_TIME=30` in empty slots, slots lacking candidates generate named candidates using actual national male names and domestic nationality; mature candidates become ready immediately upon recruitment. Historical / scripted candidates retain post-selection training contracts. Counts, male selection, single domestic nationality, default recruitment weights, and sequential trait sampling are explicit derivations; female names, portraits, multiple nationalities, and complete candidate refresh combinations remain open. Standard recruitment adheres to vanilla 10-operative limits, retaining existing scripted over-capacity identities.

Capture countdowns now represent execution deadlines, releasing captives when captors disappear; vanilla `prevent_captured_operative_to_die` in active rescue operations protects captives, resuming countdowns upon cancellation. Suicide pills read `operative_death_on_capture_chance`, checking once on first daily settlement after capture and saving flags; this timing and freezing clocks during rescue operations are daily approximations. Death persists name, identity, captor, date, and reason, clearing missions and personal progression; subsequent same-slot identities do not inherit predecessor XP.

Traits read vanilla `cost` / `gain_xp_leader`, evaluating missions, operations, ROOT country, nationality, and AND / OR / NOT conditions, granting no XP on unknown conditions. Existing network creation missions consume 1 XP daily, and successful operations consume 18 XP on completion; 7 cost-bearing trait conditions can be evaluated, with progressed probability modifiers entering active operations. Rescue escape traits / language nationality bonuses read vanilla on-action weights. Four persistent missions and current numeric trait execution are integrated in v161; complete skill levels, precise XP aggregation, and event scopes remain open.

v156 persists refresh clocks, generated candidates, personal / trait XP, progression traits / nationalities, capture checks, and death dossiers; legacy reads default to empty, rejecting down-writing when non-empty. GUI and CLI display progression, refresh, rescue timers, and death reasons. 18 new fixtures written, awaiting unified testing.

<a id="intel-visibility-v156"></a>

### Four Intel Categories, Quantity Thresholds, and Faction Sharing (In Development, v159)

Unified read-only projections aggregate across civilian / army / navy / air. Sources preserve independent components: vanilla ideology and trade law `*_intel_to_others`, cipher passive / active bonuses, legacy crypto tech ratios, actual air recon pools, and v159 radar, actual land / sea / air battles, and captured operative pools. Reads `NIntel` source / national ceilings, quantity brackets, research / doctrine / focus, design, base, and mission map detail thresholds; national modifiers read from ideas, tech, leaders / advisors, agency upgrades, doctrines, BOP, active decisions, and dynamic scripts. Unknown dynamic expressions do not increase visibility; `intel_from_combat_factor` and `intel_from_operatives_factor` enter real source returns.

Comments on `NCountry.INTEL_FROM_ALLIANCE_FACTOR=0.3` provide the sharing formula: difference between highest direct intel among faction members and own direct intel multiplied by factor; comparing direct sources only without recursive amplification. Shares four numeric values, without fabricating or sharing named unit / ship / province sightings. Existing raid probability intel factors consume four intel categories corresponding to raid type.

Player quantity results are `Unknown`, `Range` (containing upper/lower bounds), or `Exact`; low intel does not attach actual raw figures in projections. Domestic information is exact; foreign focus trees / current focus progress follow vanilla thresholds. Diplomatic division counts, intel GUI overviews, CLI `countries/country/state/states`, JSON state selection, war / faction military totals, and legacy state left sidebars consume identical projections. Legal state owners do not equal controllers; factories evaluate by state capital controller; foreign population, resources, garrisons, resistance / compliance lacking verified thresholds remain hidden. CLI foreign units and map counters require actual domestic contact before processing division templates and quantity thresholds; foreign manpower, organization, experience, and orders are not automatically revealed when national intel reaches 100%. Province supplies are readable only when domestically controlled or where domestic units reside; internal debug/eval raw diagnostic APIs are preserved.

v159 dynamic sources consume explicit formulas in `common/defines/00_defines.lua`: daily decay by `(Intel - FLAT_DECAY) * MULT_DECAY`, then adding total daily real gains to pool via `LOG_FACTOR * ln(1 + IntelOfDay) + IntelOfDay / DIVISOR`; division term is zero when divisor is zero. Contribution limits and absolute pool ceilings are independent; reserves exceeding contribution limits delay decay. Land combat uses actual engaged divisions, reserves, CAS, and recon receipts; named naval combat records contacted ship types only after physical outcomes commit, excluding undiscovered submarines from surface contact; named / anonymous air combat and carrier plane sorties write returns. Captured surviving operatives grant captor daily returns, stopping upon release. Source identity, millionths fixed-point pools, pending days, and settled days persist per v159; legacy reads clear, non-empty states reject down-writing, and empty states leave checksums unaltered.

Radar consumes domestically controlled operational radar stations, calculating national coverage based on vanilla level / max level, 1.25 multiplier, 0.5 stacking, and covered target land province ratio; allied stations enter via single direct intel sharing without duplicate borrowing. Station centers and ranges reuse engine approximations. Normalization of covered land province additions and sea province shipping / trade flow terms remain unconfirmed, strictly reading rules without fabricating ships across sea regions.

| Player Entry | v159 Consumed Eligibility | Pending Boundaries |
| --- | --- | --- |
| Country, diplomacy, intel, war, and faction military strength | Four quantity brackets and non-recursive sharing; unknown members keep totals unknown | Full research, templates, equipment design detail views |
| State sidebar, damage, occupation, supply | Foreign factory gating; private details hidden; domestic physical damage and supply | Foreign rail / hub route thresholds not yet converted to selectable numeric primitives |
| Map units, CLI units | Actual domestic contact; grouped by unit true owner; health / org / orders hidden | Vanilla precise land search and localized quantity curve |
| Air / naval mission maps | Own actual bases / assigned assets visible; foreign air missions 30% range, 60% exact; naval 50% mission type, 80% task force count | Air superiority error projection and full vanilla icons / hover tooltips |
| Ship sightings | Valid per-ship records retain identity; invalidated by expiration, ownership change, or sector shift | Does not fabricate ship identities from national sharing, nor expose undiscovered subs in fleet |

#### Player Entry × Intel Level Matrix (C2 Audit, 2026-10-09)

Percentages below reflect civilian / army / navy / air intel **against target country**, sourced from `NIntel` in local `game-data/common/defines/00_defines.lua`; equal signs represent threshold reached. Current state in `query::*` refers to player projections; `World`, raw `Snapshot`, and internal diagnostics are not player-visible. Own data is exact; invalid or non-evaluable category modifiers keep foreign values Unknown. `Range` is an engine linear derivation from vanilla endpoints, not an official published interval formula.

| Player Entry and Fields | Vanilla Level / Source | Current `query::*` Projection | Pending Boundaries |
| --- | --- | --- | --- |
| Country / diplomacy / intel overview: factories, fuel, manpower, convoys, divisions, ships, wings | Civilian factories 10% range / 50% exact, fuel 30/70, manpower 10/70, convoys 10% range only; army divisions 5/70, navy ships 10/80, air wings 0/70 | `government::country_intel_row`, `client::country_intel_inspection`; war / faction totals aggregated via `presentation`, unknown members make total unknown | Trucks, trains, supply, service manpower, and ship classes loaded from vanilla endpoints, but player rows omit per-item breakdown |
| State sidebar / selection: owner, capital controller, 3 factory types | Geographic identity public; factories follow capital controller civilian 10/50% | `client::state_intel_inspection`, `economy_ui` output `Unknown` / `Range` / `Exact` without raw numbers | Foreign population, resources, garrisons, resistance/compliance, repair queues lack verified thresholds; kept hidden |
| Map army counters / CLI division details | Requires domestic map contact; army counts 5/70%; basic template 30%, exact 80% | `presentation::visible_counters`, `client::country_division_intel_inspections`; no contact no identity; strength, org, XP, orders open only to domestic | Vanilla localized recon curves and foreign unit health bar eligibility unconfirmed; 100% intel does not expose named divisions |
| Air mission icons / mission plane counts | Evaluated per 18-mission array: 30% range / 60% exact | `app::air_zone_intel` projected per mission, not using nonzero values to determine presence | Combined air superiority percentage and full hover details unprojected |
| Naval mission icons / task force counts | Naval 50% visible mission type, 80% exact count | `app::naval_zone_intel`; 50-80% count unknown, no fabricated ranges | Vanilla intermediate blur range and full hover details unknown |
| Ship sightings, subs, recon plane sightings | Per-ship valid contact is independent eligibility, cannot be fabricated from national intel or faction sharing | `government::recon_*` and maps provide valid spotted ship identities only | Undiscovered subs and expired contacts remain hidden |
| Focus tree, completed focuses, current focus & progress | Civilian 50% tree / completed; 70% current & progress | `app::foreign_focus_intel` constructs visible fields separately | Current progress given in days; full vanilla UI format pending audit |
| Research counts, completed tech, active research | Civ/army/navy/air count 50/30/30/30%; completed 70% each; active 80% each | `client::foreign_research_intel` outputs researched count, researched IDs, active IDs per 4 category thresholds; player JSON `intel_visibility.research`, CLI `intel research`, and GUI consume same projection; hidden values `null`, empty `[]`, omitting progress; domestic `research` query reads domestic only | Vanilla tech categories lack direct category fields; local 12 tech folders explicitly map, unassigned tech checks parent in `sub_technologies`. `always = no`, hidden tech in `special_projects_tech.txt` excluded; unknown sources/folders make research intel unavailable, avoiding direct reads of `Snapshot.researched` |
| Major doctrines, sub-doctrines, mastery, ideas | Army/navy/air 30/50/70%; ideas 0% across 4 categories | `IntelCapabilities` determines eligibility per category | Foreign concrete items lack restricted projections; 0% idea threshold requires valid category source, not raw world exposure |
| Army templates / equipment ratios / design | Basic template 30%, equipment ratio 70%, exact template & design 80% | `client::country_division_intel_inspections` handles basic / exact identity | Foreign equipment ratios and design attributes lack restricted listings; thresholds alone do not publish raw designs |
| Naval ship types / classes / designs | Type 10%, class 50%, design 80% | `IntelCapabilities` checks eligibility; ships require valid sightings | Restricted lists for types, classes, designs unhooked |
| Air wing airframes / equipment designs | Airframe 30%, design 80% | `IntelCapabilities` checks eligibility; mission aircraft follow mission array | Foreign wing design breakdowns unhooked |
| Trade partners / resource routes / trade routes & tooltips | Civilian 10/50/70/90% | `IntelCapabilities` checks eligibility | Route numeric primitives and hover content unhooked |
| Naval / air base map details | Sea/air 30% reveals all bases; port details 0/10/30/70/80%, airbase details 0/30/70/80% | `IntelCapabilities` provides levels | Map per-base restricted details separation from raw `Snapshot` pending |
| Local province supply / domestic rails & hubs | Readable when domestically controlled or where domestic divisions reside, not guessed from foreign intel | `client::province_supply_intel_inspection`, `logistics::panel`; maps render domestic rails & hub values | Local map primitives rendered by `gpu::supply` via raw snapshots, with control filter fixed to domestic |
| Foreign maritime supply routes / hover | Army 50/70%; vanilla notes on `ARMY_MIN_INTEL_FOR_SUPPLY_ROUTES*` explicitly specify **convoy routes for supply transfer** | `IntelCapabilities.supply_routes` / `.supply_tooltips` provide eligibility only | Maritime route primitives unhooked; must not apply thresholds across entire foreign rail network |
| Foreign rail / hub routes and damaged construction status | Civilian `CIVILIAN_MIN_INTEL_TO_SHOW_RAIL_STAUS=40%` indicates supply map hover displays damage / construction status; vanilla lacks "foreign rail geometry globally visible" threshold | Player maps omit foreign rail lines and hub values, avoiding encoding unknown states as zero | Requires separate route identity source and valid restricted numeric primitives; hidden until then |

The table above separates loaded thresholds from viewable fields. Pending entries should form `query::*` results free of private raw values before consumption by CLI / JSON / GUI; raw `Snapshot` arrays must never be exposed directly to players.

Research projections map explicitly based on twelve `folder.name` entries in local `common/technologies`: industry/electronics to civilian; infantry/support/armor/artillery to army; standard and MTG naval trees to navy; standard and BBA air trees to air. This folder-to-category mapping is an engine derivation; vanilla definitions provide four visibility thresholds without attaching `NIntel` categories to individual techs. Unknown or new folders invalidate foreign research queries, preventing undercounting. Queries exclude progress, slots, or sub-threshold IDs.

Mission map colors represent verified active operations without encoding raw advantage ratios into colors; low intel regions remain unknown. Air mission enums map explicitly to 18 vanilla array entries. Naval 50-80% blur ranges are unconfirmed in vanilla, displaying mission types while values remain unknown, without fabricating secondary intervals. Linear bracket narrowing, localized counts using national brackets, multiplier ordering, radar ranges, captured operative flows, and existing aviation formulas are explicit derivations.

Unlocalized networks and unbound tokens in v159 yield no intel; v160 state networks and bilateral tokens are detailed in Geographical Networks and Operation Permits. Dynamic event pools, complete trade / transport combat and foreign land-based naval aviation receipts, vanilla retreating division sources, full research / doctrine / equipment details, and diagnostic restricted snapshots remain incomplete. Snapshots and raw CLI/debug/eval APIs remain for diagnostic simulation, not usable as player intel. 29 new NOT_RUN fixtures cover source reads, daily decay, modifiers, captives, sharing, saves/rejections, and ship sightings.

Actual hourly land combat retains eligible candidates prior to frontline / reserve filtering, sorting into front and reserve based on real `Side.front`; observing nations must possess actual frontline divisions, generating returns only during actual engagement. Receipts are sorted by hour/province/observer/target and deduplicated before entering daily pools; retreating divisions and unconfirmed fighter sorties yield no returns. Two additional fixtures for hourly engagements / out-of-order aggregation are added, NOT_RUN, totaling 31 fixtures.

<a id="civil-war"></a>

## Civil Wars and Dynamic Countries

**Status: Integrated in-game.** Vanilla `start_civil_war`, `create_dynamic_country`, and `add_civil_war_target` / `remove_civil_war_target` execute; `has_civil_war` and `original_tag` respond according to actual state; three World fields are persisted in **v113** saves (see Save v113); when civil wars end via annexation or AI capitulation, the victor receives the loser as "returning forces of the same country", returning defeated dynamic countries on the same day.

<a id="civil-war-已接入"></a>

### Integrated

- **Effect Routing** (`crates/core/src/script/effects.rs::effect_civil_war`, dispatched via `World::effect` keyword table):
  - `start_civil_war = { ideology … size … states … attached_effects }`: Parameters and specifications follow `game-data/documentation/effects_documentation.md`; rejected launches (country dead, already in civil war, no free dynamic tags, no states defecting) record audits without morphing into separate wars.
  - `create_dynamic_country = { original_tag copy_tag … }`: Borrows a free `D##`, copying bases from `copy_tag` (or `original_tag`), executing attached effects in its scope.
  - `add_civil_war_target = TAG` / `remove_civil_war_target = TAG`: Pairs (smaller ID first) count as civil war participants.
- **Triggers**:
  - `has_civil_war` evaluated by `World::in_civil_war`: Revolutionary side, mother country, and paired nations in `add_civil_war_target` qualify (previously fixed to false).
  - `original_tag` / `original_tag_to_check` compared via `World::original_tag_of`: Dynamic countries count as the nation they represent; standard nations remain themselves.
  - `any_country_with_original_tag` filters dynamic countries by original tag.
- **Ending Civil Wars** (`inherit_civil_war_loser`) integrated into two paths:
  - `annex_country` effect (player peace conferences route here after expiration).
  - AI capitulation (`country_ai::check_capitulations`).
  Victors receive remaining divisions (templates merged, commanders retained), air wings, fleets, stockpiles, manpower, and trains; treated as "own forces" rather than captured equipment. Player peace conferences no longer zero out civil war forces during wait periods (`peace.rs`), as opponents inherit forces upon conference conclusion.
- **Named Identities for Navy and Air Force** move with civil wars:
  - Air Force: Wings based in revolutionary states along with aircraft batches recorded in `aircraft_service` transfer allegiance, deducting from mother country totals (`move_service_wings_to`), allocating remainders via `air_ratio`.
  - Navy: Fleets homeported in revolutionary states along with named ships (`naval_ship_runtime`) transfer; remaining named ships allocate proportionally by whole fleets in ID order (`split_named_navy_to`), with anonymous totals allocated via `navy_ratio`. Upon annexation, `move_named_navy_to` returns whole navies with ship names, and `synchronize_naval_counts` maintains "named ≤ total" invariants (verified on save load).
- **Save v113**: Persists `civil_wars`, `civil_war_targets`, and `dynamic_original`; files v112 and older load as empty. Corrupted records (non-real countries, revolutionary tag not borrowed D##, unsorted pairs, mappings to non-dynamic tags) reject entirely. Fields fold into checksums only when non-empty, preserving hashes for games without civil wars.

<a id="civil-war-已知簡化"></a>

### Known Simplifications

- When `states` is omitted, vanilla selection is unconfirmed; the engine selects uniformly by capital province ID.
- Division splitting ignores geography, taking divisions located in revolutionary states first; units may coexist with enemy forces in the same province.
- Named ships allocate by whole fleets in ID order, possibly slightly below target ratios (supplemented by anonymous totals).
- Revolutionary factions do not carry focus completion records, flags, production lines, trade, or intelligence agencies.
- `keep_scientists_trigger` is parsed and consumed per scientist, allocating political characters by head leader and `keep_political_party_members`. Full role lifecycles remain uncompared against vanilla.
- Air force reserve stock in `aircraft_service` does not split proportionally; deployed wing batches move directly.

<a id="civil-war-還沒做"></a>

### Historical Pending (Partially Integrated Later)

Retained for historical audit context; existing tag civil wars and dynamic reservations have subsequent entries, and scientist / political party retention have active consumers.

1. Spanish-style existing tag civil wars (`declare_war_on = { type = civil_war }`, SPA/SPB/SPC/SPD).
2. `puppet` with `end_civil_wars = no`, `reserve_dynamic_country`, `keep_political_party_members`.
3. AI behavior regarding civil wars (foreign intervention, volunteers, wargoals against revolutionaries).
4. GUI display (war lists labeling civil wars, dynamic country names).
5. Dynamic country national flavor on `on_civil_war_end` hooks (vanilla relies on events, which function).

<a id="civil-war-相關"></a>

### Related

- Specification Sources: `game-data/documentation/effects_documentation.md` (`start_civil_war`, `create_dynamic_country`, `add_civil_war_target`) and `triggers_documentation.md` (`has_civil_war`).
- Dynamic Tags: `game-data/common/country_tags/zz_dynamic_countries.txt` (75 tags from `D01`).
- Tests: `crates/core/src/sim/civil_war_tests.rs` (9 synthetic + 1 real 1936 Germany).

<a id="civil-war-v114-回收補強"></a>

### v114 Recycling Enhancements

Dynamic tags fully clear national state and external references before reuse; retired equipment designs retain ID definitions, isolating namespaces for new countries. Colonial training severs destroyed country references while preserving invested resources. Focus persistence and save compatibility are detailed in v114.

<a id="cosmetic-tags"></a>

## Cosmetic Tags

<a id="cosmetic-tags-脚本与身份"></a>

### Scripts and Identity

`set_cosmetic_tag = name` sets or replaces cosmetic tags, `drop_cosmetic_tag = yes` revokes them, and `has_cosmetic_tag` compares active values. Country scope only. Names allow alphanumeric characters and underscores up to 128 bytes; invalid inputs log unsupported audits without being treated as file paths.

Real country tags, IDs, territorial sovereignty, and diplomatic relations remain untouched. Cosmetic tags do not create new nations. Vanilla aliases `SOS`, `SOT`, `SOB`, and `SOP` are loaded and matched conditionally; the legacy special case unconditionally pointing `SOP` to the Soviet Union has been removed.

Historical cosmetic tags support top-level country effects, DLC conditions (NOT / AND / OR / always and if / else_if / else), and date blocks not exceeding start dates. Engine currently starts at 1936.1.1; date blocks are sorted chronologically, preventing 1939 branches from executing prematurely; dynamic countries, foreign scopes, and state scopes do not recursively pollute domestic scopes. Indeterminate conditions do not match, and else branches are not assumed true. Canada selects CAN_UK or CAN_ALY under Together for Victory. This logic replays cosmetic effects without acting as a full country history interpreter, nor adding 1939 start scenarios.

<a id="cosmetic-tags-显示"></a>

### Display

Map names, top bar flags, unit counter flags, diplomatic details, country lists, state info, occupation panels, intel targets, and equipment manufacturer names connect to runtime identity. Names evaluate cosmetic ideology key, cosmetic base key, real country ideology key, and real tag in order; falling back to real flags when cosmetic art is missing.

Runtime cosmetic or ideological shifts rebuild country name and counter atlases, refreshing top bar flags; refreshing even if map control remains unchanged. Flag cache keys combine real identity, cosmetic tag, and ideology. The 2026-10-03 display update hooked country selection, trade, tension, war, faction, subject, and peace lists into the same name / flag path, with click targets retaining real country IDs. Cosmetic flags evaluate only active ideology and base assets, falling back to real countries when missing to avoid selecting flags from other ideologies.

Loads `color` from `common/countries/cosmetic.txt`, applying overrides from `colors.txt`. Political maps, occupation backgrounds / stripes, faction maps, air / naval zone palettes, and country color counters use cosmetic colors; falling back to real colors when missing. Software rendering snapshots maintain their own palettes, restoring original colors upon tag revocation. Colors originate from install data without adding save fields (introduced in v104, current writer is v120). color_ui and supported conditional histories are integrated as detailed below.

<a id="cosmetic-tags-存档与兼容"></a>

### Saves and Compatibility

Saves updated to v104, storing optional tags per country and folding into checksums. Serialization verifies country counts and tag legality.

v103 and earlier lack cosmetic fields, reconstructing from unconditional start history on load; unable to restore runtime renames prior to saving. Legacy exports for regression tests omit cosmetic fields; standard `save_to` uses v120.

<a id="cosmetic-tags-条件历史color_ui-与桌面验收2026-10-03"></a>

### Conditional History, color_ui, and Desktop Acceptance (2026-10-03)

Loads independent `color_ui` for countries and cosmetics; utilized by country color counters and software counters, while political maps retain `color`. When cosmetics lack UI colors, map colors are used; when cosmetics lack both, falls back to real country UI colors. Austria-Hungary vanilla values are map `[194, 198, 215]` and UI `[255, 255, 255]`. Revoking cosmetics restores real palettes; colors derive from static data without adding save fields.

<a id="claude-non-aggression"></a>

## Non-Aggression Pact Backend

<a id="claude-non-aggression-做了什么"></a>

### Implemented Features

- **Script Effects** (`crates/core/src/sim/non_aggression.rs`, routed in `script.rs` and `script/effects.rs`): `diplomatic_relation` executes, with `active` defaulting to yes.
  - `non_aggression_pact`: Bilateral pacts between two parties, maintaining one record per country pair; no duplicates; rejected if targeting self, unknown tags, dead countries, or warring states (logged to script audit); `active = no` dissolves pacts safely.
  - `guarantee`: Unidirectional from active country to target (matching `give_guarantee` / `has_guaranteed`); `military_access`: grants access to target (matching `has_military_access_to`, canceled with `active = no`).
  - `docking_rights`, `air_base_access`, `puppet`, etc.: Engine lacks corresponding states; logged to audit without mutating state. This effect is **not** complete.
- **Triggers**: `has_non_aggression_pact_with` checks active, unexpired pacts; truces no longer masquerade as pacts, and expired pacts return false. Scripts like `germany.88` inspecting this condition before dissolution see true pacts.
- **Duration and Breaking** (Values from `NDiplomacy` in `common/defines/00_defines.lua`, rules from local wiki Diplomacy):
  - Pacts expire after `NAP_EXPIRY_MONTHS` (48) months, computed by `World::add_months` / `months_between` on a 365-day calendar without leap years (retaining month days, clamping short months to month-end, no Feb 29).
  - Pacts are unbreakable during the initial `NAP_UNBREAKABLE_MONTHS` (12) months; unbreakable without shared borders; subsequently requiring own border troops not fall below specific force balance ratios: 12-18 months 2:1, 18-24 months 1:1, 24+ months 1:2 (`NAP_BREAK_FORCE_BALANCE_1..3`, stepping down every `NAP_FORCE_BALANCE_RULE_MONTHS` (6) months).
  - `World::can_break_non_aggression` returns specific rejection reasons (`NapBreakRefusal`); `DiplomacyCommand::BreakNonAggression` and CLI `diplomacy break-nap TAG` dissolve pacts only when allowed.
  - Pacts signed via diplomatic requests use 48-month durations and record signing dates (previously fixed 365 days).
- **Save v99**: `non_aggression` evolves from (country, country, expiration) to (country, country, expiration, signed_day). Reading v98 and older saves preserves expiration, setting signing date to 365 days prior; writing legacy formats drops signing dates. Deserialization validates country IDs, pair ordering, uniqueness, and signing dates not exceeding expiration. Checksums include signing dates.

<a id="claude-non-aggression-没做或无法确认"></a>

### Unmodeled or Unverified

- **Border force calculations** are approximations: divisions stationed in **own** provinces directly adjacent to target territory, summing supported combat battalions in templates (defaulting to 9 if absent). The precise scope of vanilla "brigades on border" (depth in provinces, allied inclusion, support units) lacks comparative data.
- **AI never initiates pact breaking**; faction calls into war, `JOINING_NAP_WAR_PENALTY` (war support penalties for breaking unbreakable pacts), and interactions with guarantees remain unhandled.
- Treaty equipment / market acceptance bonuses (`EQUIPMENT_PURCHASE_ACCEPTANCE_NON_AGGRESSION_PACT`, etc.) lack backing systems.
- Graphical access is integrated via [Diplomatic Treaties and Cryptology GUI](country.md#gui-diplomacy-cryptology): dates, condition descriptions, break buttons, and command queues.
- Calendar limitations: Engine calendar fixes years to 365 days without leap years, with month lengths matching real calendars (Feb fixed at 28 days); 48 months evaluates on this calendar (pacts signed in early 1936 expire early 1940 without Feb 29).

<a id="gui-diplomacy-cryptology"></a>

## Diplomatic Treaties and Cryptology GUI

<a id="gui-diplomacy-cryptology-外交条约"></a>

### Diplomatic Treaties

Diplomatic country details display treaty expiration dates, break buttons, and active rejection reasons. First-year locks, absence of shared land borders, and insufficient border battalions display corresponding explanations. Inexecutable actions provide no click targets.

Clicking verifies the active world via `nap_command` before dispatching `DiplomacyCommand::BreakNonAggression`. Simulation threads re-validate rules upon execution, preventing shifts occurring after UI display from bypassing constraints.

Border force math reuses backend logic: divisions on domestic provinces bordering opposing land, summing supported combat battalions; excluding naval transports. This is an engine approximation, not claimed as an exact vanilla algorithm.

<a id="gui-diplomacy-cryptology-密码破译"></a>

### Cryptology

The intelligence agency panel adds Agency and Cryptology tabs. The cryptology tab displays target nations, half-point accumulated decryption points, progress bars, potential daily speed, breaking / paused / active status, and controls to start, pause, and activate ciphers.

Daily speed follows backend upgrade modifiers and rounding; wartime speed is double peacetime speed. Displayed values reflect potential speeds, without accumulating while paused. Activation requires full decryption without active deployment. Points halve upon effect expiration, requiring decryption to restart.

The cryptology page lists upgrades affecting cipher departments, strength, and decryption capacity, validating established agencies, upgrade tiers, free civilian factories, prerequisites, and active construction; construction displays remaining days and cancel buttons.

Target selectors expanded from 17 countries to 17 per page, preserving occupier / major priority ordering, supporting pagination across surviving nations.

The GUI uses `IntelligenceCommand::Cipher`, with `CipherAction` as a transient enum not written to saves. CLI and GUI share `can_cipher_command`; execution re-validates surviving targets, established agencies, cipher departments, and progress, with rejections avoiding creating new progress entries.

<a id="peace-conference"></a>
## Peace conferences

Vanilla HoI4 peace conferences run through a state-by-state turn-based bidding system where winners spend score to annex, puppet, or liberate.

The current implementation provides a programmatic API (`World::peace_conference`) for scripting and tests. Full interactive multi-round bidding with AI evaluation is a known simplification.

<a id="peace-equipment-v160"></a>
### Equipment transfer at peace (v160)

When a country capitulates and peace is signed:
- A fraction of the defeated nation's stockpile transfers to the victor, based on war participation score.
- Named air wings and naval ships that were not destroyed in combat transfer to the new controller according to treaty terms.
- Equipment in field divisions that are disbanded at peace returns to the stockpile before the transfer ratio is computed.

<a id="peace-effects-20261006"></a>
## Peace Conferences and Decision/Event Rewards

This update completes two functional closed-loops across Core / GUI query boundaries on master c56f0681. Changes are preserved as a local diff, uncommitted and unpushed.

<a id="peace-effects-20261006-功能与使用"></a>
### Functionality and Usage

Peace conferences record actual land combat HP losses, casualties, and first occupation contributions, distributing budgets according to local vanilla state values and allocation parameters. Players can demand state annexation, puppeting, or liberating eligible countries; states are no longer restricted to those occupied by oneself. Demands reserve score first, refunding upon withdrawal, resolving rounds after all participants submit. Conflicts proceed into subsequent bidding rounds based on loaded vanilla refund ratios and incremental costs, with approved demands still subject to challenge. Claiming territory applies uniformly upon conference conclusion; repeated submissions or withdrawals do not duplicate score deductions or settlements. Human exits, last participant exits, and automatic processing share identical demand / round / settlement interfaces.

The GUI modal displays contribution, budget, costs, bidding status, and unavailability reasons, supporting scrolling demand lists, withdrawal, submission, skipping, and ending participation. CLI `peace` lists active conferences; operated via `peace demand INDEX take|puppet|liberate TAG`, `peace withdraw INDEX`, `peace submit`, `peace skip`, and `peace done`. CLI INDEX is the displayed internal state index; player JSON `player.query` topic `peace` and `peace_demand` / `peace_withdraw` actions use public vanilla state IDs, specifying defeated / recipient via country tags. Legacy `peace take` now queues demands.

Executable binary is `target/iterate/aoww.exe`. Normal GUI: `aoww.exe play --game game-data --country GER --lang simp_chinese`. The generated conference fixture can be launched with `--war none --load target/peace-gui-fixture.aoww`; this is a generated test scenario, not a user save.

Standard decision `modifier` blocks connect to national bonuses within active timer scopes; targeted decisions consume [active instances](#targeted-lifecycle-rule), without inferring from end dates or mission tags. Attack, defense, and breakthrough in `targeted_modifier` take effect against actual opponents; unparsed instances preserve diagnostics, with full bilateral aggregation pending. Supported building level modifications enter factories, airbases, and provincial fort arrays; army equipment delivery is constrained by real stockpiles, preserving traceable named design batches; resource rights route actual mineral supply from the controller to the recipient, shared by subsequent trade, shortages, and production.

Unknown parameters, buildings, equipment types, and modifiers generate country-attributed reward warnings. The GUI continuously displays the latest domestic warning; JSON `player.observe` includes `warnings`, and `player.query` topic `warnings` supports searching and pagination. Purely visual intentional no-ops are preserved.

<a id="peace-effects-20261006-规则依据与关键决策"></a>
### Rule Basis and Key Decisions

Installation data `game-data/launcher-settings.json` is 1.19.3.0. Contribution weights, state base / building slot / population values, total score multipliers, five-round allocation, early distribution for low contribution, contested / uncontested incremental costs, and refunds are read from `common/defines/00_defines.lua`; generic costs are read from `common/peace_conference/cost_modifiers/00_generic_peace.txt`. Errors are raised on missing or invalid required fields without overwriting real data with invented costs.

Effects and scopes are verified against `documentation/effects_documentation.md`, decisions `AST.txt`, `AFG.txt`, `_generic_decisions.txt`, `_exiled_governments_decisions.txt`, and local Effects / Decision modding / Modifiers pages. Permitted external sources [Peace conference](https://hoi4.paradoxwikis.com/Peace_conference) and [Effects](https://hoi4.paradoxwikis.com/Effect) returned 401; local peace documentation covers older rules and cannot verify all 1.19 behaviors.

A 30-day unhandled timeout and retaining original legal ownership while restoring control for unallocated states are explicit engine policies, without claiming vanilla timing or default settlement. Zero contribution fabricates no budget. Resource rights currently use grantor / controller occupation efficiency; whether vanilla uses recipient efficiency cannot be verified. Political power daily costs deduct after gain multipliers under existing models, with full vanilla operation order unverified.

Effective sovereignty demands for the same recipient across different states must be consistent: all liberated, or all puppeted under the same overlord; competition for the same state continues via bidding. Victorious participants cannot be puppeted or liberated by sovereignty demands. This is an explicit constraint of the current single country / overlord model, preventing state iteration order from overwriting sovereignty, not claiming new vanilla rules. Puppeting / independence reuses existing autonomy tier setups, resetting freedom and remainders, and handling legacy faction leadership.

<a id="peace-effects-20261006-存档"></a>
### Saves

v119 persists contribution and first occupation records, capitulation flags, conference participants / rounds / budgets / bids, and resource rights; non-empty states fold into checksums. Old saves initialize new records, with legacy conferences retaining victors, durations, and state scopes without fabricating unrecoverable historical contributions. Active decision timers reuse existing formats, recalculating bonuses on load. Transient reward warnings are not saved and do not fold into checksums.

<a id="peace-effects-20261006-明确未支持范围"></a>
### Explicitly Unsupported Scope

- Peace conferences lack air / naval / bombing / lend-lease and precise equipment IC contributions, offensive victory score bonuses, faction influence and score redistribution, dynamic major recalculation, overlapping war full alliance restoration, full country / conference scope cost scripts, power projection / distance, tiered compliance discounts, government changes, ship and stackable demands, subject score negotiation, and vanilla AI preferences. Real rules load base defines without mod overrides.
- Building support covers currently modeled military / civilian / dockyard / airbase and land / coastal forts; other buildings and non-instantaneous settings explicitly warn unsupported.
- Equipment transfers support army categorized stockpiles and accurate named design batches; anonymous stockpiles cannot select single vanilla models, and planes / ships / trains remain unhooked.
- Targeted exile / legitimacy / economy modifiers and unsupported country modifiers generate warnings; resource rights exclude synthetic refinery output. Not all unknown scripts were expanded.

Implementation details are in [Peace Conferences](country.md#peace-conference) and [Script Rewards](scripting.md#script-effects-completion). This update does not claim full replication of all 1.19 post-war demands or complete game acceptance.

<a id="war-partition"></a>
## Partition of a collapsed country among several enemies

When a country collapses in a war (`World::country_ai`, `crates/core/src/country_ai.rs`) its
remaining land is divided among the enemies it is at war with:

1. Land that is a core of an enemy goes back to that enemy.
2. Otherwise each province goes to the enemy **nearest to it over land**
   (`World::nearest_enemy_by_land`): a breadth-first spread from the ground every
   enemy holds, through the land the collapsed country still holds. Enemies spread
   at the same pace, so armies closing from opposite sides meet in the middle;
   a tie goes to the enemy that took more of the country.
3. Land no enemy can reach (an island) goes to the primary winner, the enemy that
   holds most of the country.

This headless annexation path applies when conferences are disabled. It only changes wars with two or more enemies; with one enemy every province still
goes to it.

<a id="claude-state-events"></a>
## True Regressions of German Annexation State Events

Reading local vanilla focuses and events without changing game implementations: these three paths already execute via scripts in the existing engine; this batch adds regression tests (`crates/core/src/sim/world/state_events_tests.rs`).

<a id="claude-state-events-检查的路径与结论"></a>
### Inspected Paths and Conclusions

| Path | Actual Event Chain | Outcome |
| --- | --- | --- |
| Anschluss | `GER_anschluss` → `germany.28` (Austria) → Accept: `germany.4` (Germany) → `annex_country` | Austria's 6 states (4, 152, 153, 848, 975, 976) transfer entirely to Germany; all land provinces controlled by Germany; Germany gains cores while retaining Austrian cores; Austria ceases to exist; `AUS_annexed` flag set |
| Austria Refuses | `germany.28.b` → `germany.29` (Germany) | No state transfer; Austria survives; Germany choosing option 1 gains wargoal on Austria, option 2 gains none; no immediate war declaration |
| Sudetenland | `GER_demand_sudetenland` → UK `germany.40` → France `germany.41` → Czechoslovakia `germany.46` → Germany `germany.50` | States 69, 972, 74 transfer entirely to Germany; province control, German cores (Czech cores retained), and building counts correct; Czechoslovakia survives, other states untouched; no transfer prior to `germany.50` response |
| Czech Refuses | `germany.46.b` → `germany.49` (Germany) | No transfer; Germany option 1 gains wargoal against Czechoslovakia, option 2 gains none |
| Danzig | `GER_danzig_or_war` → Poland `germany.86` → Accept: `germany.87` (Germany) | States 85 (Danzig) and 807 transfer entirely to Germany; province control and cores correct; German pre-existing claims on states 86, 762 removed by `remove_state_claim`; Poland survives |
| Poland Refuses | `germany.86.b` → `germany.88` (Germany) | No transfer; Germany option 1 gains wargoal on Poland, option 2 gains none |

Each acceptance path verifies: no states outside transferred states change ownership, no other provinces change controller, buildings (civilian, military, naval factories) transfer intact with states, and owner, controller, cores, and checksums match after save reloading.

<a id="claude-state-events-没有发现需要修正的缺陷只有这些边界"></a>
### No Defects Found Requiring Fixes, Only These Boundaries

- Following Sudetenland transfer, German claims added earlier by focuses remain on the states (`state_claims`). Since the states belong to Germany, claims have no effect; whether vanilla automatically removes them lacks comparative data and is left unhandled.
- Danzig and Sudeten historical paths pass through 3-4 events each, answered stepwise assuming player respondents; option weights for AI automated responses were not individually audited (`has_army_size`, `fighting_army_strength_ratio` in `ai_chance` exist or evaluate as known true, see script audit).
- Uncovered: Sudeten non-historical branches (Czech as foreign subject, third-party controller of Sudetenland, Dutch EU, `germany.122`, etc.), Vienna Awards, Protectorates, Austrian civil war, and Italian guarantee of Austrian independence (`BBA_italy_interaction_events.24`).
- Eastern Polish partition following Molotov-Ribbentrop Pact (`germany.14`) has existing regressions and is not repeated.

<a id="governments-in-exile"></a>
## Governments-in-Exile

`crates/core/src/sim/politics/exile.rs` establishes base state for governments-in-exile (v122): host country and legitimacy per exile nation (0..`NCountry.GIE_MAX_LEGITIMACY` = 100).

- **Conditions**: `is_government_in_exile`, `is_exile_host`, `is_hosting_exile = TAG`, `has_legitimacy`. Non-exiled nations have no legitimacy (evaluated as 0). Previously `is_government_in_exile` was fixed false, and `has_legitimacy` was unknown; the latter was evaluated ~100,000 times in 1,100-day audits.
- **Effects** (Country scope only): `become_exiled_in = { target legitimacy }` (defaults to 0 legitimacy if omitted; rejected if targeting self, dead country, or existing exile), `end_exile`, `add_legitimacy` (exiles only, clamped to 0..max).
- **Daily**: `legitimacy_daily` modifiers (positive values multiplied by 1 + `legitimacy_gain_factor`); when all owned states are controlled by self, host, or faction allies, considered liberated, adding `GIE_LIBERATED_NATION_DAILY_LEGITIMACY_CHANGE` (−1.5), automatically reinstating at 0 legitimacy and triggering `on_exile_government_reinstated` (ROOT exile, FROM host); `end_exile` also triggers this on_action.
- **Saves**: v122 adds host and legitimacy; older saves lack exiles, worlds with exiles reject saving to older formats; leaves checksums unaltered when no exiles exist.

**Capitulation Exile** (`check_capitulations`): If a capitulating country has nations still fighting its enemies, it goes into exile rather than being annexed. Hosts must be living, non-exiled, not at war with the capitulator, and not subjects of the capitulator (French mandates fight alongside it). Priority order: Faction leader, faction members, guarantors, co-belligerents; the final tier must be actively fighting the "primary occupier" (enemy holding most core provinces of the capitulator, i.e. primary victor), preventing nations fighting only Italy from hosting France. Within tiers, selects highest war contribution against those enemies, breaking ties by lowest country ID. Non-faction order is an engine choice (unspecified in vanilla files). Civil wars do not exile; if no host is found, standard annexation applies.
- Initial Legitimacy = War contribution percentage against these enemies × `GIE_CAPITULATION_LEGITIMACY_WARSCORE_FACTOR` (0.5) + elapsed fighting weeks × `GIE_CAPITULATION_LEGITIMACY_WARLENGTH_FACTOR` (1.0), clamped 0..100. War start dates are recorded in daily war tables (v123 `war_since`; older saves measure from load date).
- Land transfers to enemy **control** under annexation rules, but legal ownership remains with the capitulator, initiating occupation, resistance, and compliance; country survives in war, capital becomes empty, `has_capitulated` evaluates to true (scripted exiles retaining territory do not qualify).
- Stockpiles, trains, fuel, and convoys retain `GIE_CAPITULATE_MAX_STOCKPILE_TRANSFER` (0.1) × legitimacy / 100 (unretained if legitimacy is below `GIE_CAPITULATE_MIN_LEGIT_FOR_TRANSFER` = 5), transferring remainders to enemies, gaining `GIE_CONVOY_ON_CREATION` (10) convoys; manpower retains `COUNTRY_MANPOWER_CAPITULATED_FREE_POOL_FACTOR` (0.1). Divisions equal to `GIE_ESCAPING_DIVISIONS_AMOUNT_RATIO` (0.1) × legitimacy / 100 (floored, lower IDs first) leave the map, arriving at host capital after `GIE_ESCAPING_DIVISIONS_TRANSFER_DAYS` (30) days (waiting if host loses capital; returning to own capital if exile ends; lost if country dies; v125 `exile_escapes`, unassigned to armies/fronts, named equipment becomes anonymous, templates cannot be deleted), gaining `GIE_ESCAPING_DIVISIONS_XP_BOOST` (0.4, or 4000/10000 XP), retaining equipment needed for manpower × `GIE_ESCAPING_DIVISIONS_EQUIPMENT_RATIO` (0.2, floored per category; deficits reinforced normally from stockpile), eliminating remainders; eliminated and left equipment is captured by enemies; navy lost under annexation rules. Triggers `on_capitulation` (ROOT capitulator, FROM primary victor), bypassing `on_annex` and annexation events; `chronicle` records exile, transfers, and exile conclusions daily.
- Subsequent capitulation checks skip exiles. When hosts fall or become exiles (processed immediately, preventing exiles hosting exiles), next host takes over, retaining `GIE_EXILE_TRANSFER_ON_LEADER_CAPITULATION_MANPOWER_FACTOR` (0.1) manpower; if none remain, exile ends, annexed in next capitulation check.

**During Exile**:
- **Manpower**: Daily manpower from enemy-controlled owned states: state population / 1000 × `GIE_VETERAN_MANPOWER_CORE_GAIN_FACTOR` (core 0.01) or `_NON_CORE_` (0.005). Cumulative cap is `GIE_MANPOWER_TOTAL_MAX_FACTOR` (0.5)% of state population; after exceeding `GIE_MANPOWER_RATO_OF_MAX_START_PENALTY` (0.5) of cap, growth scales down, decreasing by `GIE_MANPOWER_GAIN_PENALTY_MAX` (95%) at cap. Stored in v124 `exile_manpower_gained`. From v165, exile gains enter independent `exile_veteran_manpower` pool; auto-recruitment and player training draw from this pool, not substitutable by retained general manpower.
- **Recruitment**: When legitimacy reaches `GIE_EXILE_TROOP_RECRUITMENT_LEGITIMACY` (25), player training and AI divisions deploy at host capital; deployment blocked if insufficient. New division experience is capped by native army XP thresholds in `GIE_EXILE_TROOPS_DEPLOY_TRAINING_MAX_LEVEL`.
- **Host Equipment Provision**: After reaching recruitment thresholds, AI hosts daily supply deficit equipment from own stockpiles (`exile_equipment_gap`): equipment needed for one AI infantry division when veteran manpower suffices, training queue shortages, and division shortages; host reserves equipment for one domestic division. Manpower draws from exile pools, capping division creation. Exiles recruit via AI (or player train) deploying at host capital, owned by the exile nation, preserving exile division bonuses, warscore legitimacy, and governance restoration. Players as hosts do not auto-supply: in the exile window, buttons on capitulated exile rows change to "Provide Equipment" (`DiplomacyCommand::EquipExile`, leaving no self-reserves; CLI `equip-exile TAG`). Vanilla has hosts recruit exile-flagged host-commanded divisions using exile manpower and host equipment; engine assigns ownership to exile nations with identical equipment sources.
- **Air Force**: At legitimacy `GIE_EXILE_AIR_RECRUITMENT_LEGITIMACY` (50), exiles can deploy, rebase, and fly missions from host-controlled airbases (`is_air_base_of`); AI exiles daily rebase wings from lost bases to largest host airbases. Aircraft use exile stockpiles (vanilla forms "exile wings" under host command using host planes); initial wing experience follows `GIE_EXILE_AIR_START_EXPERIENCE` native thresholds.
- **Leaders**: From exile start, reaching each tier of `GIE_EXILE_ARMY_LEADER_LEGITIMACY_LEVELS` (30, 60, 90) generates an exile general (corps commander, level and 4 attributes at `GIE_EXILE_ARMY_LEADER_START_LEVEL` = 1, names from `common/names` male first/last names, defaulting to ID), granted to player exiles, or host for AI exiles (vanilla tooltip `GIE_PLAYER_CONTROLLED`). Created in-game: stored in v125 `generated_leaders`, following game file characters (`World::character_data`), rebuilt on load; issued tiers stored in `exile_leader_levels`, reset on re-exile. No portraits or traits.
- **Host Factories**: Hosts receive `GIE_HOST_MIC/CIC_FROM_LEGITIMACY_MAX` (5 each) × legitimacy / 100 (floored) military and civilian factories per hosted exile, entering production lines and construction / economic accounting (dockyard cap 0).
- **Combat**: Divisions fighting on core provinces multiply attack and defense by 1 + `GIE_DIVISION_ATTACK/DEFENSE_BONUS_ON_CORE` (0.1 each); when opposing forces contain "occupiers" (warring enemies controlling any core provinces, updated daily before combat), multiplied further by 1 + `GIE_DIVISION_ATTACK/DEFENSE_BONUS_AGAINST_OCCUPIER` (0.1 each). Attack bonuses apply to offense and defense; defense bonuses apply only on defense.
- **War Achievements**: War scores earned by exile units (damage, casualties, captured provinces) add legitimacy per score × `GIE_WARSCORE_GAIN_LEGITIMACY_FACTOR` (1); land combat settles daily.
- **Occupied Zones**: Resistance target adds `RESISTANCE_TARGET_MODIFIER_OCCUPIED_IS_EXILE_MIN..MAX` (2..20 percentage points, linearly interpolated by legitimacy); compliance growth adds `COMPLIANCE_DECAY_PER_EXILE_LEGITIMACY` (−0.015/day at max legitimacy); states of capitulated exiles add +10 "target country has capitulated".

**Management Interface**: Politics panel "Governments-in-Exile" button (vanilla `show_exiles_collaborations_button`) opens vanilla `exiles_window`, listing hosted exiles (or self when exiled): flags, names, legitimacy progress bars, manpower, occupier flags, reward icons highlighted or dimmed by legitimacy (recruitment, air force, three generals; vanilla assets color first 3, gray last 3), and "Reinstate" buttons. Only hosts can reinstate, requiring uncapitulated status (core provinces controlled, capital restored); disabled buttons display reasons (`GIE_REINSTATE_DISABLED_CAPITULATED`). Reinstatement routes via `DiplomacyCommand::ReinstateExile`, matching `end_exile`. CLI: `exiles` lists (including in-transit divisions), `reinstate TAG` reinstates; chronicle logs general issuances, concluding with exile lists and in-transit division counts.

Recruitment validation cannot treat "60 days elapsed post-exile" as guaranteed division increases: veteran accumulation, host reinforcements, and self-recruitment constrain available resources. Zero-day component tests control these resources; 60-day natural economy and division survival are validated in final long-run tests, documented in [Current Status](current-status.md).

Approximations and unmodeled: Human peace conference workflows take priority over exile; retention ratios apply simultaneously across fuel, trains, and convoys; exile troops are divisions owned by exiles (see "Host Equipment Provision"). In October 2026 1,100-day dynamic simulations, Manchukuo exiled in Japan ended with 2 divisions; 730-day historical runs saw land armies mutually exhausted (France 0 divisions, Germany 4 divisions), leaving hosts without equipment to send and exiles at 0 divisions. In 730-day historical chronicles, Romania, Belgium, Netherlands, Yugoslavia, Poland, and Greece exiled to active warring nations upon capitulation.

Verification: Synthetic tests cover effects, triggers, caps, rejections, daily shifts, liberation reinstatement, v122/v123/v124 roundtrips and legacy handling, capitulation exile (host tiers, exclusions, initial legitimacy, stockpiles, manpower, escaping divisions, re-hosting, final annexation, immediate transfers on host exile), exile manpower growth/decay/caps, recruitment thresholds, host factories, resistance/compliance, escape division XP/equipment (with enemy capture), core/occupier combat bonuses, war score legitimacy, reinstatement commands, escape transfer days/landing (with template deletion, save/load), leader generation/command/v125 saves, air base thresholds/AI transfers, AI equipment gaps (reserves, legitimacy/manpower thresholds, player manual supply) and division formation at host capitals, equip-exile commands; GUI tests render management windows and verify buttons/clicks; real data tests verify defines, Norwegian decisions, legitimacy thresholds in decisions, French exile to UK zero-day checks (general manpower cannot fund exile recruitment, host reserves equipment, explicit veteran/equipment provision forms divisions), gated 60-day continuation (escaping troops arrive, world continues, subsequent resource replenishment verifies new divisions), and non-faction UK-guaranteed Poland exiling to London gaining manpower, defines, and Polish-named generals.

<a id="military-attaches"></a>
## Military Attachés

`crates/core/src/sim/world/attache.rs` (v126): Sending attachés to actively warring nations. Vanilla scripts evaluate via `has_attache_from` (~7,500 times in 1,100-day audits, previously unknown), used by generic decisions "Recall Military Attaché" and British Irish decisions.

- **Dispatch**: Diplomatic request `RequestKind::Attache` (Diplomacy panel "Send Military Attaché", CLI `request attache TAG`). Conditions: Both nations alive, recipient at war but not with sender, not previously sent, sender has `NDiplomacy.BASE_SEND_ATTACHE_COST` (100) PP and `BASE_SEND_ATTACHE_CP_COST` (50) CP; deducted on acceptance. Vanilla CP is maintained; engine approximates as one-time deduction.
- **AI Acceptance**: `NAI.DIPLOMACY_ACCEPT_ATTACHE_BASE` (50), adding `_OPINION_PENALTY` (−100) if opinion of sender is below `_OPINION_TRASHHOLD` (20). Uses [Total Diplomatic Opinion](#relations) (v141); if unknown, substitutes scripted modifiers. AI does not proactively dispatch attachés.
- **Effects**: Recipient gains idea `received_attache` (org +2%, planning speed +10%) and opinion modifier `attache_sent` (+15) toward sender, with recipient's enemies gaining `attache_sent_to_enemy` (−20) toward sender; sender gains static modifier `attache_sent` (war support +10%) while attachés are deployed; sender receives `NCountry.ATTACHE_XP_SHARE` (0.15) of army XP earned in combat by recipient daily.
- **Recall**: Effect `recall_attache = TAG`, diplomacy panel "Recall Military Attaché" (`DiplomacyCommand::RecallAttache`, CLI `recall-attache TAG`); auto-recalled daily if recipient reaches peace, nations go to war, or either nation dies. Recalling removes opinion modifiers (enemy modifiers removed only when sender has no other attachés among its enemies), removing `received_attache` when the last attaché departs.
- **Saves**: v126 stores (sender, recipient) lists and requests; older formats reject saving when attachés exist. Checksums exclude attachés when empty.
- **Autonomy (Backend Continuation)**: Following daily cleanup, overlord attachés to subjects decrease autonomy by `NDiplomacy.ATTACHE_TO_SUBJECT_EFFECT` (−0.05/day), and subject attachés to overlords increase autonomy by `ATTACHE_TO_OVERLORD_EFFECT` (+0.05/day); applying strictly to active master-subject relations. Multiplied by global national/tier autonomy gain modifiers, accumulating fractional remainders without adding save fields. Stops upon recall, peace, mutual war, or relation termination. Based on Puppets Wiki and game defines; GUI unextended.
- **Doctrine Mastery** (v136 Backend Continuation): Recipient unit gains are shared with sender's same active doctrine tracks via `NDoctrines.MILITARY_ATTACHE_MASTERY_TRANSFER_FACTOR = 0.1`. Shared only when both survive, recipient is at war, not enemies, and attaché and sender tracks/`active` remain valid, avoiding processing expired relations before daily recall. Sources include land combat, valid training, and abstract border combat; daily units and manpower decay estimates are in [Unit Doctrine Mastery](land.md#unit-doctrine-mastery). Scripted `add_mastery`, received mastery, standard army XP, and initial choices do not fake unit sources; sharing is non-recursive, does not consume recipient gains, and accumulates differences to 1/1000 precision. No GUI or AI strategy changes.
- **Unmodeled**: Air/naval natural mastery sources, mastery banks, HQ commander sharing, full vanilla mastery curves, and AI dispatch desires (`DIPLOMACY_SEND_ATTACHE_*`).

Verification: Synthetic tests cover conditions/costs, triggers, XP sharing, script/command/peace recalls, and v126 roundtrips; real data tests verify defines, static modifiers, opinion modifiers, war support, decision triggers, and low-opinion rejections.

2026-10-07 backend batch passed: daily autonomy accumulation, v133 fractional remainder serialization, recall/relation termination stops, and masterless invariance; vanilla autonomy defines and attaché/save tests passed. Records and scope are in Current Status.

<a id="lend-lease"></a>
## Lend-Lease

`crates/sim-economy/src/lend_lease.rs` (v129, v131) and `crates/sim-economy/src/lend_lease_ai.rs`: Nations periodically or once send equipment or fuel to actively warring nations.

- **Conditions**: Both nations alive and not enemies (`DIPLOMACY_LEND_LEASE_REASON_ENEMY`), recipient at war (`_REASON_TARGET_AT_WAR`), governed by game rule `allow_lend_lease` (`common/game_rules`, default LIMITED):
  - FREE: unconstrained by world tension; BLOCKED: strictly disallowed; SAME_IDEOLOGY: ruling ideology must match; SAME_FACTION: faction members only (last three ignore tension per rules).
  - LIMITED: world tension must meet sender's `lend_lease_tension` (Civilian Economy 50%). When sender is recipient's overlord, threshold adds recipient autonomy tier `lend_lease_tension_with_overlord` (Colony −0.3). Sender at war ignores tension (engine rule interpretation).
  - Leases disallowed after rule changes terminate daily; tension drops do not abort active leases.
- **Game Rules**: Loads all rules, options, and defaults (`crates/core/src/game_rules.rs`). Configured via `CountryCommand::SetGameRule` (CLI `rule NAME OPTION`, `rules`); selecting default clears. `has_game_rule` evaluates configuration; national AI behavior rules remain false (see [Scripting](scripting.md#game-rules)).
- **Contents**: Each entry represents an equipment category (9 army slots plus fighters, CAS, strat bombers, transports; trains excluded) or fuel; v160 adds real Guided / Ballistic / Nuclear missile models, see Missile Lend-Lease. Configurable as:
  - Fixed quantity per cycle, fixed quantity per day, or one-time delivery;
  - Production share (per-mille, CLI `KIND=N%`): sender production since last delivery multiplied by ratio, recalculated after delivery. Fuel is quantity-only.
  - Daily production share (`KIND=N%,daily`) tracks daily production, clearing after delivery; independent of cycle production. Fractional remainders accumulate to 1/1000th of an item; producing 1 item over 2 days at 50% sends 1 item on day 2.
  - Same kind, named model, frequency, and form merge; resending replaces active entries without altering next delivery dates.
- **Delivery**: First delivery on start day, recurring every `NProduction.LEND_LEASE_DELIVERY_TOTAL_DAYS` (30) days; daily entries deliver daily. Single contracts mix daily, cycle, and one-time entries without duplicate shipments on same-day settlements. Draws available quantities from sender (aircraft from unassigned reserves, fuel from stockpile), leaving sender upon dispatch (named model batches transfer):
  - Arrives same day if capitals share land connections.
  - Otherwise routes via convoy lanes from recipient to sender, utilizing sender free convoys (deducting troops, naval supply, other leases, maritime trade). Required convoys = Σ count × archetype `lend_lease_cost` × `EQUIPMENT_LEND_LEASE_WEIGHT_FACTOR` (0.01), rounded up; tanks use medium chassis (12), fighters/CAS use small airframe (8), bombers/transports use large airframe. Insufficient convoys proportionally scale down entries; shipments halt without sea routes. Fuel consumes no convoy capacity (engine estimate).
  - Convoys travel at `convoy_1` speed (12 knots), taking ⌈route distance ÷ daily voyage⌉ days; occupying convoys en route, vulnerable to convoy raiding alongside trade, supply, and invasion fleets. Sunk proportions inflict matching losses on cargo and named batches, with surviving named counts capped by category totals. If recipient dies or goes to war with sender prior to arrival, cargo is lost (engine simplification).
- **War Score**: Delivered IC (engine `ic_cost`) × `WAR_SCORE_LEND_LEASE_GIVEN_IC_FACTOR` (0.003) plus fuel per 100 × `_GIVEN_FUEL_FACTOR` (0.003) adds to sender contribution against common enemies (split evenly); recipient contribution against enemies deducts `_RECEIVED_IC_FACTOR` / `_RECEIVED_FUEL_FACTOR` (0.002), floored at 0. Senders not at war gain no score.
- **Autonomy**: Subject leasing to overlord gains `NDiplomacy.LL_TO_OVERLORD_AUTONOMY_DAILY_BASE` (0) × delivery cycle days + `_FACTOR` (0.05) × delivered IC autonomy points on arrival; overlord leasing to subject gives `LL_TO_PUPPET_…` (0, −0.01). "Tech tier at least equal" unchecked (engine estimate).
- **Termination**: "Cancel Lend-Lease" command, completion of one-time items, or rule disallowance (peace, war, death, rule change). In-transit convoys still arrive.
- **AI** (Independent routine, leaves existing AI decisions untouched; evaluated every 30 days):
  - Desire: Matching ruling ideology without wargoals +`NAI.PROPOSE_LEND_LEASE_AIDESIRE_SAME_IDEOLOGY` (40), target in civil war +`_CIVIL_WAR` (25); co-belligerent +50, same faction +50 (engine estimate); plus `send_lend_lease_desire` from AI strategies (`common/ai_strategy`). No leases sent if recipient enemies include own faction members, overlord, or subjects. Leases require desire ≥ 40 (same ideology suffices, engine estimate).
  - Propose (2026-12-18): an unasked offer goes only to a country short of that equipment (stockpile below what its divisions and training need), and no more than it lacks. A sender's monthly total per kind is `LENDLEASE_FRACTION_OF_STOCKPILE` (0.25) of its surplus (stockpile minus its own troops and training needs), split among its receivers in proportion to their shortages; what one sender promises is taken off the shortage for those after it. Below `MINIMUM_MONTHLY_LEND_LEASE_EQUIPMENT` (10) in all, a lease gets nothing. The AI adds no production-share line (`LENDLEASE_FRACTION_OF_PRODUCTION` is not modelled: it cannot be held to the shortage). At most one new recipient per month; existing leases reset monthly, and one with nothing to send is canceled after `DIPLOMACY_LEND_LEASE_MONTHS_TO_CANCEL` (1) month. A government in exile reviews what it sends but offers nothing new. Before this rule every receiver got 25% of the whole surplus plus 50% of production, needed or not, and rifles piled up in countries with no army.
  - <a id="lend-lease-fuel"></a>Fuel (engine rule, 2026-12-19): the AI used to send only army equipment, so an ally without oil kept its planes on the ground beside a partner with a full store. The same monthly offer now carries fuel. A receiver lacks what its store is below its [reserve](economy-supply.md#fuel-oil) (half of its base capacity); a sender gives at most `LENDLEASE_FRACTION_OF_STOCKPILE` (0.25) of what it holds above its own reserve, shared among its receivers like equipment. Less than 1,000 a month is not sent. A receiver with neither a land connection nor a port gets no delivery, as with equipment.
  - Request: Diplomatic request `RequestKind::LendLease` (Diplomacy panel "Request Lend-Lease"). When requested, AI accepts if desire is met and it holds requested equipment shortages (stockpile minus need < `MINIMUM_EQUIPMENT_TO_ASK_LEND_LEASE` −100), sending those items only. AI at war with shortages requests from players if player would agree (same desire calculation); player acceptance dispatches at panel ratios. Requests do not repeat within 30 days.
  - AI accepts all incoming leases; AI leasing to players starts immediately.
  - Unmodeled: The original's fuel lease limits (`MINIMUM_FUEL_DAYS_*` requires unavailable max daily consumption; the reserve above stands in for them), convoy deficit penalties, exile bonuses toward players, strategy `abort`.
- **Triggers**: `is_lend_leasing = TAG` (Spanish events), `has_game_rule` (above).
- **Operations**: Diplomacy panel "Lend-Lease Equipment (Stockpile Ratio)" sets 25% of available stockpile for each army equipment type as cycle amount via `NAI.LENDLEASE_FRACTION_OF_STOCKPILE` (0.25); button dims when tension is insufficient; displays "Cancel Lend-Lease" when active; "Request Lend-Lease". CLI `lend-lease TAG KIND=N[%][,once|,daily|,monthly]…` (`KIND` can be `fuel`), `lend-lease-cancel TAG`, `lend-leases`. Daily options are CLI-accessible; GUI and AI retain cycle settings.
- **Saves**: v129 stores lease lists (parties, entries, start/next delivery days, cumulative delivered). v131 adds production share, fuel entries, production since last delivery, convoys en route (cargo, named models, transports, arrival, route), modified game rules, and lease requests. Older formats reject when containing these; checksums exclude when empty.
- **Daily Saves (v134)**: Persists frequency, fractional ratios, independent daily production, last shipment date, and convoy autonomy base days (daily 1, cycle uses defined value). Older saves maintain cycle / one-time semantics without guessing daily entries; saves reject older versions if daily state or in-transit daily cargo exists. Reloads maintain same-day deduplication.
- **Combat Experience (v136)**: Records donor source upon actual arrival, with accepted quantities past sea loss and stockpile caps entering ledger; market purchases and fuel excluded, contract cancellation does not wipe delivered sources. Land combat records actual participating equipment hourly, scaled by active manpower; donors gain participating item-hours / 24 × `NMilitary.LEND_LEASE_FIELD_EXPERIENCE_SCALE` (0.0005) × source share daily, modified by army XP modifiers. Border engagements with filled width and garrisons record one day's participation using pre-attrition snapshots; divisions on standard frontlines do not enter abstract border combat, preventing double counting. Unassigned, non-combat, exercising, and idle reserves gain no combat XP. Air wing sharing is in [Air](air.md#transport-interception). Experience below 0.01 accumulates in millionths; v136 persists fractions and source shares; legacy saves omit donors, rejecting v135 and older when sources exist.
- **Source and Formula Approximations**: Anonymous and named equipment record sources in recipient / equipment category mixed pools, not treating manufacturing countries as donors. Domestic / captured additions dilute shares, with losses decreasing shares proportionally; new equipment does not restore historical shares after depletion. Division / aircraft equipment cannot identify individual item donors, nor propagate original sources through re-transfers; shares are estimates rather than individual item histories. Item-hours to experience formula is an engine estimate of vanilla definitions, lacking binary verification; transport aircraft XP, full mission XP, and daily vanilla XP ceilings remain pending refinement.
- **Named Models and Backorders (v139)**: Core / player JSON can select actual design IDs; 0 / omitted represents any model in category. Explicit models reserve first, other models cannot fill deficits, and aviation draws only undeployed reserves. Production ratios for specified models count only that model's actual production; same-day multiple air lines register named output before anonymous batches to prevent total adjustments from swallowing models. Cycle / daily due amounts enter `pending`, retaining whole items when stockpile, convoys, or routes are deficient, retrying daily without duplicate increments; one-time entries remove only when dispatched fully. Dispatched cargo fulfills delivery, without re-queuing subsequent sea losses as backorders. Resetting contracts replaces unfulfilled commitments and resets fractions; replacement policy and daily settlements are engine semantics lacking binary verification.
- **Physical Batches (v139)**: Land/sea transport, sea losses, saves, and stockpile caps retain physical named aircraft batches; re-transfers retain manufacturer design IDs. Sea losses calculate surviving totals by category before allocating whole items across named and anonymous batches proportionally via largest remainder, breaking ties by stable model order; all-named cargo does not turn anonymous due to per-batch floor operations. This is a deterministic engine rounding rule without binary verification. Model identity and combat donor sources are separate ledgers; the latter follows mixed share estimates without per-item tracking. Cargo exceeding accepted quantities yields no donor XP or war score. New model output, backorders / one-time expiration flags, and in-transit air batches reject down-writing to v138; legacy reads default to unexpired / no backorders. Full serialization verifies models, categories, ordered unique references, and batches not exceeding cargo.
- **Unmodeled / Approximations**: Faction influence, per-item donor / re-transfer sources, exact XP formulas, and daily ceilings; daily settlements lack binary parity against vanilla hourly mechanics.

v139 lease filtering passed 42 items, covering dual-model production / specified shares, vanilla named army and shared category budgets, one-time backorder persistence, mixed and all-named aviation sea losses / re-transfers, intake ceilings, bad batch rejection, and donor XP. Legacy format regressions use explicit legacy fixtures; active worlds retain new identities, rejecting unsupported down-versions; results are in Current Status.

Verification: Synthetic tests cover conditions/tension, rule options, `has_game_rule`, entry merging, periodic deliveries, one-time entries, aircraft, fuel, production ratios, fuel war scores, autonomy, AI desire/proposals/allied-enemy exclusions/requests, truces/cancellations, and v129/v131 roundtrips; real data tests verify defines, rule defaults, AI strategies, colonial `lend_lease_tension_with_overlord`, US Civilian Economy tension caps, diplomacy panel ratios, transatlantic convoy shortages halving capacity, convoy reservations, and 20% sunk convoy cargo losses.

2026-10-07 daily batch covered mixed frequencies, same-day deduplication, 50% cross-day fractions, production ledgers, fuel, truces, 1-day autonomy bases, ledger cleanup on daily entry removal, v134 roundtrip / fixed hashes and down-write rejection, and vanilla data transatlantic convoy reservations, post-save cancellations, and arrivals. Cycle ratios and legacy regressions were executed; full scope is in Current Status.

<a id="border-wars"></a>
## Border Wars

`crates/core/src/sim/land/border_war.rs` (v132): Undeclared combat between two states (vanilla `start_border_war` 24 instances, e.g. Soviet-Japanese border conflicts, Greece vs Turkey).

- **Start**: `start_border_war = { change_state_after_war combat_width minimum_duration_in_days attacker = { state num_provinces on_win on_lose on_cancel modifier dig_in_factor terrain_factor leader_score } defender = { … } }`. Owners of the two states are the combatants. Atomically rejected if states are missing, identical owner, either party dead, either state in active border war, or explicit values are unknown / non-finite / out-of-bounds. State IDs, province counts, width, and days must be integers; province count must be positive (default 1), terrain and dig-in factors may be 0, non-negative. `combat_width` defaults to 80 (official documentation example) if omitted or 0. v139 freezes `battle_provinces` per side at start, taking `num_provinces` land provinces (or all if insufficient); selecting by land graph distance to opposing state, breaking ties by province ID, saved as sorted lists. Official docs specify province counts without selection algorithms; selection is a deterministic estimate, allowing non-adjacent states if scripted, not claiming identical battlefields to vanilla.
- **Leaders** (v136): `leader_score` evaluates `base` / `factor` in character scope, applying `add` / `factor` for each valid `modifier`. Vanilla `documentation/effects_documentation.md` specifies it as leader selection score; `common/decisions/PRC.txt` uses `skill > 2` / `skill > 3`, Slovak decisions use character flags. Unknown conditions apply no multipliers. Candidates are recruited corps commanders of that nation, excluding field marshals, assigned army / army group generals, and generals in other border wars. Selected by highest positive score, breaking ties by character ID; defaults to `base = 1` if scores omitted. This deterministic selection and exclusion logic is an engine approximation, unverified against vanilla probabilities. When characters lose recruitment / corps status or are reassigned to standard armies, border wars release their command; upon conclusion, reservations are cleared without creating or modifying player armies.
- **Combat**: In v139, new wars draw only valid garrisons in frozen battlefields controlled by the nation, unreserved on standard fronts, and not at sea. Sorted by actual combat power, breaking ties by division ID, filling up to combat width; the final division exceeding width applies vanilla over-width defines. Standard front exclusions and strongest-first entry remain engine estimates. Division base power = (soft attack + hard attack + breakthrough) × attack multiplier + defense × defense multiplier, multiplied by strength ratio × (½ + ½ organization), with side multiplied by (1 + `modifier`); this power aggregation and balance formula is not the verified vanilla damage formula. Real templates / equipment, unit XP, and leader attack/defense skills enter calculations; standard army command bonuses do not stack.
  - Leader attack and defense grant +2.5% per point from `00_attack_skills.txt` / `00_defense_skills.txt`, including leveled skills. Attack uses real-time planning; technologies and national army attack/defense multipliers apply via land combat entries. Terrain uses vanilla terrain multipliers from attacker to nearest defender battlefield province, division terrain modifiers, and leader terrain traits; defender uses terrain defense modifiers of its position and entrenchment of **actual participating divisions**. `terrain_factor` and `dig_in_factor` multiply respective bonuses/penalties, where 0 removes modifiers leaving neutral base power, matching zero-factor usage in PRC scripts. Multi-province pairing remains an estimate.
  - `border_war_traits.rs` loads land / corps traits from `common/unit_leader`, parsing general and corps modifiers, nested terrain attack/defense, infantry/armor/cavalry/motorized/mechanized/artillery and sub-unit attack/defense, terrain penalty reduction, recon, planning, supply, and dig-in modifiers. Adding or removing traits alters combat live. Field-marshal-only modifiers do not apply to selected corps commanders; unconsumed keys remain in catalog `unsupported`. Sub-unit modifiers for mixed divisions aggregate by frontline battalion ratios; exact vanilla mixed division rules remain unverified.
  - Planning skill grants +5% speed and +2% cap per point per `00_planning_skills.txt`, stacking national and leader traits. When both sides have troops, divisions filling width undergo one `PLANNING_DECAY`; against empty opponents, static participating divisions prepare at `PLANNING_GAIN`. Central systems freeze participating IDs prior to combat; even if the war ends that day, normal `division_upkeep` skips secondary planning updates for these divisions; standard entrenchment growth runs once, including leader max/speed traits. Treating border assignments as planning orders is an engine estimate.
  - Logistics skill reduces consumption by −2.5% per point per `00_logistics_skills.txt`. Hooks multiply selected skill/trait factors into **actual supply demand** for battlefield divisions, routing through standard supply ratio and deficit logic; combat consumes division `supply_lack` and four vanilla attacker/defender supply-lack defines. Combining extra leader demand factors with template/national factors lacks verified vanilla aggregation order.
  - Border tactics use vanilla catalog / `land_tactics_runtime`, taking leader skills, active traits, templates, recon, armor ratio, artillery ratio, reserve/frontage, and national unlocks. Unknown conditions exclude candidates. Re-selects every 12 hours, counter-tactics and phases follow vanilla; retains 12-hour clocks when no candidates qualify, sampling active modifiers at intervals. Runs 24 hourly points daily using pre-attrition data, feeding daily average width and damage / org-damage into power and losses. Hourly engagements, movement speeds, and unmodeled river / fort modifiers remain incomplete; daily averages do not provide hourly consistency proof.
  - Both sides must have participating divisions to grant leaders `ARMY_LEADER_XP_GAIN_PER_UNIT_IN_COMBAT × LEADER_EXPERIENCE_SCALE × 24` XP per division filling width, and grant divisions `UNIT_EXPERIENCE_PER_COMBAT_HOUR` daily XP. Empty states, cancellations, and mere assignments grant no XP; represented by daily 24-hour summaries without hourly resolution.
  - Participating divisions connect to unit doctrine mastery and lend-lease donor XP. Lend-lease evaluates pre-attrition items × 24 hours, allocated across national / category source pools; opponents without troops, stockpiles, and standard front divisions omit secondary summary days; formulas follow [Lend-Lease](#lend-lease).
  - When both sides have troops, balance of power shifts daily by 0.1 × (attacker power − defender power) ÷ total power (engine estimate: 2:1 advantage wins in ~1 month).
  - Divisions on the losing side lose `NMilitary.BORDER_WAR_ATTRITION_FACTOR` (0.1) × balance organization daily, with strength losses at one-tenth of that (engine estimate).
- **Victory and Defeat**: Reaching `minimum_duration_in_days` with balance at `BORDER_WAR_VICTORY` (0.8) awards victory. When one side has no troops for `BORDER_WAR_WIN_DAYS_AGAINST_EMPTY_OPPONENTS` (14) consecutive days while the opponent does, the side with troops wins.
  - Empty status evaluates whether divisions fill width; divisions with `modifier = -1` (zero combat power) still participate and are not treated as empty states. Zero combat power on both sides freezes balance without division by zero, settling XP and planning from actual sources.
  - Victors trigger `on_win`, losers trigger `on_lose`, delivered next day with FROM as opponent.
  - Unless `change_state_after_war = no`, victor acquires the loser's state.
- **Scripted Termination**:
  - `cancel_border_war = { attacker defender dont_fire_events }` triggers `on_cancel` for both (suppressed if `dont_fire_events = yes`).
  - `finalize_border_war = { attacker defender attacker_win | defender_win | cancel }`.
  - When scripts specify the same state twice, it refers to the border war in that state.
  - State ownership changes, nation death, or formal war declaration cancels wars daily without events.
- **Adjustments**: `set_border_war_data = { attacker defender attacker_modifier defender_modifier combat_width }`.
- **Triggers**: `has_border_war` (country or state), `has_border_war_with = TAG` (country or state), `has_border_war_between = { attacker defender }`. States can be numbers or variables. `is_border_war` in character scope returns currently assigned border war generals; combatant scope unmodeled.
- **Limitations**: Lacks UI and AI assignment scheduling. Exact province selection, leader probabilities / exclusions, mixed modifier aggregation, balance / attrition curves, and hourly combat lack vanilla binary comparisons; wounded re-entry, complete traits/abilities, and combat modifiers remain incomplete.
- **Saves**: v132 saves border wars (states, countries, events, modifiers, empty days, balance, start day, min days, width, state transfer); v136 adds assigned character IDs per side, loading older formats without leaders without re-selection. Saves containing assigned leaders reject down-writing to v135 and older; formats without leaders retain v132-135 formats. Loading v136 verifies character existence, corps status, country, and duplicate assignments. Checksums fold in assigned leaders only when non-empty.
  - v139 adds frozen province lists per side, and tactics state/phase/12-hour clocks per war. Loading v138 and older maintains empty battlefields / no tactics, using whole-state aggregation without fabricating battlefields. Saves containing battlefields/tactics reject older formats. Deserialization validates province sorting, uniqueness, state ownership, land status, counts, unique opposing states, characters, tactics IDs, phases, countries, dates, and clocks. Active tactical data folds into checksums; empty states leave hashes unchanged.

Verification: Synthetic tests cover script starts, triggers, uniqueness, adjustments, 14-day empty losses with state transfers, strong sides winning on balance at min days (no transfer) with loser attrition, cancellation/adjudication (same state specified twice), formal war cancellations, and v132 roundtrips; real data tests verify defines, starting and canceling Soviet-Japanese clashes with vanilla states and events, confirming `on_cancel` fires for both.

`land_border_*` tests cover leader skills/flags, unknown conditions, army reservations/exclusions, skill impacts on power/balance, XP requirements, lend-lease donor returns, empty/frontline exclusions, character invalidation, v136 roundtrips/legacy rejects/bad character rejection, and German leader selection from real data.

`border_*` tests verify frozen provinces restricting combat/returns, zero factors on balance/attrition, supply demand with single upkeep, traits affecting attack/defense/entrenchment caps, tactics unlocks/Unknown/width/attrition, troops with zero combat power, national multipliers with supply deficits, v139 roundtrip byte parity, legacy defaults/rejections, corrupt state rejections, atomic effect failures, and step_day 1/8 thread checksums. Border filtering passed 28 items, scope in Current Status.

<a id="relations"></a>
## Diplomatic Relations and Opinion

`crates/core/src/sim/relations.rs` (v141) and `crates/core/src/sim/opinion_modifiers.rs`: Total opinion `diplomatic_opinion_milli` comprises the following components, bounded by `NDiplomacy.MIN/MAX_OPINION_VALUE` (±100). `has_opinion` trigger and CLI `opinion TAG` use this total.

- **Scripted Modifiers**: `add_opinion_modifier`, etc.
- **Built-in Relations**: Government form / ideology, war, faction, military access, non-aggression, subject/overlord, guarantees, embargoes, military attachés (v137).
- **Territory**: Target holding our core states `holds_our_cores` (−30), target holding our claimed states `holds_our_claims` (−15); self holding target claimed states `claims_on_us` (−10). Read from vanilla defines. Evaluated once per country pair (regardless of state count) based on legal owner (engine estimate).
- **World Tension**: Democratic nations reduce opinion of a nation generating tension by `OPINION_FOR_DEMO_FROM_WT_GENERATION` (2) per 1% world tension generated.
- **Lend-Lease Memory**: Recipients remember delivered IC value, capped at `MAX_REMEMBERED_LEASED_IC` (1000). Opinion bonus = `MAX_OPINION_FOR_LEASED_IC` (30) × remembered IC ÷ 1000. Decays by `MONTHLY_LEASED_IC_DECAY` (35) every 30 days.
- **Improve Relations**: `DiplomacyCommand::ImproveRelations` (CLI `improve-relations TAG on|off`).
  - Costs `BASE_IMPROVE_RELATION_COST` (10) PP to start; subsequently costing `BASE_IMPROVE_RELATION_SAME/DIFFERENT_IDEOLOGY_GROUP_MAINTAIN_COST` (same ideology 0.2, different 0.4) daily, multiplied by (1 + `improve_relations_maintain_cost_factor`). Halts automatically when unaffordable. Halts upon mutual war or nation death; cannot start during war.
  - Every 30 days, target opinion increases by (3 + `opinion_gain_monthly`, same ideology adds `_same_ideology`) × (1 + `opinion_gain_monthly_factor`, same ideology adds `_same_ideology_factor`), capped at `max_trust` (100) from `improve_relation`.
  - Base monthly increment of 3 is not in vanilla files, mirroring monthly decay 3 for symmetry (engine estimate).
  - After stopping, accumulated opinion decays at `decay` (3 per month).
- **Indeterminate Values**: Government participation modifier thresholds for Fascism / Communism are unconfirmed, evaluating only when bounds yield certain outcomes; remaining Unknown otherwise, not defaulting to 0.
- **Unmodeled**: Volunteer opinion (engine lacks volunteers), faction expulsion negative opinion (lacks expulsion action), trade opinion and trade influence, AI proactive relation improvement, diplomacy GUI buttons.

**Acceptance Decisions Using Opinion**:
- **Market Sellers**: Vanilla `EQUIPMENT_PURCHASE_ACCEPTANCE_*` adds opinion × `EQUIPMENT_PURCHASE_ACCEPTANCE_OPINION` (1.1). Accepts when total score > 0 (threshold is engine estimate).
- **Military Attachés**: Deducts 100 if opinion of sender is below 20 (see [Military Attachés](#military-attaches)).
- **Production Licenses (AI Licensors)**: Answers player requests daily from previous days, excluding script requests.
  - Partial score components: 0.4 × opinion, directed relation modifiers, same faction +20; seller being direct subject of buyer adds 1000, buyer being direct subject of seller adds 15. Only specified model requests deduct tech base 10 and year coefficient 2 × leading years; generic access requests omit tech deductions. Four integer defines retain native integer types with truncation toward zero. Subject Direction, Sources, and Restrictions. Adds Seller Acceptance Modifier for Buyer Ruling Group: constants retain 5 decimal digits raw, dividing by 100,000 and truncating by 5 toward zero; dynamic variables and unrepresented sources remain Unknown, with native sources / caches incomplete.
  - Currently accepts when partial f64 score > 0, not reflecting vanilla integer score `>= DIPLOMATIC_ACTION_GOOD_BAD_RATIO_THRESHOLD` (native 1). Full candidates, opinion quantization, and other reason/strategy inputs remain unhooked; invalid requests are rejected.
- When opinion is unknown, scripted modifier portions substitute.

**Saves**: v141 persists improve relations, accumulated opinion, and lend-lease memory; older formats reject when containing any of these; empty states leave checksums unchanged.

Historical verification scope (tests passed in v140-v141, see [Current Status](current-status.md); current v143 and full vanilla parity pending):
- Synthetic Tests:
  - Improve relations costs, daily maintenance, monthly gains, modifiers, caps, post-stop decay, affordability halts, and war halts.
  - Lend-lease memory conversion, caps, and decay.
  - Territory and world tension.
  - Market, attaché, and license opinion terms.
  - v141 roundtrips and legacy down-write rejections.
- Real Data Tests: Verifies defines and `improve_relation` definitions.

<a id="opinion-arithmetic"></a>
### Numeric Rules for Opinion Modifiers (aoww-diplomacy)

Each opinion modifier is saved in "raw units", where 1 opinion point equals 100,000 raw units, ensuring monthly decimal decay is not lost to rounding. Template initial values clamp within template bounds, falling back to trust bounds if custom bounds are omitted; unsupported if exceeding signed 16 bits or bounds are inverted. Decays once on the first of each calendar month: values move toward 0 by `decay`, without crossing 0, then clamp to bounds, reporting errors if exceeding 64-bit limits. Summing into total opinion truncates each modifier to integer points before addition. These three rules reside in `crates/diplomacy/src/opinion.rs` and are independently testable; state, persistence, and queries remain in Core.

<a id="technology-sharing"></a>
## Technology Sharing: Members, Effects, and Research Bonuses

`crates/core/src/sim/politics/tech_sharing.rs` integrates static loaders into World, scripts, research, and saves (v121).

### Vanilla Basis

- Groups, per-country base values, `categories`, `available`: `common/technology_sharing/*.txt` (11 files, 90 groups). Groups with expression base values (`PerCountryBonus::Unresolved`) do not share and do not guess values.
- Starting members: History file `add_to_tech_sharing_group`, branching on `if = { limit = { has_dlc … } }` per installed DLCs (matching `initial_history_value`). Britain, Canada, New Zealand, South Africa, Malaya, and Pakistan reside within Together for Victory branches; this pack is part of the base data (named in `builtin_dlc.txt`), so eight Commonwealth nations enter the group at start (including unformed Malaya and Pakistan; dead nations do not share).
- Effects / Triggers: `add_to_tech_sharing_group`, `remove_from_tech_sharing_group`, `modify_tech_sharing_bonus = { id bonus }` (display key `EFFECT_MODIFY_COUNTRY_TECH_SHARING_BONUS`, which shows the bonus change and the group name; adds/subtracts the country's share within the group), `is_in_tech_sharing_group`. Country scope only; undefined groups, non-country scopes, or extraneous fields leave state untouched and log unsupported effects. Vanilla `GER_scripted_effects.txt` using idea name `GER_mitteleuropa_customs_union_member` as a group is an example.
- Ceiling `NTechnology.MAX_TECH_SHARING_BONUS = 0.5`; modifiers `research_sharing_per_country_bonus`, `research_sharing_per_country_bonus_factor` (ideas/doctrines); subject tier modifier same factor (puppet −0.5).
- Wiki: Each other living member that has researched the tech provides a bonus share, capped at 50%, locked when research begins.

### Formulas and Engine Approximations

Bonus = min(ceiling, Σ groups [other living researched members × (base value + country group adjustment + modifier additions) × (1 + modifier factor + subject tier factor)]), counting only groups covering the technology (`categories` matching tech category or folder, empty = all) and where `available` holds for the country.

- Approximations: `available` evaluates only for the recipient; non-evaluable triggers in engine (unknown triggers) count as false. A country in multiple groups calculates across groups, bounded by ceiling. Per-group shares are non-negative.
- Bonuses are factored into duration and locked when research begins, summing with limited bonuses: days ÷ (1 + limited + sharing); subsequent member shifts affect only research started thereafter. Research durations match legacy versions identically when sharing and limited bonuses are absent.
- GUI tech tree tooltips and CLI previews reuse `preview_research_bonus_desc` / `preview_research_days`, displaying merged percentages. No player commands: vanilla joins groups via script only.

### Saves

v121 adds per-country group sets and adjustments (`state_tech_sharing`). Load validates group existence and finite non-zero adjustments. Saves v120 and earlier initialize with historical starting members: legacy engines do not execute these effects, avoiding discrepancies; saving worlds with scripted mutations to legacy formats is rejected. Empty members and adjustments leave checksums unchanged.

### Verification

Synthetic tests cover loader → starting members, effects/triggers, shares/categories/availability/unresolved bases, modifiers and subject factors, ceilings, start locking, limited additions, v121 roundtrips, and v120 migration/rejections. Real data tests (`AOWW_REQUIRE_DATA=1`) verify ceiling 0.5, puppet −0.5, Commonwealth base 0.1, starting 8 Commonwealth members (Together for Victory integrated DLC), script IDs, and Canada gaining capped bonuses across 39 UK-known technologies. Long-term simulations and final acceptance remain pending.

<a id="technology-sharing-static"></a>
## Technology Sharing Static Data Core

<a id="technology-sharing-static-靜態接口"></a>
### Static Interface

- `technology_sharing::load(game_dir) -> Result<SharingCatalog, LoadError>` reads prepared `common/technology_sharing/*.txt`. Filenames sorted, entries in declaration order; subsequent definitions with identical exact IDs completely replace earlier ones, logging source pairings without field merging. ID casing preserved; catalog provides stable sorting via BTreeMap.
- `parse_source(file, text)` is pure parsing without reading files or evaluating conditions. Groups preserve localization keys, pictures, original category lists, and per-country base values. Missing `available` and empty `available` are represented distinctly.
- `RawBlock/RawValue` preserves AST keys, operators, order, casing, and scalar/quoted/block/tagged differences; without constant replacement, translation, or category normalization. Lexer-discarded comments/whitespace are excluded from AST. Does not claim verbatim reproduction of original files.
- Groups and full ASTs retain unconsumed fields; `UnsupportedField` and `UnsupportedRootItem` denote source/group/key. Arbitrary `available` triggers are retained without claiming execution support.
- Non-numeric base values persist as `PerCountryBonus::Unresolved` with diagnostics, never defaulting to zero. Numeric values verify finite status without clamping against unconfirmed gameplay rules. Rejects missing IDs, missing bases, schema shape/operator errors, duplicate known fields, non-finite numbers, and parser warnings; nonexistent or unreadable directories/files also reject. Unknown fields do not discard entire groups.

<a id="technology-sharing-static-dlc-與覆蓋界線"></a>
### DLC and Override Boundaries

DLC content is part of the base data (`builtin_dlc.txt` only names the packages for `has_dlc`). This loader does not evaluate `has_dlc` in available triggers. It reuses sorted file loading from the mounted data directory, including `00` base and the merged DLC files; whole ID replacement is the loader's explicit contract, not claiming verification of all vanilla binary loader override rules.

<a id="technology-sharing-static-只讀原始資料盤點"></a>
### Read-Only Raw Data Audit

Local data resides in `game-data/common/technology_sharing`, uncopied to version control, without symlinks. Scanning declarations yielded **11 files, 90 ID declarations, and 0 duplicate IDs**; this is a data audit, not Rust loader test results.

Independent enumeration confirmed: **11 .txt files, 90 declarations, 90 unique IDs**. Declarations per file in table order are **49, 10, 5, 5, 1, 4, 6, 6, 2, 1, 1**, totaling 90. Figures reflect the local snapshot, not hardcoding 11/90 for other installs.

Real data tests list files via read_dir, parse original files with pdx parser, build declarations / unique IDs / sorted last-definition source lists, and compare loader sources, groups, metadata, categories, AST, and override diagnostics; expectations no longer derive from loader.sources. Includes empty file / group override fixtures (3 files, 3 declarations, 2 unique IDs) and 11-file fixture comparisons. Override expectations derive from sorted whole-group replacement contracts and synthetic fixtures, not verified vanilla binary rules.

P2 review indicated cross-file override diagnostics dropped intermediate declarations: when file A, then B/C share an ID, old appends merged only final C, recording C over B and C over A. Fixed by storing private declaration sequences in catalog; `parse_source` and cross-file appends apply per declaration, reconstructing override diagnostics across files to correctly record B over A, and C over B. Groups still contain C, replacing entire groups without inheriting fields from A/B. Independent oracles verify adjacent source chains and order, adding cross-file B/C and single-file triplicate fixtures.

| File | Content Verification Use |
| --- | --- |
| `00_tech_sharing_groups.txt` | Commonwealth 0.1, Tizard electronics/radar categories, continuous unsupported fields |
| `01_dod_tech_sharing_groups.txt` | Categories and multi-tier country scopes |
| `02_wtt_tech_sharing_groups.txt` | CHI/JAP groups, 0.05 and categories |
| `03_mtg_tech_sharing_groups.txt` | MEX conditional if/limit |
| `07_nsb_tech_sharing_groups.txt` | Baltic groups |
| `09_aat_tech_sharing_groups.txt` | Nordic / ideology conditions |
| `10_toa_tech_sharing_groups.txt` | ARG/ITA, BRA distinct base values |
| `12_wuw_tech_sharing_groups.txt` | Country / scripted triggers, categories |
| `13_goe_tech_sharing_groups.txt` | Subsequent data file AST |
| `14_tsr_tech_sharing_groups.txt` | Subsequent data file AST |
| `16_taog_tech_sharing_groups.txt` | Latest data file AST |

`continuous_tech_share` with `is_faction_sharing = yes` is preserved in raw with `UnsupportedField` diagnostics; membership semantics of this flag were not derived. 11-file fixtures use synthetic data without proprietary raw files.

<a id="targeted-runtime"></a>
## Targeted Decisions: Scopes and Submission Order

<a id="targeted-lifecycle-rule"></a>
### Targeted decision lifecycle (engine rule, 2026-11-28)

Each owner, decision and target has at most one instance: a saved record with a state and a day timer. Instances live in `targeted_runtime_state.rs`; the daily update is `targeted_runtime_step.rs`. A **timed** instance is one whose definition has `days_mission_timeout` or `days_decision_timeout` (a mission or timed decision); the last timeout key in the file gives the count. `days_mission_timeout`, `selectable_mission` and `is_good` (default yes) are read separately.

| State | Meaning | Timer |
| --- | --- | --- |
| available | Created, not running. A decision waits for the take command; a timed instance counts its timeout down. | Timed: days until it times out. Otherwise 0. |
| active | Taken, or the unfavourable outcome of a mission. Its `modifier` and `targeted_modifier` apply; it is the only state the modifier consumers read. | Days until it ends. A negative timer never runs out. |
| cooldown | Finished. | Days until it is available again. A `fire_only_once` instance never leaves cooldown on its own. |

**Day counts.** Day counts read literals, file constants and known country variables as [script numbers](scripting.md#script-numbers), truncated toward zero to whole days. A value outside the 32-bit range is an error. Each count is read when it is needed:

- the timeout when the instance is created or becomes available again;
- `days_remove` when the instance becomes active, after the callback that made it active, so the callback can set it; zero is raised to one day;
- `days_re_enable` when the instance enters cooldown.

A count of N days ends on the N-th daily update. A timeout or cooldown of zero or less ends at the next update.

**Daily update.** `tick_targeted_decisions` runs once a day, among the country callbacks after `expire_decisions`. It visits countries in index order and, within a country, instances in the order they were created. The list of instances is fixed when the update begins. An instance that a callback creates during the update, in any country, is first updated the next day. An existing instance that a callback restarts (`activate_targeted_decision` on a cooldown) keeps its place in the list: if it comes later in the update it takes its first step that same day. Each instance takes one step:

1. **Cooldown.** A `fire_only_once` instance stays. Any other instance counts down by one. On the update where the timer reaches zero, the instance becomes available; a timed instance gets a fresh timeout.
2. **Active.** The checks run in this order:
   1. Cancellation: `cancel_if_not_visible` (the category and decision `visible`), then `cancel_trigger`. If either holds, `cancel_effect` runs. This check is skipped for an active mission (a definition with `days_mission_timeout`), whether it became active by its outcome or by being taken; its active phase is final.
   2. Otherwise, if `remove_trigger` holds, `remove_effect` runs.
   3. Otherwise a timer of zero or more counts down by one. At zero the instance ends: an untimed decision runs `remove_effect`; a timed instance ends without a callback.

   Each of these endings puts the instance into cooldown.
3. **Available, timed.** The checks run in this order:
   1. Cancellation, as above: `cancel_effect` runs and the instance enters cooldown.
   2. Otherwise, if the instance is not `selectable_mission` and its category and decision `available` hold, it completes.
   3. Otherwise the timeout counts down by one. At zero the instance times out.

   Completion and timeout each lead to an **outcome**. The unfavourable outcome is a good mission that times out, or an `is_good = no` mission that completes. It makes the instance active for `days_remove` days, or `NGame.MISSION_REMOVE_FROM_INTERFACE_DEFAULT` days when the definition has no `days_remove`. The favourable outcome puts the instance into cooldown for `days_re_enable` days. The new state is written first; then `complete_effect` or `timeout_effect` runs, seeing the new state and the old timer; then the timer of the new state is read. If the callback restarted the instance through `activate_targeted_decision`, it stays available.
4. **Available, untimed.** Nothing happens; the instance waits for the take command.

**Take command.** `CountryCommand::TakeTargetedDecision`, and `CompleteTargetedMission` for a selectable mission, go through `World::apply_targeted_command`. The command:

1. checks the target's preview verdict and the cost;
2. creates the instance if it is missing;
3. charges the cost;
4. runs `complete_effect` while the instance is still available with its old timer;
5. makes it active and reads `days_remove`.

A timed instance that is not selectable cannot be taken. A preflight rejection changes nothing. The AI evaluates candidate targets once a day in country index order and uses the same command ([AI](#targeted-decision-gui-ai-ai)); the player's preview reads the live world.

**Activation effect.** `activate_targeted_decision = { decision = ID target = ... }` is separate from `activate_mission`.

- A missing instance is created available.
- An instance in cooldown becomes available again with a fresh timer: the timeout for a timed instance, otherwise 0. This also clears an unknown cooldown timer. It applies to `fire_only_once` instances too.
- An available or active instance is left as it is.

Activation needs a country actor and one decision and one target. Targets can be canonical tags, state IDs, THIS, FROM, ROOT or PREV. ROOT prefers the isolated typed frame (with no fallback if it is unbound), then the peace frame, otherwise the lexical root. PREV takes the scope trail. Only a valid country or state is a target, and a state keeps its state ID. Characters, MIOs, units and missing frames are unknown.

**Scopes.** Category `available` uses an owner-only scope; category `visible`, decision `visible`, `available`, `cancel_trigger`, `remove_trigger` and the callbacks keep the target as FROM. ROOT, PREV and FROM default to the owner, so an owner-only FROM is not empty. Gates and callbacks do not inherit the outer event's ROOT, PREV or FROM. Target selection keeps a country or state in FROM / FROMFROM and does not turn a state into its owner. A fresh context does not clear transient variables.

**Unknowns.** An unknown condition or day count during a step keeps what was already committed (callbacks that ran, the state written) and marks the instance unresolved with its reason; its timer becomes unknown. An unresolved instance is not updated further and cannot be taken, and the modifier consumers report an error for its owner instead of a zero. An unknown after the take command's callback reports "partial effects applied", without running the callback again or charging again.

**Saves and continuation.** The instance record is the saved state: definition, source file, category, decision, target, timed flag, state, timer, unresolved reason and the day it started. The active, taken and cooldown lists are rebuilt from the records on load. New games and loaded saves run the same daily update, with no start-up step, so a loaded save continues exactly as the unsaved game would.

**Not covered.** Full target syntax, dynamic `target_array` / event_target sources and the bilateral sources of `targeted_modifier` remain limited.

<a id="country-tag-loading-rule"></a>

Country tag loading (engine rule): the engine reads `common/country_tags` in its sorted file order, and the first valid declaration of a tag wins. Later duplicate declarations are ignored: they create no second entity and leave the first one's index and colour untouched. `colors.txt` then overrides colours field by field. Country indices follow that order, after the dummy index 0.

<a id="targeted-runtime-api-與不變條件"></a>
### API and Invariants

### Scope Contract (Vanilla Semantics from Local Wiki Decision Modding)

- `allowed`, `target_root_trigger`: Engine candidate creation evaluates only ROOT (initiating country); retained instances do not re-run creation allowed / generators, which would mistakenly block vanilla `allowed = no` missions activated by effects.
- `target_trigger`, `visible`, `available`, `custom_cost_trigger`: Default scope = ROOT (initiating country), FROM = candidate target; country targets use country scope, state targets use state scope (internal index).
- `complete_effect`, `remove_effect`, `cancel_effect`, `timeout_effect`: As above, FROM retains target until conclusion.
- Three-valued logic: Non-evaluable conditions evaluate as Unknown, **never treated as true**; explicit false takes precedence over Unknown (rejecting while preserving reasons).

### Types and Functions

### Invariants

1. Rejects launch if prerequisites or costs are unknown; unknown days/conditions encountered after callbacks preserve committed prefixes and report partial application. Unknown values do not default to zero.
2. Complete candidate status denotes list completeness only; eligibility is evaluated separately. Partial preserves known candidates with `PoolIncomplete`, requiring known targets to satisfy all eligibility criteria. Unknown / Conflict pools contain no candidates, returning `TargetNotInCandidates` on launch.
3. State targets must resolve to internal indices in adapters, returning `InvalidTarget` otherwise (including vanilla malformed state IDs).
4. Each (country, decision, target) is an independent instance: duplicate launches block identical targets only (`AlreadyActive`); `fire_only_once` records per instance.
5. Costs evaluate during command admission; `days_remove` evaluates after the complete callback, `days_re_enable` upon entering cooldown, and a timed instance that becomes available again recomputes its timeout. Preview dates cannot be fixed as authoritative states.
6. Previews execute no effects; even if previews pass, state/variable mutations from callbacks may cause subsequent timers to evaluate as Unknown. Commands must distinguish preflight rejections from post-submission unknowns.

<a id="operative-runtime"></a>
## Operative Recruitment: Identity and Atomic Operation Contracts

<a id="operative-runtime-api-與不變條件"></a>
### API and Invariants

### Types (`crates/core/src/operative_recruitment_runtime.rs`)

- `OperativeId(pub u64)`: Stable identity for delivered operatives; 0 reserved, issued once upon delivery, never reused.
- `RecruitInProgress { candidate_id, country, spec, slot, days_left }`: Active recruitment record, occupying `slot` until delivery; `days_left` tracks daily progressions remaining.
- `DeliveredIdentity { operative_id, candidate_id, country, spec, slot }`: Delivered identity, preserving name, portrait, traits, nationality, and `raw_items`; `candidate_id = 0` indicates instant recruitment (bypass=yes, never pooled).
- `OperativeRecruitmentRuntime`: `pool` (reuses `OperativeRecruitmentPool`) + per-country `in_flight` (country → candidate_id → record) + per-country `delivered` (country → operative_id → identity) + `next_operative_id`. All BTreeMaps with deterministic sorting.

### Methods

- `register_script_candidate(country, spec, vctx, agency_ctx) -> Result<RegistrationOutcome, ScriptRegistrationError>`: `create_operative_leader` entry. `no` → pooled returning `Pooled`; `yes` → reuses `plan_immediate_recruit` for instant delivery returning `Delivered`; `Missing` / `Unknown(v)` → returns error with diagnostics, **never defaulting to no**.
- `begin_player_recruit(country, candidate_id, ctx) -> Result<RecruitInProgress, PlayerRecruitError>`: Player recruitment. Validates agency established, candidate belongs to country pool, capacity sufficient (agency slots ∪ recruiting slots find lowest free index); moves candidate out of pool via `pool.take_for_recruit` and creates in-flight record upon success. Rejections (no agency, foreign ID, double click, full slots, invalid candidate) leave state untouched.
- `advance_country(country) -> Vec<DeliveredIdentity>`: Daily progression. Decrements in-flight records, delivering exactly once in candidate_id order when reaching zero (allocating operative ID and recording in delivered ledger); duplicate invocations do not double-deliver.
- Queries: `pool()` / `pool_mut()`, `in_flight_slots(country)` (merges recruiting slots into capacity calculations), `in_flight_records` / `get_in_flight` / `in_flight_count` / `total_in_flight`, `delivered_identities` / `get_delivered` / `delivered_count` / `total_delivered`, `next_operative_id()`.
- `snapshot() -> RuntimeSnapshot`, `restore(snapshot, max_countries) -> Result<Self, RuntimeRestoreError>`: Persists pool, generators, in-flight, delivered; restore validates all references before construction, failing atomically on errors.

### Invariants

1. Candidate IDs are globally monotonic (starting from 1), with 0 reserved for instant recruitment; Operative IDs are globally monotonic (starting from 1), with 0 reserved, issued upon delivery.
2. A candidate ID resides in exactly one location at any time: pool, in-flight, or delivered; candidate IDs in delivered ledgers are unique (excluding 0).
3. Recruitment days are supplied solely by `RecruitmentContext.recruitment_days` (vanilla `NOperatives.AGENCY_OPERATIVE_RECRUITMENT_TIME` = 30, engine reads `Defines::operative_recruitment_days`, default 30, floor 1); `days_left = N` delivers on N-th `advance_country`; delivered on first progression if context provides 0. Does not guess randomized names, refreshes, trait values, or nationality weights.
4. Capacity = caller `slot_capacity`; occupied slots = caller `occupied_slots` ∪ recruiting slots; slots take lowest available index deterministically.
5. All rejections are atomic (pool, in-flight, delivered, and generators remain completely untouched).

<a id="外交关系分数的后端支持范围"></a>
## Backend Scope for Diplomatic Opinion Scores

v137 connects `has_opinion` conditions for foreign MIO invitations to `World::diplomatic_opinion_milli`: evaluating scripted contributions, government/ideology, factions, wars, non-aggression, overlord/subject, access/guarantee/embargo, and attachés from vanilla definitions, bounded by `NDiplomacy.MIN_OPINION_VALUE` / `MAX_OPINION_VALUE`. Scripted opinions and trade opinions remain separate components, not faking complete relations from script sums. Unknown government participation modifiers preserve possible ranges, returning definite values only when ranges yield identical results at vanilla limits. v141 added lend-lease memory, improve relations, territory, and democratic tension reactions, see [Diplomatic Relations and Opinion](#relations). Germany-Ethiopia invitations and non-default bounds / unknown component tests are in Current Status.

<a id="決議與招募的保守邊界"></a>
## Conservative Boundaries for Decisions and Recruitment

Dynamic sources for `target_array` / event_target remain limited. Targeted decision `fire_only_once`, cooldowns and callback order follow the [targeted decision lifecycle](#targeted-lifecycle-rule); dynamic expressions remain open. `war_with_target` and `on_map_mode` are not assumed complete semantics. NOR_use_xu rejects on missing mandatory mission/unit types as Missing without bypassing via vanilla inferences; atomic rejections for operative recruitment and post-callback unknowns for decisions are distinct contracts.

<a id="starting-compliance-country-raw"></a>
## Country Raw Numeric Sources for Starting Compliance

`World::country_starting_compliance_raw` sums the country's `starting_compliance` sources exactly as [script numbers](scripting.md#script-numbers). The sources are ideas (including advisor traits), technologies, doctrines and bonuses, advisor trait additions/subtractions, national leader traits, military attachés, active BOP ranges / static modifiers, completed agency upgrades, and valid country dynamic modifiers / standard and targeted decisions. An overflowing sum is an error. There is no float conversion or compliance clamping at this stage. CLI `mods` displays country bonuses; unknown sources display `Unknown` rather than defaulting to zero.

Raw data loaders preserve tokens prior to float / Script constant replacement. `@constant` takes first declaration in file, modifier same key takes last declaration; dynamic modifiers retain file constants, reading raw scalars, enable triggers, and known raw variables at runtime. Sources that are float-only, operation outputs, unresolved tokens, unknown enable triggers, or duplicate doctrines without verified merge semantics are rejected. Advisor traits are present in generated ideas, only adding/subtracting saved deltas; attaché and agency helpers do not re-add country ideas.

BOP uses active saved ranges without re-evaluating ranges against current values. Unmodeled direct balance / side modifiers with this key evaluate as Unknown even if the value is zero.

This entry provides only **country inputs** for initialization. State-for-controller aggregates and controller → selected bilateral sources are not wired, so other inputs must not be treated as zero. When a state changes controller, its starting compliance takes the [one rounding step](#compliance-resistance-rule) from the float modifier to hundredths of a point.

<a id="political-targeted-source-order"></a>
## Source Fidelity for Political Traits and Targeted Decisions

<a id="political-trait-rule"></a>

**Political traits (engine rule, 2026-11-28).** A political role's traits are kept in the order they were gained.
- `remove_trait` and `remove_country_leader_trait` remove every copy stably, so the remaining traits keep their order. Advisor roles do the same.
- Adding a trait the role already has changes nothing.
- `swap_ruler_traits` and `swap_country_leader_traits` put the new trait in the old trait's place. If the role already has the new trait, the old one is only removed. If the old trait is missing, the new one goes at the end. Swapping a trait for itself changes nothing.
- `swap_ruler_traits` acts on the current national role. `swap_country_leader_traits` acts on a character role and needs an ideology selector when the character has several.
- The order is saved with the roster and current leader.

Targeted decision / mission loaders persist ordered `TargetedModifierSource`, retaining raw numbers, duplicate fields, source ordinals, and original file constants; float expansions in gameplay ASTs no longer serve as raw sources. Malformed types or operators mark rows unresolved, avoiding assuming empty families. The numeric layer treats verified `tag` / `key` as selector metadata, retracting unsourced `target` aliases. Real target resolvers remain pending; duplicate selectors overwrite last-written, and scoped rows use fresh scopes without borrowing relation owner / FROM predicates. Essential for bilateral builders; the [lifecycle](#targeted-lifecycle-rule) saves real states rather than inferring them from timers.

Targeted decision selection checks the available instance's gates and runs its callback before making it active, and reads its timer last ([take command](#targeted-lifecycle-rule)).

Cryptology types, entry creation/updates, command activation and define conversions are wired. World cipher progress units, expiration paths and mappings remain under audit.

<a id="native-numeric-modifiers"></a>
## Numeric Modifier Layer

<a id="modifier-aggregation-rule"></a>

**Modifier aggregation (engine rule, 2026-11-28).**

- **Integer layer.** The exact numeric layer keys rows by the engine's own list `crates/data/src/modifier_keys.txt`.
  - The list has 665 keys and 1 alias, sorted by name, so rows are stored in key-name order.
  - The list is complete by definition. Any other key in a source, for example an ideology's generated `fascism_drift`, is recorded as ignored and does not enter this layer. The float layer below still reads it.
  - Values are [script numbers](scripting.md#script-numbers). Within one source the last value of a key wins; an alias is the same key.
  - Each source is weighted, truncated toward zero per key, and added. Because the sum is exact, the total does not depend on source order.
  - Explicit zeroes and cancelling sources keep their rows.
- **Float layer.** Gameplay modifiers (`CountryMods`) are summed in one fixed source order: ideas and grand doctrines, technologies, subdoctrines, doctrine rewards, advisor trait changes, the country leader's traits, military attachés, then balance of power.

Tooltip text is accepted but excluded from numeric columns. Unrepresented auxiliary syntax and values outside the signed range report errors.

The numeric rows are not a cache: there is no value checksum or dirty check, and consumers read the sources live ([relation publication](#relation-publication-rule)).

Directed permission adapters sum raw payloads and file constants before converting to display numbers. Sources with false conditions are skipped. Sorted-unique membership, alive gates and live trigger queries remain the current behaviour.

<a id="advisor-role-traits-v205"></a>
## Advisor Role Trait Ordering and Shared Tokens

Advisor trait ordering is persisted by character ID and role index. Adding existing traits preserves order; removal stably preserves other traits; re-adding appends to tail. This fixes order loss when removing and re-adding in base + added/removed sets. Duplicate initial traits retain one copy; missing trait definitions remain unresolved sources, not defaulting to zero.

Vanilla characters like `FRA_maxime_weygand` share idea tokens across roles; different characters may also share tokens. Player appointments save concrete roles, sharing identity across appointment displays, duplicate checks, and `remove_advisor_role`. History / scripts providing tokens resolve only when candidate roles in the country are unique; ambiguous cases return Unknown to compliance and permission queries. Float modifiers remain projections of supported items, not full native raw caches.

Generated advisor ideas retain base sources, preventing shared tokens from mixing first-role bases with last-role deltas. Trait ledgers are preserved across dismissals / re-hirings and country transfers; country slot cleanup resets only characters no longer held by any country. Format updated to v205, reading current formats only. Nine bilateral sources, native dirty checksums / prepare → publish scheduling, and decision activation sources remain pending.

Taking a targeted decision changes its [instance](#targeted-lifecycle-rule) from available to active, so eligibility predicates cannot stand in for real mutations.

<a id="resistance-target-native-suffix"></a>
## Resistance Target Floor and Compliance

<a id="compliance-resistance-rule"></a>

**Compliance and the resistance target (engine rule, 2026-11-28).** Compliance and resistance targets are percentages stored in hundredths of a point (0–10,000).

- **Daily target.** The daily resistance target is computed in four steps:
  1. Sum the pre-compliance target.
  2. Raise it to at least `NResistance.RESISTANCE_TARGET_MIN_CAP_FOR_NON_COMPLIANCE`, when that define is positive.
  3. Add `compliance × RESISTANCE_TARGET_MODIFIER_PER_COMPLIANCE`, truncated toward zero to a hundredth of a point. This is the only rounding step.
  4. Keep the result in 0–100 %.
- **Example.** 19 % compliance with −0.5 removes 9.50 points, and 19.99 % removes 9.99 points.
- **Inputs.** The target reads today's compliance before this state's growth. Both defines are read as script numbers rounded to the nearest unit.
- **Starting compliance.** When a state changes controller, its starting compliance is the controller's `starting_compliance` modifier, rounded once to hundredths of a point and kept in 0–100 %.

The floor does not enable non-resisting core states, and does not guarantee a final target of at least the floor: 20 % compliance at −0.5 removes a 10-point floor entirely. Full state / bilateral sources and initialization remain incomplete.

<a id="occupation-diplomacy-player-flow"></a>
## Occupation / Diplomacy Player Workflows (2026-10-26)

Availability for justifications, war declarations, and calling allies is evaluated via shared core admission. War declaration rejection reasons distinguish truces, non-aggression, allies, active wars, and missing war goals; justifications also check political power and calculable completion dates. Truce costs for calling allies are paid by the called ally, consistent across queries, GUI, and commands. JSON can query occupation status and law / template options, see [Player Interface](player.md#occupation-diplomacy-flow).

Engine rule: peace conference conclusions establish truces of the `BASE_TRUCE_PERIOD` define for terminating belligerent pairs; limited conferences handle frozen pairs only, leaving third-party wars unaffected. Incalculable dates cause player end-conference commands to reject while preserving conferences.

White peace and limited peace share bilateral war record cleanup, removing war contributions, bombing scores, and occupation deduplication records, preserving other wars. Control returns to legal owners under existing rules; garrisons release on daily refreshes. `ALL` and multi-tier overlords operate per [Current Conference Engine Rules](#complex-peace-engine); wider workflows and desktop acceptance follow [Current Status](current-status.md).

<a id="intel-operation-extra-effects"></a>
## Intelligence Operation Extra Effects (Engine Rules, Current VERSION 220)

This section describes integrated producers, player/AI commands, and actual consumption paths; rules do not claim vanilla equivalence. Original candidate test specifications are retained below; execution evidence and unaccepted desktop workflows follow [Current Status](current-status.md).

Capture cipher preserves local `outcome_extra_execute` trees, entering 33/67 source branches based on extra outcome probabilities; the 33 branch selects one `add_intel` category via four 25 weights, reading +10, while the 67 branch adds no intel. Decryption ratios in extra branches read from respective `add_decryption`. Sampling uses stateless event RNG, with nested branches using stable salts; duplicate weights retain original file order. Unknown effects or erroneous target scopes reject and log unsupported audits.

Direct intel rewards maintain an independent directed ledger: owner, target, operation, completion serial, grant day, expiration day, and four numeric values. Serials freeze before producers remove active operations / increment completion counts. Retries with identical serials do not stack or refresh expiration. A separate completion ledger persists standard outcomes and 67-branch deduplication receipts; all-zero values create no reward rows, preventing standard outcomes from appearing as false direct sources. Durations equal operation `days` (75 days for local capture cipher), expiring on expiration day; valid serials sum before passing to national coefficients, ceilings, allied sharing, and visibility thresholds. Expired rows remain as deduplication receipts, cleared when dynamic nations retire. Combat / captive pools and operation tokens are not borrowed, leaving consumption and threshold semantics untouched.

Coordinated strikes require explicit selection of strategic regions, physical wings, and `port_strike` / `naval_strike`. Supports these two physical air strike consumption chains; players must assign existing wings to the region on identical missions first. Preparation preflight shares operation eligibility and costs, validating ownership, plane counts, bases, mission/attack/hit payloads, flight range, and selected foreign ships; missing sources do not guess regions, invent planes, or inflict damage. Legacy `PrepareOperation` rejects coordinated strikes, requiring explicit regions and wings.

Starting preparation records wing and region selections in persistent receipts; identical wings cannot be claimed by concurrent coordinated operations. The wing can still fly standard missions; moving, transferring, destroying, changing missions, target departure, or fuel deficits halts subsequent extra sorties with logged reasons without switching sources. Cancellations, detections, or removed operatives terminate unlaunched selections, allowing future preparations with new serials.

Successful completion initiates war declarations via existing entries; failed war declarations abort extra attacks. Operations settle after daily hours, checking static sources / war eligibility without requiring consumed daily fuel buffers; scheduled to the next day's first hourly window, validating and paying extra fuel after supply and standard sorties. Extra attack counts read `execute_operation_coordinated_strike.amount` (12 locally), accepting at most once every 6 hours without backfilling missed windows. Extra sorties operate outside standard mission windows: paying one-fourth of daily mission fuel for 6-hour windows via airport buffer / treasury debit helpers; operations in preparation and execution reserve fuel via standard requests, routes, flow caps, and daily refills, precluding unsupplied treasury debits. Preparations preflight physical fuel feasibility; sorties require real available fuel buffers.

Each window records persistent hour / paid fuel micro / actual sorties receipts before routing selected wings and targets into port / naval attacks, physical AA losses, airframe payloads, ship HP, war scores, and mission XP. Retries on identical hours do not deduct fuel or duplicate attacks. Receipts save hull damage inflicted; zero damage from lack of contact or defense remains zero without claiming hits. Standard daily sorties maintain daily receipts; extra fuel payments are recorded independently without masquerading paid daily flights as new payments.

Player JSON action `intel_coordinated_strike_prepare` fields: `operation`, `target` tag, `operatives`, `strategic_region`, `wing`, `mission`. `intel_operation_effects` query displays player direct_rewards, coordinated_strikes, and selection lists; `intel_visibility` displays independent `operation_rewards` sources. CLI `intel op N TAG SLOTS REGION WING port_strike|naval_strike` dispatches orders; `intel operation-effects` displays receipts and failures. AI selects only from active wing missions and targets, validated via preflight and `World::apply`, dispatching no commands if sources are absent. The GUI "Select Strike Source" opens details with controls for strategic region, mission type, and wing; options fed by core typed queries. Prepare buttons issue `PrepareCoordinatedStrike` via query preflight, displaying invalidations in-page and in notices. Completed actions retain rows with paginated receipts, showing payments, sorties, remaining windows, hull damage, and termination reasons. Intel overview displays operation_rewards sources.

Naval strike preparations share `naval_air_strike_fleets` with consumers: reading `sea_zone_air_zone` and fleet locations, eliminating inconsistent province air mappings. Permanent national destruction, civil war inheritance, and peace eliminations invoke `retire_country_intelligence`, clearing ledgers, completions, and strike receipts bilaterally; surviving participants and unrelated pairs are preserved.

The ledgers joined `state_all`, checksums, and Headers in v218; currently reading/writing VERSION 220 without legacy migrations. Source branching / native loaders, levels / ceilings, rejections / stacking / expiration / replays, damage, fuel, receipts, AI sources, cancellations, roundtrips, and corrupt sections have Core / App test evidence; 30 Core / 2 App and 1 native strike passed, see Current Verification. Cross-crate tests route through testkit; native cipher and strike journeys follow [Cipher Scope](#native-cipher-journey) and [Strike Scope](#native-covert-journey); executed cases are not listed as drafts, nor expanded into desktop or natural campaign acceptance.

## Intelligence coordination, emblems and allied plans

This section defines **engine rules**, not vanilla appointment formulas. Implements a single national faction spymaster; does not emulate new DLC intelligence advisor roles, character trait admissions, or multi-agency institutions.

- Define parameters: `NOperatives.BECOME_SPYMASTER_MIN_UPGRADES=3`, `BECOME_SPYMASTER_PP_COST=50`, `BECOME_SPYMASTER_FI_COST=1`, `OPERATIVE_SLOTS_FROM_FACTION_MEMBERS_FOR_SPY_MASTER={0,0,.25,10,.5,50}` from `common/defines/00_defines.lua`, and `NDiplomacy.ASSUME_FACTION_SPYMASTER_COOLDOWN_DAYS=180`. Typed loaders preserve source values, rejecting non-finite/negative/malformed tables; missing parameters make appointments unavailable without guessed fallbacks. Engine rule: the appointment costs faction initiative when the data qualifies for faction initiative (`has_dlc` for Thunder at Our Gates), otherwise political power. All DLCs are merged into the base data, so the qualification holds and the cost is faction initiative.
- Appointment authority is an engine rule: Only active faction leaders can appoint non-hostile faction members with completed agencies and sufficient cumulative upgrade tiers. Leaders pay PP (hundredths units) or shared initiative; deducted after atomic preflight succeeds. One spymaster per faction with 180-day cooldown; duplicates, non-leaders, insufficient resources, missing agencies, or deficient upgrades leave state unchanged.
- Slot consumption is an engine rule: Living non-hostile faction members evaluate the define's ordered bands based on owned and offsite civilian + military factories (<10 is 0, 10..49 is .25, >=50 is .5). Excludes spymaster self; summed by country ID and floored, bounded alongside agency slots by the `MAX_RECRUITED_OPERATIVES` define. Reuses capacity, candidate refresh, and mission identities; appointments do not generate operatives. Stepping down or leaving factions halts new slot grants, without deleting active operatives or tasks. Leadership transfers preserve faction cooldowns; national retirement / civil war annexation / dynamic tag reuse clears sources. `is_spymaster` trigger reads true status.
- Emblems are free cosmetic modifications, selectable by completed agencies from deduplicated lists in `AgencyDef.picture`. Independent overrides leave agency names, upgrades, and definitions untouched. Does not download/copy vanilla assets; GUI uses loaded sprites. Invalid names, paths, or unloaded sprites reject. Selections persist across saves.
- Allied plans require bilateral consent: Owners enable `share_plans` recording faction identity, and observers enable `show_allied_plans`. Both must survive, share factions, and not be at war; unshared, non-allied, hostile, and nonexistent plans are not published. Leaving factions revokes sharing; faction leader shifts migrate authorizations. AI daily agrees to share active plans with current factions, revoking if plans are absent; leaves player switches untouched. Explicit engine policy, creates no fake plans.
- `battle_plan_lines` and edit/delete/parent/forecast entries retain domestic projections. New `visible_battle_plan_lines` publishes owner/id/kind/path/active/border of authorized plans, excluding division identities and enemy intel; GUI renders authorized plans with cyan read-only lines. Global `button_allied_plans` and agency panels share the player command entry; panels display authorized line counts.
- Core `World::apply` routing: `SetSpymaster`, `SetAgencyEmblem`, `SetPlanSharing`, `SetAlliedPlansVisible` re-validate at execution time. JSON actions: `spymaster_set`, `agency_emblem_set`, `plan_sharing_set`, `allied_plans_visible`; query topics: `intelligence_coordination`, `agency_emblems`, `allied_battle_plans`, with candidates returning Core rejection reasons. GUI shares preview/payment/receipt routing, with errors routed to notices.
- `IntelligenceCoordination` stores country settings, emblem overrides, faction sharing/observation switches, and spymaster position/appointment/cooldown dates. Added to Headers, `state_all`, checksums, and serialization in VERSION 218; currently reading/writing VERSION 220 without legacy compatibility. Loading performs no re-appointments or deductions; queries evaluate surviving/faction/war state live.

New regressions are drafts awaiting centralized execution: native parameters and error tables, costs and shortages/duplicates, real slot consumers, member departures / leader successions / country retirements, valid emblems and rejections, sharing consent/revocation/hostility isolation/editor isolation, AI sharing, JSON receipts, bilingual GUI controls, save/load byte parity, and 1/8-worker step_day execution. Drafts unexecuted, not claiming PASS.

### Immediate faction-departure revocation

Sharing consent and spymaster appointments are authorizations acquired once; not flags revived by membership. Live faction joins/leaves/switches route through `change_faction_membership`: only when membership changes from an existing faction, calls `revoke_intelligence_faction_departure`, clearing departing country shares/shared_with and spymaster occupancy before updating membership. Re-joining in the same script, batch, or day does not restore; requires new sharing opt-in and post-cooldown appointments. Duplicate `add_to_faction` without membership shifts does not revoke. Observer preferences and emblems are unaffected; remaining members' consents are not cleared.

Integrated: script create/add/remove/dismantle, LeaveFaction/disband, diplomacy invite/join acceptance, KickFaction, peace faction clearance / puppet shifts, dynamic resets. Civil wars and peace retirements revoke offices/shares via the same helper. Periodic reconcile acts as safeguard, no longer clearing unexpired vacancy cooldowns from non-faction countries; leaving and rebuilding factions cannot wipe 180-day cooldowns. Country retirements preserve cooldowns; dynamic tag recycling clears leader tombstones via `forget_intelligence_coordination_country`, preventing old state from grafting onto new nations.

Normal peace leader successions replace leader IDs within factions without members departing: `rebind_faction_successor` migrates consents/positions/cooldowns, rebinding remaining members; departed leaders clear via mutation helpers. This is the sole live rebind exception. Initial tables and save decoding restore authorized states without triggering live revocation helpers.

r2 draft (NOT_RUN) executes script remove+add, create switch+add, dismantle+recreate; Command batch Leave+SendInvite+RespondAccept+appointment rejection; peace succession, duplicate additions; snapshot live queries; Header saves and receipt re-runs without reviving authorizations or re-charging fees.

<a id="daily-state-mobilization"></a>
<a id="daily-regional-mobilization"></a>
## Complete Daily Mobilization (Engine Rules, 2026-10-31)

Daily rules and round patches are merged; verification progress and outcomes follow [Current Status](current-status.md), without relying on v219 instant distribution conclusions. Initial starts create claims once from historical targets, deducting active estimates and retaining 50,000 exogenous baselines. Conscription laws, NCC, local/non-core ratios, and new recruitment rights update targets only; mobilizing via elapsed days and state budgets, without filling differences instantly on events or reconcile loops.

`NCountry.BASE_MOBILIZATION_SPEED = 0.01` with note "in 1/1000 of 1 %" provides no complete formula. The engine adopts "raw as daily population percentage", or raw / 100; yielding 100 persons/day per 1,000,000 population without bonuses. Not a claim of vanilla units or formulas. Daily rate = state population × clamp(raw / 100 × max(0, 1 + national mobilization_speed + STATE mobilization_speed), 0, 1); local population bonuses alter targets only, with non-core / owned / controlled parameters excluded from speeds. Missing, non-finite, or negative bases reject.

Each state stores previous day, holder, next target and rate, available budget / spent, daily accessible target, and sub-micro-person remainders. New days accumulate quotas for pending targets existing in prior segments only; targets added today cannot retroactively claim past days. Unused quotas cannot exceed existing headroom, avoiding hoarding quota without targets. Law increases, decreases, refunds, modifier shifts, and recalculations do not refund spent budgets within the same day. Changing holders or recapturing within the day does not transfer another actor's daily budget; claims retain actual mobilized, active, spent, and casualty shares, without swallowing unmobilized rights via historical targets.

Valid claim refunds require exceeding targets, own claims, and free pools, granting today's earned quota before funded cross-state refunds. Deducting crew, deploying troops, or casualties does not delete claims. Ledgers/pools validate in batches before committing; direct state producers validate prospectively on generic maps, reverting on failures. Core reports show targets, claims, daily rates, today's budget, and spent to true holders only; foreign states see no details.

Persistent values are verified by Header writers / readers: targets, budget, spent, and rates cannot exceed physical population capacity, with spent ≤ budget, fraction in 0, 1), and clock not exceeding World.day; uninitialized clocks must be zeroed legal states. Currently reading/writing [VERSION 220 without legacy migrations.

### Successful Source Changes and Rejection Atomicity

Tail sections of generic commands no longer rewrite mobilization ledgers unconditionally. Formal commands and script effects perform read-only checks on holder, target, rate, free pools, and regional claims; reconciling only when sources or assets mutate. Rejections or identical commands do not advance ledgers for existing days or holders, preserving Header and checksum invariants. Successful spirit, tech, and population changes update next target / rate; prior windows settle via saved old rates without retroactively recalculating past quotas. Canceling training or returning manpower funds incomplete refunds previously blocked by free pool deficits, even if quotas remain unchanged; without deleting spent or deceased claims.

This patch updates assertions across tests, replacing instant distributions with zero same-day gains, daily actual payments, final statutory quotas, and funded refunds. Added regressions for Header preservation on rejected/identical commands, true spirit rate changes, and returned manpower offsetting claims; execution results follow [Current Status](current-status.md).

## New Gameplay Mechanisms: Population, Ideology Drift, Factory Conversion, Winter Attrition, and AI Alliances (Engine Rules, 2026-11-08)

The following are custom engine rules with parameters stored in constants, not claiming vanilla parity; verified via unit tests in `gap_modifier_tests.rs` (1936 starts feature zero for most modifiers; 5-day checksums cannot verify rules).

| Mechanism | Rule |
| --- | --- |
| Monthly Population (Save v222) | On the 1st of each month, state population adds `POPULATION_GROWTH_PER_MONTH` (0.125%) × (1 + holder `monthly_population`), rounded to integer persons, non-negative. State population = 1936 population + cumulative growth (`World::state_population`); conscription, resistance, peace state values, trade, and exiles use this value. |
| Ideology Drift | On the 1st of each month, ruling party support drifts toward land neighbors (0.05%/country), faction leader (0.2%), other majors (0.02%/country), and overlords (0.4% × (1 + `master_ideology_drift`)), capped at 2% total, multiplied by `1 − drift_defence_factor` (non-negative); targeted party increases, others scale down proportionally, summing to 1. |
| Factory Conversion | Command `EconomyCommand::ConvertFactories { owner, state, to_military, count }` converts civilian and military factories, queued in construction (tagged `Project.province == CONVERT_PROVINCE`, consuming no building slots); cost is half a new factory (`CONVERSION_COST_SHARE`) × (1 + `conversion_cost_civ_to_mil_factor` or `conversion_cost_mil_to_civ_factor`); upon completion, source decreases by one, target increases by one. |
| Winter Attrition | Divisions of warring nations in deep snow lose strength at 0.2 attrition level hourly (sharing equipment loss rates, reliability, and remainders with supply attrition), snow acclimatization reduces up to half, multiplied by `1 + winter_attrition_factor` (non-negative). |
| Minimum Training Level | Division deployment experience = `min_division_deployment_training` + `minimum_training_level` (0..1). |
| AI Alliance Desire | AI response to faction invites/requests: Score = (1 for same ideology or common enemy, else 0.25) × (1 + inviter `ai_get_ally_desire_factor` / 100) × (1 + joiner `ai_join_ally_desire_factor` / 100), accepted at ≥ 0.5. `ai_call_ally_desire_factor` and `ai_desired_divisions_factor` lack AI selection points and remain unhooked. |

### Second Batch Modifiers (Engine Rules, 2026-11-08 Second Batch)

| Modifier | Rule |
| --- | --- |
| `guarantee_cost` | Political power cost to guarantee independence is 2500 × (1 + value), non-negative |
| `global_building_slots` | Added to base building slots of every owned state (distinct from `global_building_slots_factor` multiplier) |
| `max_surrender_limit_offset` | Summed with `surrender_limit` |
| `cic_construction_boost`, `cic_construction_boost_factor` | Merged into construction speed (`production_speed_buildings_factor`) |
| `production_speed_facility_factor` | Accelerates construction of special project facilities only |
| `decryption_power_factor` | Summed with `decryption_factor`, scaling daily decryption power |
| `air_strategic_bomber_defence_factor` | Strategic bombing damage received by target country multiplied by `1 − value` (non-negative) |

Unconnected modifiers (~180) mostly lack engine systems: leader initial levels, medals, operative recruitment, carrier sorties, licensed production, naval combat details, AI weights (`ai_desired_divisions_factor`, `ai_call_ally_desire_factor`, etc.). Fields are not added without consumer systems.

### Third Batch: Leader Recruitment, Fuel, Governments-in-Exile, Autonomy, Diplomacy (Engine Rules, 2026-11-08)

| System / Modifier | Rule |
| --- | --- |
| Leader Recruitment and Promotion (Save v223) | Command `CountryCommand::RecruitLeader` spends 20 PP (multiplied by `army_leader_cost_factor` + `military_leader_cost_factor`) to create a corps commander, level = `GIE_ARMY_LEADER_START_LEVEL` + `army_leader_start_level`, four attributes add respective `army_leader_start_{attack,defense,planning,logistics}_level`; `CountryCommand::PromoteLeader` spends 40 PP (multiplied by `1 + promote_cost_factor`) to promote to field marshal. Naval leaders accept explicit values without initial levels. |
| Fuel | Storage capacity = (base + `max_fuel`) × (1 + `max_fuel_factor`); daily production = (oil and refinery output × (1 + `fuel_gain_factor_from_states`) + `fuel_gain_from_states`) × (1 + `fuel_gain_factor`); division fuel tanks multiplied by `1 + army_fuel_capacity_factor`. |
| Governments-in-Exile | Daily manpower multiplied by `1 + exile_manpower_factor`, plus one-seventh of `exiled_government_weekly_manpower`; exile division attack/defense adds `exiled_divisions_*_factor` (including `own_exiled_divisions_*`). |
| Subject Autonomy | Subjects at war gain daily `autonomy_gain_warscore` × (1 + `autonomy_gain_warscore_factor`) points. |
| Diplomacy and Operatives | `can_guarantee_other_ideologies` allows majors to guarantee other ideologies; `justify_war_goal_when_in_major_war_time` increases justification days against majors; `own_operative_capture_chance_factor` adds to target country modifier, affecting negative status upon discovery. |

Twelve `license_*_eq_*` modifiers were connected previously (grouped in `license_equipment`). Remaining unconnected modifiers lack backing engine systems (medals, carrier sorties, naval combat details, AI weights, supply hubs, raid distances); list and reasons in `target/validation/engine-rules2/unsupported.txt`.

### Fourth Batch: Naval Combat and Carrier Details (Engine Rules, 2026-11-08)

Numeric rules are custom; vanilla data files provide types and categories only, with text referencing wiki descriptions.

| Modifier | Rule |
| --- | --- |
| `naval_retreat_chance_after_initial_combat`, `naval_retreat_speed_after_initial_combat` | Added to `naval_retreat_chance` and `naval_retreat_speed` only after first hour of naval combat elapses |
| `naval_mine_hit_chance`, `naval_mines_damage_factor` | Reads country with most mines in sea zone, multiplying hit chance and damage against passing enemy ships |
| `naval_torpedo_screen_penetration_factor` | Ratio of torpedoes penetrating enemy screens (fleet average, 0-1): enemy screen efficiency multiplied by `1 − value` |
| `screening_without_screens` | Screening floor when screens are absent or deficient (fleet average): screen efficiency is `max(calculated screening, floor)` |
| `navy_carrier_air_attack_factor`, `navy_carrier_air_targetting_factor` | Carrier aircraft strike attack and targeting multiplied by `1 + value` |
| `naval_strike_attack_factor`, `naval_strike_targetting_factor` | Multiplied additionally for carrier planes on naval strike missions |

Unconnected naval details: night combat (`naval_night_attack`), torpedo cooldown and reveal, fleet size ratio penalties, starting ship counts, pride of the fleet (`naval_has_potf_*`), carrier traffic and capacity penalties (lacks deck traffic system), carrier sortie delays, casualty coefficients, morale, accidents, supply consumption.

### Fifth Batch: Land Combat, Torpedoes, and Embargoes (Engine Rules, 2026-11-08)

| Modifier | Rule |
| --- | --- |
| `army_breakthrough_against_major_factor`, `army_breakthrough_against_minor_factor` | Division breakthrough multiplied by `1 + value` when opposing forces include majors (or minors) |
| `land_night_attack` | Attack during night (province at night) multiplied by `1 + value` |
| `river_crossing_factor_against` | Defender modifier: Attacker river crossing penalties multiplied by `1 + value` (sums with attacker crossing modifiers) |
| `initiative_factor` | Division initiative (reserve reinforcement rate) multiplied by `1 + value` |
| `local_org_regain` | Merged into organization recovery bonuses (sums with `army_morale`, `army_org_regain`) |
| `pocket_penalty` | Encircled defending divisions (all neighboring provinces enemy-controlled) suffer −30% attack/defense; this 30% is multiplied by `1 + value` |
| `naval_torpedo_cooldown_factor` | Torpedo cooldown divided by `1 + value` (floored at 0.1) |
| `naval_torpedo_reveal_chance_factor` | Submarine reveal chance when launching torpedoes multiplied by `1 + value` |
| `naval_enemy_fleet_size_ratio_penalty_factor` | Larger fleets reduce attack by smaller fleet average × (ship ratio − 1) per double ship count, capped at −90% |
| `embargo_cost_factor` | Embargo PP cost multiplied by `1 + value` (non-negative) |

Unconnected items and reasons: night naval combat (naval caches lack time of day; invalidates cache and requires defining night penalties), AI weights (AI recruitment lacks caps; focus selection lacks weights), faction influence (lacks influence metrics), transferring peace score to players.

### Faction Influence and Unit Experience (Engine Rules, Save v224, 2026-11-08)

Data file `common/factions/_documentation.md` lists influence triggers, effects, and modifiers without formulas; numeric rules are custom.

| Item | Rule |
| --- | --- |
| Influence Score | Faction member score = Base 10 + scripted points + (owned factories × 0.1 × (1 + `faction_influence_industrial_capacity_factor`) + war contribution × 0.1 × (1 + `faction_influence_war_score_factor`)) × (1 + `faction_influence_contribution_factor`); non-negative. 0 when not in faction |
| Ratio and Rank | `faction_influence_ratio` = self ÷ faction member sum; `faction_influence_rank` 1 is highest, ties broken by lowest country ID; both and `faction_influence_score` act as triggers, readable in variables via `FROM.faction_influence_ratio` |
| Effects | `add_faction_influence_score` adds/subtracts points; `add_faction_influence_ratio` adds "total faction influence × ratio". Added points persist in saves (one value per country, reset to zero upon joining faction) |
| `experience_gain_army_unit_factor` | Daily experience of divisions in combat multiplied by `1 + value` |

Unconnected: Garrison support and expeditionary force influence modifiers (engine lacks garrison support and expeditionary systems).

### Sixth Batch: Land, Sea, and Air Details (Engine Rules, 2026-11-08)

Semantics reference hoi4doc.dev descriptions (one line per item); numeric rules are custom.

| Modifier | Rule |
| --- | --- |
| `army_claim_attack_factor`, `army_claim_defence_factor` | Attack and defense bonuses when fighting in states claimed by the nation |
| `org_loss_at_low_org_factor` | Hourly organization loss multiplied by `1 + value` when organization is below 20% |
| `army_strength_factor` | Division strength damage received divided by `1 + value` (floored at 0.1) |
| `special_forces_training_time_factor` | Division templates containing special forces add this training days coefficient |
| `marines_`, `paratroopers_`, `mountaineers_`, `rangers_special_forces_contribution_factor` | Counts battalions as `1 + value` (non-negative) toward special forces caps |
| `air_cas_present_factor`, `air_close_air_support_org_damage_factor` | CAS ground damage and org damage multiplied by `1 + value` |
| `air_superiority_bonus_in_combat` | Nations holding air superiority multiply land combat penalties on enemies by `1 + value` |
| `air_defence_factor`, `air_home_defence_factor`, `air_escort_efficiency` | Air combat: all aircraft defense multiplied by `1 + value`; air zones over domestic states add home defense; fighter attack multiplied by `1 + escort efficiency` |
| `air_strategic_bomber_night_penalty` | Adds to night penalty for strategic bomber wings |
| `tech_air_damage_factor` | Enemy anti-air building damage against domestic planes multiplied by `1 + value` |
| `air_manpower_requirement_factor` | Air wing manpower requirements multiplied by `1 + value` |
| `navy_weather_penalty` | Sums with `naval_weather_penalty_factor` for combined naval weather penalties |

Unconnected: `army_attack_speed_factor` (lacks attack speed), `army_armor_speed_factor`, `army_retreat_speed_factor`, `army_org`, `max_training`, `max_commander_army_size`, `coordination_bonus`; air `air_power_projection_factor`, `air_volunteer_cap`, `air_wing_xp_loss_when_killed_factor`, `air_untrained_pilots_penalty_factor`, `rocket_attack_factor`, `railway_gun_bombardment_factor`; naval carrier capacity/traffic, supply, morale, accidents, pride of the fleet, casualties, starting ships, enemy retreat chances, admiral starting levels.

<a id="unit-medals"></a>
### Seventh Batch: Medals, Night Naval Combat, Pride of the Fleet, and Other Mechanisms (Engine Rules, Save v225, 2026-11-08)

Numeric rules are custom; semantics follow hoi4doc.dev descriptions.

| Item | Rule |
| --- | --- |
| Unit Medals (`unit-medals`) | Reads `common/unit_medals`: costs (CP), officer XP, eligible original tags (expands `should_have_*_medals_trigger`), `unit_modifiers` for `army_attack_factor`, `army_defence_factor`, `breakthrough_factor`, `army_strength_factor`. Command `CountryCommand::AwardMedal` spends CP (multiplied by `1 + grant_medal_cost_factor`) to award a division a medal, max 3 medals per division, no duplicates, granting officer XP to commanders. Combat-veteran divisions daily evaluate `automatic_grant_medal_chance` via fixed hashes to automatically receive the nation's first eligible medal. Medal bonuses multiply `1 + unit_medal_effectiveness`, applied to attack, defense, breakthrough, and strength damage in combat. Saves persist medals per division (v225). Unused: ship bonuses, `one_time_effect`, org/morale/supply/xp loss/entrenchment bonuses. |
| Night Naval Combat | When sea zones are at night, ship hit chances multiply `1 − 0.25 + naval_night_attack` (0 to 2); carrier night deck traffic adds `carrier_night_traffic` |
| Pride of the Fleet | The highest-experience capital ship per nation per side (ties broken by lower ID) acts as Pride of the Fleet; while in combat, friendly ships of that nation multiply damage by `1 + naval_has_potf_in_combat_attack` and defense by `1 + naval_has_potf_in_combat_defense` |
| Air Experience | `air_wing_xp_loss_when_killed_factor` multiplies experience lost with shot-down pilots; `air_untrained_pilots_penalty_factor` multiplies penalties for wing experience levels 0 and 1 |
| Army / Carrier / Navy | `army_armor_speed_factor` armor and cavalry march speed; `army_attack_speed_factor` attacker damage (averaged across attacking division nations); `carrier_capacity_penalty_reduction` reduces deck overload penalties, `carrier_traffic` increases deck sortie capacity; `naval_morale` multiplies naval organization recovery |
| Lend-Lease and Other | `autonomy_gain_ll_to_overlord` (adds), `_factor` (multiplies), `autonomy_gain_ll_to_subject_factor`; `field_officer_promotion_penalty` division experience loss percentage when promoting marshals; `disabled_ideas` > 0 blocks manual law/advisor changes; `ai_desired_divisions_factor` < 0 restricts AI recruitment to that ratio of days (≥ 0 remains 1 division/day) |

~69 modifiers remain unconnected (list in `target/validation/engine-rules2/left4.txt`); mostly lacking mechanisms (naval supply/accidents/casualties, air volunteers, power projection, missile attacks, recruiting enemy/occupied operatives) or noted as unknown purpose on wikis (`subversive_activites_*`).

### Eighth Batch: Organization, Training, Building Repairs, AI, Naval Supply, and Weekly War Support (Engine Rules, Save v226, 2026-11-08)

| Item | Rule |
| --- | --- |
| `army_org` | Division organization damage received divided by `1 + army_org / 60` |
| `max_training` | Division training tier XP requirements multiplied by `1 + value` (dividing XP by `1 + value` before checking tiers) |
| `special_forces_doctrine_cost_factor` | Special forces track (`special_forces*`) sub-doctrine XP costs add this factor |
| `industry_free_repair_factor` | Automated building repairs: damaged states repair 1 level of civilian factory (or military factory) every `30 ÷ (1 + value)` days |
| `ai_badass_factor`, `ai_focus_aggressive_factor` | During war goal selection, target strength is multiplied by `1 + ai_badass_factor`; AI aggressiveness multiplied by `1 + ai_focus_aggressive_factor` |
| `underway_replenishment_range`, `underway_replenishment_convoy_cost` | Naval replenishment range factor adds this value; required convoys multiplied by `1 + value` |
| `naval_accidents_chance` | Nations with values > 0 suffer accidents on available ships with `1% × value` daily probability (fixed hash), losing 10% HP |
| `naval_enemy_retreat_chance` | Enemy ship retreat chance factor adds this value (averaged across enemy ship owners) |
| `navy_capital_ship_attack_factor_against` | Ship damage against capital ships multiplied by `1 + value` |
| Recruit Naval Leaders | Command `CountryCommand::RecruitNavyLeader` spends 20 PP (multiplied by `1 + navy_leader_cost_factor + military_leader_cost_factor`); level 1 adds `navy_leader_start_level`, attack/defense/maneuver add corresponding `start_*_level` |
| `weekly_bombing_war_support`, `weekly_convoys_war_support` | Adjusts war support weekly using bombing damage received (per 500 points, max 5 units) and convoys lost (per 10 convoys, max 5 units) multiplied by modifiers; weekly counters saved in v226 |

Wiki verification additions: Preferred tactics cost one-time 20 CP; coordination ratio is 35% + coordination × (1 + initiative), capped at 90%; commanders effectively command 24 divisions; division templates allow max 5 columns, 5 battalions per column; insurrection intervention requires 50% world tension; annexing subjects costs 300 PP; base fuel storage 50,000, infrastructure adds 1,500/level, fuel silos add 100,000/level.

### Ninth Batch: Coordination, Commander Capacity, AI Calling Allies, Annexing Subjects, Night Carrier Traffic (Engine Rules, 2026-11-08)

Rules reference paradoxwikis.com (land combat, commanders, diplomacy, subjects, naval combat); numeric values are custom.

| Item | Rule |
| --- | --- |
| `coordination_bonus` | Attackers focus this ratio (0 to 0.9) of firepower on single priority targets (highest threat), distributing remainders normally; value 0 matches legacy behavior |
| `max_commander_army_size` | Commander division capacity is 24 plus this value; bonuses scale down proportionally when exceeded, reaching 0 at double capacity |
| `ai_call_ally_desire_factor` (%) | When < 0, AI calls allies into war only in that percentage of cases (determined by date and nation hash); always calls allies when ≥ 0 |
| `annex_subject_cost_factor` | Command `CountryCommand::AnnexSubject`: Spends 300 PP (multiplied by `1 + value`) to annex subjects when autonomy reaches 0 |
| Night Carrier Traffic | Night carrier deck traffic defaults to −100%, offset by `carrier_night_traffic`; daytime unaffected |

### Tenth Batch: Power Deficit Relief, Sortie Delays, Armor, Rockets, Casualties, Wounded Generals, Retreats, Embargo Thresholds (Engine Rules, 2026-11-09)

Semantics reference scharnhorst.hagane.works and paradoxwikis.com; numeric values are custom.

| Item | Rule |
| --- | --- |
| `out_of_power_impact_factor` | Power coverage and category coverage offsets deficits toward 100% by "deficit × value" (value 0 to 1) |
| `carrier_sortie_hours_delay` | Minimum interval between carrier air sorties adds these hours (at least 1 hour) |
| `armor_factor` | Division armor multiplied by `1 + value` |
| `rocket_attack_factor` | Rocket artillery battalions add this ratio to soft and hard attack (via sub-unit modifier channels, updated when recalculating templates) |
| `navy_carrier_air_agility_factor`, `naval_strike_agility_factor` | Carrier aircraft (and naval strike planes) agility against anti-air multiplied by `1 + value`, reducing planes shot down |
| `naval_commando_raid_distance` | Naval commando raid distance adds this value |
| `navy_casualty_on_hit`, `navy_casualty_on_sink` | Ships hit lose `20% × HP loss ratio` of crew; sinking loses an additional `50%`; multiplied by `1 + value` |
| `wounded_chance_factor` | Generals in combat have `0.2% × (1 + value)` daily chance to acquire 60-day "Wounded" trait |
| `army_retreat_speed_factor` | Forced retreat org loss starts from 50%, divided by `1 + value` |
| `embargo_threshold_factor` | Embargoes require world tension of at least 100 (out of 1000) multiplied by `1 + value` |
| `peace_score_ratio_transferred_to_players` | Peace score transferred from subjects to overlords multiplied by `1 + overlord value` |

<a id="naval-supply"></a>
### Eleventh Batch: Subjects, Preferred Tactics, Trade Opinion, Power Projection, Silos, Naval Supply, Staged Engagement (Engine Rules, Save v227, 2026-11-09)

Rules reference paradoxwikis.com and scharnhorst.hagane.works; numeric values are custom.

| Item | Rule |
| --- | --- |
| `autonomy_manpower_share_from_subjects` | When recruiting colonial divisions from subject templates, subject manpower share multiplied by `1 + overlord value`, bounded 0 to 1 |
| `resources_to_overlord_factor` | Resource share reserved by subjects for overlords multiplied by `1 + subject value` |
| Preferred Tactics | Command `CountryCommand::SetPreferredTactic`: Selects an unlocked non-assault/counter/tactical-withdrawal tactic, costing 20 CP plus `choose_preferred_tactics_cost`; increases selection weight by ×1.25; costs incurred on re-selection; saved in v227 |
| `civil_war_involvement_tension` | Declaring war on nations in civil war (when attacker is not in civil war) generates 30 (out of 1000) world tension plus `1000 × value` |
| `faction_trade_opinion_factor` | AI alliance scores add trade factories × 0.05 (max 0.5); multiplied by `1 + average of both nations` when in same faction |
| `air_power_projection_factor` | Each aircraft grants 0.002 faction influence, multiplied by `1 + value` |
| `max_fuel_building` | Fuel silos provide 100k capacity per level, oil storage ceiling adds `1000 × value` |
| Naval Supply | Available naval bases grant `8 + 3 × (level − 1)` (level 1 is 8, level 10 is 35); `floating_harbor_supply` adds fixed values; each available ship requires 1, multiplied by `1 + naval_supply_consumption_factor`; supply ratio determines org recovery from 50% (unsupplied) to 100% |
| `ships_at_battle_start` | In the first hour of combat, only `1 + value` ratio of ships (lower IDs first, at least 1 ship) engage per side, with remainders joining in subsequent hours |

Unimplemented: Air volunteers (wiki: 20 planes per 100 planes, plus 20 per destination airbase level; requires transfer ledgers), railway guns (equipment defined in data, requires independent production and bombardment systems), exile factory donations (formulas absent on wiki).

<a id="targeted-economy"></a>
### Twelfth Batch: Exile Donations, Daily Legitimacy, Targeted Economy, and Trade Costs (Engine Rules, 2026-11-09)

Rules reference scharnhorst.hagane.works modifiers, `common/decisions/_exiled_governments_decisions.txt`, and ideas/decisions utilizing these modifiers.

| Item | Rule |
| --- | --- |
| `targeted_legitimacy_daily` | Foreign ideas, active generic decisions, and selected targeted decisions toward an exile add this value daily to its legitimacy (can be negative) |
| `industrial_factory_donations`, `military_factory_donations`, `dockyard_donations` | Hosts with exiles receive additional civilian factories, military factories, and dockyards beyond legitimacy proportions (+1/+1 used in diaspora donations) |
| `cic_to_target_factor`, `mic_to_target_factor` | Targeted modifiers (`tag = target`) in ideas or decisions transfer this proportion of civilian / military factories to targets, sharing subject-to-overlord paths; total surrendered per source capped at 100% |
| `extra_trade_to_target_factor`, `trade_cost_for_target_factor` | Targets receive overlord trade treatment: purchasing reserved resources with fewer factories per unit; subject tiers and targeted conditions sum per buyer, minimum cost factor −0.9. Source reserved shares use largest extra condition granted to any buyer; each buyer consumes remainders proportionally by "own extra ÷ max extra" (floored); buyers with cost conditions but no extra conditions cannot access reserves |
| `resource_trade_cost_bonus_per_factory` (absolute) | Buyers exchange this many fewer units per trade factory (exchanging at least 1) |

Unimplemented: Air volunteers, railway guns (separate batch), absolute interpretations of `cic_to_target_factor` (treated uniformly as ratios), `faction_subject_contribution_gain` (marked unverified on wiki).
