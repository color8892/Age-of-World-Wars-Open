<a id="裝備設計與配發"></a>

# Equipment, Design and Issuance

<a id="license-engine-rules"></a>

## Equipment and Licensing Engine Rules (2026-10-26)

The following are self-designed engine rules and do not claim to be equivalent to the original game.

<a id="conversion-upgrade-cost"></a>

- **Upgrade surcharge on conversion**: for tank conversions within the same chassis, the cost formula is unchanged (chassis cost × `BASE_LAND_EQUIPMENT_CONVERSION_IC_COST_FACTOR` + new module cost + removal fee, then multiplied by the cost multiplier). In addition, each level an upgrade item is raised adds that upgrade's `build_cost_ic` from `add_stats`; downgrades are free. Changing only the upgrade level also counts as one conversion.
- **Aircraft conversion**: connected to the regular production line and the aircraft physical-stock ledger; uses the approved 0.9 airframe factor and the existing module replacement / removal fees. For full admission, source and batch rules, see [Aircraft conversion](#aircraft-conversion).
- **Re-licensing**: see the sub-licensing rule in [licence acceptance](#licence-acceptance-rule).
- **Comparison basis for the technology-year gap**: the newest year, among equipment of the same prototype, unlocked by technologies the buyer has researched; if there is none, 1936. The gap looks only at years, so choosing between models of the same year does not change the result.
- **AI licence acceptance**: an integer score of named terms against a threshold; see [licence acceptance](#licence-acceptance-rule).
- **Cost and duration**: civilian factory cost per month = (`BASE_LICENSE_IC_COST` + `LICENSE_IC_COST_YEAR_INCREASE` × years between the model year and 1936) × cost factor; the licence stays active for at least `MIN_LICENSE_ACTIVE_DAYS` (30) days, after which the seller may cancel.

<a id="licence-acceptance-rule"></a>

## Licence Acceptance (engine rule, 2026-11-28)

An AI licensor answers a production-access request, or a request for a named model, the day after it is made (`relations.rs::tick_license_replies`). It scores the request with the terms below (`crates/sim-economy/src/license_acceptance.rs::licence_acceptance`). This is a self-designed engine rule; it does not claim to match the original game.

Hard gates come before any score. Both countries must be alive, distinct and not at war, and the `allow_licensing` game rule must allow the pair. A model request also needs production access and a source that can be frozen now (researched or authored by the seller, not obsolete, and allowed by `can_license`). A request that fails a gate is refused without a score.

| Term | Input | Weight | Weight source | Rounding to an integer |
| --- | --- | --- | --- | --- |
| Opinion | The seller's opinion of the buyer (live opinion total, in thousandths) | `LICENSE_ACCEPTANCE_OPINION_FACTOR` | Define (0.4 in the local content) | Opinion × factor, computed exactly, truncated toward zero |
| Relation modifier | The `ai_license_acceptance` of the buyer's relation modifiers towards the seller (`relation_license_modifier_raw`, read live) | 1 | Fixed: the modifier is already in score points | Exact script-number sum, truncated toward zero |
| Subject | The seller is a subject of the buyer; otherwise the buyer is a subject of the seller | `LICENCE_ACCEPTANCE_OVERLORD_REQUEST` = 1000; otherwise `LICENSE_ACCEPTANCE_PUPPET_BASE` | Named engine constant; define (15) | Integer. The first matching direction wins; the two never add |
| Ideology | The seller's `<buyer ruling group>_acceptance` modifiers (ideas, technologies, doctrines, advisers, leader, attaché, balance of power, dynamic modifiers, active decisions) | 1 / `LICENCE_ACCEPTANCE_IDEOLOGY_DIVISOR` = 1/5 | Named engine constant: these modifiers are written for general diplomatic acceptance | The exact sum is truncated to whole units, then divided by 5, truncating toward zero |
| Same faction | The two share a faction | `LICENSE_ACCEPTANCE_SAME_FACTION` | Define (20) | Integer |
| Technology gap | Model requests only: years the model is ahead of the buyer's newest researched model of the same archetype (1936 if none) | −(`LICENSE_ACCEPTANCE_TECH_DIFFERENCE_BASE` + `LICENSE_ACCEPTANCE_TECH_DIFFERENCE` × years) | Defines (10 and 2) | Integer. Zero when the model is not ahead (0 years). A model without a catalogue year counts as 1936, like the buyer's side, so it is never ahead. There is no cap. Access requests have no model, so the term is 0 |

- **Number handling**: `LICENSE_ACCEPTANCE_OPINION_FACTOR` is a decimal define. The engine reads its shortest decimal as a [script number](scripting.md#script-numbers), so 0.4 is exactly 0.40000. The integer defines are read by truncating the define toward zero. Relation and ideology modifiers keep their exact script numbers until each term is rounded.
- **Threshold**: the request is accepted when the total is at or above `NAI.DIPLOMATIC_ACTION_GOOD_BAD_RATIO_THRESHOLD` (1 in the local content; the loader truncates it toward zero). The total is the exact integer sum of the six rounded terms, so a term of 4.99999 counts as 4.
- **Unknown inputs**: if a term's input is unknown, the whole score is unknown and the request is refused, even when another term alone would pass. Examples: an unresolved relation condition, a source without an exact value, a custom ideology group, or an opinion weight that is not finite. A total that overflows is also unknown.
- **Sub-licensing**: diplomatic and named requests require a model the seller researched itself or a design it authored (including domestic `allow_without_tech` variants and starting ship classes in its fleet). A model it holds only through an incoming licence cannot be licensed onward on any path: an original-model licence from `create_production_license`, or a named import of that model. Designs on such a model (other than domestic `allow_without_tech` variants and own starting ship classes), named imports and their derived designs (including warships) are covered too. `create_production_license` on a base model skips the research check when no incoming licence is held so content scripts can grant starting or event licences, while still refusing onward licensing of any model held only through an incoming licence. This holds for player requests, AI replies, scripted named grants and `create_production_license` itself. All player and named sub-licensing rejections (land, air, and naval) return `Forbidden("a production license does not grant onward licensing rights")`, and the licensing panel does not list such sources. Once the holder researches the model itself, it may license it. Fees and durations are never inherited, because no onward licence exists.
- **Not modelled**: war state beyond the "not at war with each other" gate, common enemies and AI strategy weights are not terms. The rule does not judge whether the AI should make requests.


<a id="conversion-admission-20261012"></a>

## Native Conversion Eligibility and Source Stock (2026-10-12)

This batch corrects three practical points: loading and admission of the native `is_convertable` / equipment-level `can_convert_from`; conversion consumes only obsolete ordinary models or captured stock of a specified model; zero-level upgrades and default upgrades are treated as the same level. The candidate is still v174, with no new persistent field. This batch: **15 PASS / 0 FAIL / 0 ignored** (core 9 synthetic + 5 native, App 1 native); core and App GUI no-run passed. The 94 PASS below belong to the previous round's source snapshot.

`ConversionRules` keeps the default, yes / no and exact source sets separately; parent model / prototype / role derivations inherit, and child entries may explicitly override or forbid by using an empty source set. A key that is present but has the wrong shape, a wrong boolean or a duplicate key fails hard. The land quote consumes the explicit no and the source sets, and still keeps the verified modular-tank path for the same numbered module: the native modular chassis lacks `is_convertable`, so the default must not be inferred as a prohibition. For aviation, yes does not mean the engine already has a verifiable whole-aircraft conversion price; train / missile keys that are missing are not inferred as convertible.

The source eligibility basis is `PRODUCTION_LINE_CONVERT_DESC` in the installed `localisation/english/production_l_english.yml`: conversion uses obsolete or captured equipment. A new binding must be obsolete, or the country must actually hold captured units of that model; an obsolete model may be bound first and paused while stock is empty. Existing binding retries keep their original profile / partial IC; even if eligibility later disappears, they can be saved and resumed, and only obtaining new sources stops. The daily source budget, regular / captured accounting and net stock capacity share the same eligibility; active regular units no longer make fake capacity for captured conversions. Captured conversions net-increase regular stock; at full stock they pause and keep partial IC; obsolete regular conversions replace equal numbers, so they can still complete at full stock. The two lines share sources and origins conservation under the existing ledger.

Upgrade comparison skips items whose value is zero; genuine engine / armour level changes are still rejected, without fabricating IC differences. The native NProduction three land-conversion / speed parameters are also changed to present-malformed hard rejection, to avoid silently falling back to defaults on bad data. Regression covers native data, actual production, full stock, eligibility changes, shared sources, save continuation, and atomic rejection in the player picker / JSON. The bounded cases above passed as a concentrated batch; logs are in `target/validation/conversion-eligibility-v174/`, with no ignored; the App used the native world and drawing / JSON cases and did not operate the real desktop. Aircraft whole-airframe base price, upgrade conversion deltas and post-conversion reliability remain unverified.

The first concentrated fixed-point round also exposed a conversion IC boundary: when a floating-point reduced working factory is multiplied back into IC, the budget just enough to finish the last unit could round down one minimum IC unit short. The candidate now checks payment against the integer daily IC budget before reduction; only when fully paid and the completed quantity is representable does it exactly top up to the source / destination capacity limits; an insufficient budget still accumulates along the original daily progress. This is an engine rounding conservation fix; no new original formula was derived. The initial fixture field compile failure and the 7 PASS / 2 FAIL log are kept; after the fix, core 9 synthetic / 5 native and App 1 native all passed; conservation and full source-consumption assertions were not relaxed.

Licence status check: AI replies, the score terms, the threshold and sub-licensing follow the [licence acceptance](#licence-acceptance-rule) engine rule. Diplomatic FREE / BLOCKED / same ideology / same faction are checked again when a request is made and when it is answered.

Concentrated fixed-point evidence for the previous round's candidate of 2026-10-12: 94 PASS / 0 FAIL / 0 ignored; core and App GUI no-run, CLI build and one-day 1 / 24-thread consistency passed. The NOT_RUN / not-compiled records in the historical development sections below are valid only for the source they had at the time; full acceptance has not been run.

<a id="train-license-speed-20261012"></a>

## Licence Speed for Train Classification Lines (2026-10-12)

Original train models could previously be licensed, priced and provide research effects, but the Train stockpile does not belong to the land `KINDS`, so the classified military production line skipped the licence speed. Now the licence speed factor is applied only to Train lines with `design_id=0`, using the factor of the original model actually selected, sharing the native MIC base, technology-difference, non-same-faction and country / category modifiers with land forces; trains are not forced into land stockpile slots, and named lines use the existing path. When the civilian labour licence fee is zero, the military speed modifier still is not waived; once the country has researched the selected model domestically, domestic speed is restored; after cancellation the existing physical retention rules apply.

The source is the local v1.19.3 `NProduction` licence MIC define comments and the train / year data in `trains.txt`. Two new native-data regression sources were added, covering a four-year technology gap, free price, same faction, modifiers, self-development / cancellation, land-slot isolation, and actual completion of trains and remaining IC. Follow-up: the native cost / resources of the selected model: trains 1 / 2 / 3 are 70 / 50 / 105 IC, steel 1 / 1 / 2, consumed through `resolve_design`; the build cost and resource rewards are each applied once. A third regression for an already researched / licensed / cancelled model profile was added. Only the archetype-only fallback keeps the old category cost; when a known model cannot be resolved, output stops.

The syntax check passed; compilation and behavioural tests **NOT_RUN**. The subsequent model physical-stock ledger candidate has been connected to saves, losses, production, civil war and reset; re-licensing follows the [sub-licensing rule](#licence-acceptance-rule).

<a id="第三批許可費用越界原子拒絕"></a>

## Batch 3: Atomic Rejection of Out-of-Range Licence Fees

Granting or renewing old original models previously silently truncated a `cost_factor` that was finite but exceeded the representable u32 per-mille range down to the maximum value. Batch 3 changes this to reuse the checked conversion of named licences. Negative, non-finite and out-of-range factors are rejected before the fee, start date or request number is changed; legal upper bounds are still accepted. Two synthetic regressions cover granting / renewal, actual `create_production_license` original / named routing, save / load and unchanged source identity; results are in current status. This is an engine storage-representation and atomicity fix; it does not claim the original has this price cap. Anonymous exact models remain to be added; re-licensing and diplomatic acceptance follow [licence acceptance](#licence-acceptance-rule).

<a id="equipment-families"></a>

## Independent Ground Equipment Families

Anti-tank guns, anti-aircraft guns, rocket artillery and mechanised equipment now each have independent stockpiles. Ordinary artillery cannot replenish anti-tank companies, and trucks cannot substitute for mechanised equipment. Production, script rewards, training, field resupply, template conversion, garrisons, exercise attrition, combat shortfalls and captures all use a unified nine-slot array. The production list, logistics list and template model-policy page are extended in sync.

<a id="equipment-families-类型与槽位"></a>

### Types and Slots

`sim::KINDS = 9`. `EquipmentType::LAND` is ordered by stockpile; use `kit_slot()` / `stock_slot()`, and do not use the production type number directly as a stockpile index. The old aircraft and train numbers are unchanged.

| Equipment | Stockpile slot | Production / save type number |
| --- | --- | --- |
| Infantry equipment | 0 | 0 |
| Support equipment | 1 | 1 |
| Ordinary artillery | 2 | 2 |
| Tanks | 3 | 3 |
| Trucks | 4 | 4 |
| Anti-tank guns | 5 | 10 |
| Anti-aircraft guns | 6 | 11 |
| Rocket artillery | 7 | 12 |
| Mechanised equipment | 8 | 13 |

Rocket artillery and self-propelled rocket launchers belong to the same family; mechanised and amphibious mechanised belong to the same family. Named models still verify eligibility against the specific prototype the template requires; anonymous equipment does not further distinguish internal prototypes and generations. Aggregate production costs: anti-tank, anti-aircraft and rocket artillery 4 IC, mechanised 8 IC; named lines use their own design cost.

Each month the AI assigns production lines to the families that active divisions and training queues need, that have been researched, and that are short of stock, moving them out of the existing aggregate share of factories without adding factories. At most one third of the original budget is reserved (at least one factory can be split when there are two or more factories); each candidate first receives one factory; families with larger shortfalls are prioritised, and one infantry-equipment factory is kept where possible. The reserved share for named lines keeps the original rule.

<a id="equipment-families-v101-存档迁移"></a>

### v101 Save Migration

Stockpile, captured, training, garrison and division equipment-shortfall records store nine slots. New production types are appended after the old numbers; the aircraft, train and armour family fields do not change format.

When reading v100 and older saves:

- Named equipment is reclassified by prototype; quantity and model identity are kept; production lines and model policies are remapped accordingly.
- Anonymous merged stock is apportioned by the country's template requirement ratio; training and garrisons are apportioned by their own templates. A deterministic integer-remainder allocation is used, preserving the total.
- Division shortfalls are apportioned by template, deducting the share of named equipment already issued, so models still held are not recorded as missing.
- When there is no related requirement, the original slot is kept; negative numbers, excess named stock, invalid references and shortfalls are rejected.

**Old saves have no real per-family proportions for anonymous equipment; the apportionment is a migration estimate.** Tests that write the old format merge newly added families; the formal history format of this batch is v101; the later line-battalion batch formally saves as v102. In a new world, the national reserve stocks of the four categories start at zero; existing divisions hold each equipment type according to OOB template requirements and equipment ratios, with no extra national reserve added.

<a id="equipment-families-后续边界"></a>

### Follow-up Boundaries

Nine-slot stockpiles are still not the complete original equipment system. Anonymous sources, generation identification, full lend-lease and other service requirements remain limited; named aircraft and ships already have their own ledgers.

The twelve new line-battalion arms of v162 use this nine-slot convention: modern / amphibious tanks and self-propelled anti-aircraft etc. all occupy the tank slot; a single new chassis also issues per family by named model; amphibious mechanised and ordinary mechanised share the mechanised slot, and since anonymous units cannot prove which prototype they are, anonymous issue of amphibious mechanised remains approximate. The quantity, fuel and attributes of each arm are read from its own `common/units` `need` and prototype, rather than forcing non-existent armoured cars or special vehicles onto ordinary tanks. For identity and save thresholds see [Land line-battalion family extension](land.md#line-battalions-families).

The v163 [super-heavy armour support company](land.md#super-heavy-support) uses tank slot 3, but `common/units/super_heavy_armor.txt` explicitly requires 20 `super_heavy_tank_chassis`. Training, refit, shortfall replacement and combat model reads use the existing named per-family ledger: heavy chassis and anonymous tanks without chassis identity cannot fill this requirement. `super_heavy_tank_chassis_1` in `common/units/equipment/tank_chassis.txt` is the corresponding named family; fuel is settled according to the actual equipment attributes of that model and the share already issued, with no separate stockpile dimension or fixed fuel value for the unit.

<a id="equipment-eligibility"></a>

## Equipment Compatibility and Waiting for Named Models

Named army equipment is now filtered by the equipment family of the original unit `need`, not just by the nine stockpile categories. The original file `common/units/light_armor.txt` requires `light_tank_chassis = 60` for the light armoured battalion; named medium and heavy chassis cannot be issued to it merely because they share the Tanks category.

<a id="equipment-eligibility-配发与型号策略"></a>

### Issue and Model Policy

```text
equipment-policy TEMPLATE tanks DESIGN on prefer
equipment-policy TEMPLATE tanks DESIGN on only
equipment-policies
```

`prefer` takes the named model first and falls back to anonymous equipment or other compatible models when short. `only` issues only the named model in that category; when stock is short, it waits. Omitting the last parameter still means `prefer`, for compatibility with the earlier command. `none` clears the policy. Foreign equipment is still limited by the template's foreign-equipment switch.

Training, replenishment, AI recruitment and conversion share the compatibility filter. Excluded named equipment is neither counted as available nor consumed; its category counts and model records remain in the original pool. The reinforcement phase uses the same filter to calculate available quantity, so strength is not raised without deducting the equipment actually used. Non-armoured anonymous equipment continues to be handled by category. In this batch, explicit conversion, player armour training and field personnel / equipment replenishment accept only named models with provable families; anonymous Tanks cannot be guessed as a new chassis family. The original single-family anonymous aggregate recruitment path for AI is unchanged.

Strict-model training entries must actually obtain the required model before they can deploy. Entries that already received anonymous equipment are returned by batch; here `off` stops automatic re-equipping of field divisions and cannot allow training entries that do not meet `only` to deploy. When the old equipment of a training queue is returned, it goes back to stock and total holdings are kept.

When batch conversion targets a template with `only` set, the target model is checked even if the two templates have the same category requirements. An existing target model is kept, and other equipment is returned; the shortfall claims available named models, and the part still missing is recorded as an equipment shortfall and then waits for that model daily. Existing divisions' models are not destroyed immediately merely by changing policy; `on` still changes existing equipment through daily batched re-equipping.

Automatic re-equipping only iterates over divisions that actually have automatic policies set, avoiding a linear lookup over every division in the world. Named-equipment attributes in hourly combat accept only models that match the current template.

After editing a template, model policies that are no longer compatible with it are cleared, to avoid leaving strict tank policies behind after a tank battalion is deleted, which would make new saves unreadable. Policies of other templates are unchanged.

<a id="equipment-eligibility-存档"></a>

### Saves

Saves are upgraded to **v71**, adding the strict-mode flag for policies. A v70 policy is read as `prefer`; older saves still have an empty policy; existing stock and division model records are kept. Older builds cannot read the new save; use the latest fast build.

<a id="equipment-eligibility-范围限制"></a>

### Scope Limits

Named army equipment is filtered by original `need` family and template policies, supporting multi-model ordering and disabling. Anonymous stock lacks family and generation sources, so chassis cannot be strictly distinguished. Old saves that were not refitted keep incompatible allocation records, and their attributes do not participate in named weighting. Explicit conversion returns incompatible physical units and saves a shortfall that can be filled daily; experience weighting, delivery speed and full anonymous sourcing remain boundaries noted below.

<a id="equipment-readiness"></a>

## Independent Equipment Shortfalls

Adds a dedicated equipment-loss ledger, so that a full-strength division can be short of equipment and replenish it from stock, instead of having to create a manpower-strength gap.
This is the prerequisite batch for exercise reliability attrition. This batch does not enable automatic exercise attrition; ordinary combat casualties continue to use the old strength proxy.

<a id="equipment-readiness-数量与补充"></a>

### Quantity and Replenishment

- Each division records nine categories of extra shortfall and the corresponding personnel strength; named stock remains a subset of the category totals.
- Required quantity follows the original template and current strength; mixed armour is rounded per family and then summed.
  Actual holdings = required quantity minus independent shortfall. Units without shortfall records keep the old inference method.
- The equipment-loss interface deducts only equipment actually present; named losses keep the model boundary; when no named model is specified, anonymous units are lost first, then by fixed model ID.
  It does not deduct national stock, manpower, unit experience or personnel strength.
- Daily reinforcement is processed after the existing personnel replenishment, sorted stably by template priority and division ID.
  A shortfall can be refilled when the division is at full strength and national manpower is zero; it is still subject to supply cut-off, foreign-equipment permission, model fit and the strict-specified policy.
- The daily per-category cap for independent reinforcement follows the full-establishment equipment ratio of `REINFORCE_PER_DAY`, with a minimum of one unit; this is the current engine's rate approximation.
  In this batch, shortfall handling is a small serial set; with no shortfall it returns immediately, and no extra round of equipment allocation is added across the whole world.
- Mixed armour only refills missing families; it does not substitute total Tanks or other families, and category-level strict tank policies are still unsupported.

Personnel casualties shrink independent shortfalls proportionally; personnel recovery does not enlarge old shortfalls. Named physical units additionally follow the existing proportional casualty logic, and damaged models are not deducted twice. Equipment replacement only returns equipment still on hand; if the refit pre-check fails, the shortfall and resources are kept; after a successful refit, the shortfall is rebuilt according to the new requirement, and only the part actually received is eliminated, while the rest continues to be filled daily. Destroyed equipment is not returned to stock or captured as complete equipment.
The `equipment_need_breakdown` used by production AI also counts the independent shortfalls of full-strength divisions; existing rifle / artillery script quantity queries deduct damaged units.
Surrender allocation counts by remaining category holdings; this batch adds no named-model allocation semantics for surrenders.

<a id="equipment-readiness-战斗与查询"></a>

### Combat and Queries

Combat attributes are computed from actual equipment contributions; unnamed independent shortfalls also enter the daily combat snapshot.
After a model is destroyed, the vacancy is not filled with a representative model; mixed armour is computed from the remaining equipment of each family.
The existing combat scaling by personnel strength is retained. Armour, armour-piercing and other statistics are still synthesised from current template attributes; it does not claim to have completed all original equipment-deficit modifiers, fuel delivery, or the per-category independent strength UI.

`division-equipment ID` keeps the named list and shows the nine categories as `held/required` and `equipment-only missing`.
`division-stats ID` reflects equipment contribution after the shortfall; the existing strength field is still the old personnel / combat-casualty proxy, and the CLI's 100% strength cannot be taken as proof of adequate equipment.

`World::division_movement_inputs(ID)` is an independent read-only speed-input query: it reads only the division's issued ledger entries with their real models and original quantities, and lists the prototype, template adaptation, the raw `Option` speed after model resolution, the frozen MIO bonus, the historical and current holding-country instant equipment bonuses, and the results of the existing equipment-attribute helper. Foreign models are resolved by global ID; national-stock models not issued to the division, and research representative models or future model bonuses, do not substitute for physical units. Known models without `maximum_speed` keep `None`, not zero or 4; unresolved IDs still show quantity and unknown attributes. The nine-category shortfalls are listed separately; anonymous quantity is computed as current holdings minus named units and is not assigned any speed; an unclassifiable named ID leaves the anonymous remainder unknown. Named units above requirement are shown separately; the query does not trim, return to stock or delete old template-incompatible records. The installed data's truck_1 obtains 10 through the truck_0 parent chain, not the prototype's 12; a real-data fixture verifies this parent chain and the actual mixed-issue consumption. The model-input and battalion family matching do not constitute the original whole-division speed algorithm; shortfall / floor / minimum-value aggregation and per-battalion physical attribution are still pending verification; no new persistent field or CLI / GUI entry was added.

<a id="equipment-readiness-存档"></a>

### Saves

The format is raised to **v76**, appending the sorted shortfall vector after the old world payload.
v73 / v74 / v75 continue to load, with no independent shortfalls; old save files are not modified.
Rejects duplicate division IDs, orphan divisions, illegal strength, negative values, shortfalls exceeding template needs, or shortfalls contradicting named physical holdings.
A world with shortfalls is refused when written as v75 or below, to avoid silently losing state. The checksum includes shortfalls; when there are no shortfalls, no extra hash item is added.

The fixed empty-shortfall fixture is 11,024 bytes; the v76 header, the old fixed payload and the trailing 4-byte empty vector are all protected by tests.
The earlier A2b batch updated fixed values for old simulation results; B3b keeps these current old-format fixed values and only adjusts the assertions for the new header and new empty vector.

<a id="equipment-readiness-验收与剩余工作"></a>

### Acceptance and Remaining Work

Still missing: full recruitment-queue training, general environmental attrition, the original proportion of combat personnel losses, and the complete GUI strength bar. Current exercise attrition is described in the reliability and exercise sections of this page.

<a id="equipment-refit"></a>

## Equipment Issue, Re-equipping and Conversion

This document records the v70 batch and its validation at that time. Later additions include [equipment adaptation](equipment.md#equipment-eligibility), [armour roles](land.md#armor-roles), [mixed armour](land.md#mixed-armor) and [exercise attrition](equipment.md#exercise-attrition); the versions, executables and later gaps below must be understood in the context of that batch. For current gaps see the [comparison report](data.md#historical-inventory).

This document records the v70 batch. The later v71 added equipment-family filtering and waiting for named models; for current scope and validation see [equipment compatibility](equipment.md#equipment-eligibility).

The v70 batch connected template-level model preferences, daily batched re-equipping, and template conversion constrained by materials. The current progressive shortfall conversion is in the update below; do not treat the historical acceptance as current semantics.

<a id="equipment-refit-cli-操作"></a>

### CLI Operations

```text
templates
designs
equipment-policies
equipment-policy 2 tanks 1 on
convert 2 0,1
division-equipment 0
division-stats 0
```

The template, design and division numbers in the examples must be chosen from your own lists. `equipment-policy TEMPLATE KIND DESIGN|none on|off` sets the preferred model for one army category. Categories are `infantry/support/artillery/tanks/motorized`; `none` clears that category's preference. `off` keeps the preferred choice for new issues but stops automatic replacement of existing equipment.

Preference is not a whitelist: training, field replenishment, AI recruitment and conversion take the named model first; when short, they fall back to anonymous and other model stock. Foreign models require the template to allow foreign equipment, and capture-pool consumption is still controlled by that switch. Policies are saved by owning country and stable template ID; deleting a template removes its policy, and swapping delete indices does not transfer a policy to another template.

Automatic re-equipping runs after daily reinforcement; only divisions with supply and located in provinces controlled by the home country can be re-equipped; template priority and division ID determine the order. The per-division, per-category batch cap reads `NMilitary.EQUIPMENT_UPGRADE_CHUNK_MAX_SIZE` (10 in the local original data). This only borrows the original batch cap; update frequency and full delivery speed remain an approximation of the current engine.

Each new piece of equipment replaces one old piece; category total stock does not increase or decrease from nothing. Old named models are returned with their IDs kept; foreign designs go back to the capture pool; equipment without a model returns to ordinary stock under the existing rules. An already-existing target model is not treated as old equipment to be replaced, so re-equipping can continue until complete.

<a id="equipment-refit-改编与取消训练"></a>

### Conversion and Cancelling Training

`convert TEMPLATE DIVS` first checks, for the whole batch, ownership, sea / raid occupation, special-forces caps and return-stock capacity; an illegal batch changes no stock, personnel, models or experience, and duplicate division IDs are processed only once. A legal conversion switches the template immediately and keeps actual personnel; expansion lowers personnel strength, and surplus personnel and integer remainders return to the manpower pool. Compatible and policy-permitted named physical units are kept first; incompatible and excess parts are returned by model to the domestic / captured pools. The new requirement first claims currently available equipment; the missing part is written into the existing equipment-shortfall ledger and then filled daily; a shortage of stock or manpower does not by itself reject a legal conversion.

Editing an existing template also settles the same way for divisions using it. Training entries keep compatible equipment; when personnel requirements change, the manpower reservations held domestically and by subject states are each returned in full, and the entries revert to waiting for new manpower reservations, avoiding negative numbers drawn from an insufficient manpower pool. A change in equipment or branch requirements rechecks the training time. Armour training first returns unknown-family, disabled or incompatible old physical units, then claims the missing named families, avoiding a double count where an anonymous full amount and a named full amount both exist. On cancellation, only the equipment actually claimed and the personnel reservations still existing are returned. Foreign named equipment returns to the capture pool after training is cancelled. When capacity is insufficient, the training entry is retained and cancellation is not forced by truncating quantities.

A garrison template in use does not accept equipment-requirement changes; garrison arrangements must be adjusted first, and the garrison's internal models are still unrecorded. The true generation and source of ordinary anonymous equipment are not yet tracked; existing division holdings are still inferred from template and strength ratios.

<a id="equipment-refit-progressive"></a>

### Progressive Reinforcement and Experience Sources

Personnel replenishment is charged by the integer difference of cumulative old / new requirement, rather than by rounding each day's increment independently; armour is charged by the cumulative difference of each original `need` family. Existing equipment shortfalls are filled separately by the shortfall stage and are not repurchased by personnel replenishment. Experience is diluted, by integer rounding of `old experience × old personnel / new personnel`, only when new recruits are actually received from the manpower pool; pure equipment replenishment, shortage waiting and repeated selection of the same template do not reduce experience. Pure renaming or moving a battalion of the same kind keeps personnel strength, avoiding repeated rounding that loses men. Surviving divisions below the old 5% threshold are kept and are not deleted automatically by legal expansion.

The local `common/defines/00_defines.lua:1116–1117` explicitly gives `BATALION_NOT_CHANGED_EXPERIENCE_DROP = 0.0` and `BATALION_CHANGED_EXPERIENCE_DROP = 0.5` (the original key keeps the BATALION spelling); the unit `common/units` `manpower` and `need` give the actual personnel and equipment-family requirements. On conversion, matching branches and quantities are paired, and the two penalties are combined by the old branch manpower weights; new empty slots wait for dilution until new recruits actually enlist. Public data does not give the full weighting formula of the original executable; the old manpower weighting, new-recruit proportional dilution and integer-remainder return are explicit approximations of this engine and cannot be used to claim full restoration of the original experience algorithm. The daily reinforcement rate reuses existing engine constants; there is not yet an original transport / delivery process.

This group reuses personnel strength, experience, named issue and independent equipment shortfalls; no new save field is added. 11 new fixtures and 8 revised old fixtures have been written, covering personnel / equipment conservation, shortage waiting, family retention, strict models, atomic illegal batches, experience, subject-state reservations, low manpower, preview, no double counting in training and save readback. As requested by the user these are **NOT_RUN**, deferred to unified validation after all functions are complete. The historical v70 result of "whole-batch rejection on shortage" describes only the old behaviour.

<a id="equipment-refit-存档与验证"></a>

### Saves and Validation

Saves are upgraded to **v70**, adding template model policies. Model stock, allocations and other state of v69 and earlier saves are kept, and the policy is initialised as empty. New saves must be read with the new program from this batch. The synthetic save is 10,977 bytes, fixed hash `0x47871879cb53fdc4`; the independent assertions for v65 / v67 / v68 / v69 are retained.

The historical v70 tests cover round-trip conservation of conversion, duplicate IDs, whole-batch rejection on insufficient stock, completion of batched re-equipping and replacement by a second model, preferential issue and clearing, template-edit synchronisation of training and manpower, foreign-equipment cancellation and the foreign switch, v70 readback and v69 migration, and a real-data simulation with automatic re-equipping at 1 / 4 threads.

<a id="equipment-refit-后续缺口"></a>

### Follow-up Gaps

The current version supports nine slots, family adaptation, multi-model policies and the GUI. Progressive conversion with shortages, inclusion of actual new recruits diluting experience and the penalty for changing branch are connected; the original full delivery speed, per-battalion losses and the sources of anonymous physical units are still not restored. The division designer's upper right in v158 now consumes the existing read-only conversion preview, showing the number of surviving divisions using that template, the full-strength personnel shortfall, the actual manpower returned, the experience retention ratio for branch conversion, and the number of training manpower reservations reset. The retention of branch experience is shown separately from the later dilution by actual new recruits; a shortage does not promise immediate full strength. A new template has no old-division conversion preview, so an uncomputable preview is not shown as zero. The two new GUI fixtures remain **NOT_RUN**, awaiting final unified validation.

<a id="equipment-priority"></a>

## Template Equipment: Per-Model Priority Order and Blacklist

The original template designer can rank models in priority order for each equipment category and forbid certain models from being issued to that template. The engine's original model policy was one preferred model per (country, template, equipment category) plus a strict / automatic switch (see [Template equipment model settings GUI](equipment.md#gui-template-model-policies)); this batch extends it to a priority list plus a blacklist.

<a id="equipment-priority-规则"></a>

### Rules

- **Priority order**: `design` (first place) plus `more` (the following places) in `EquipmentPolicy`, issued in order. In non-strict mode, once the listed models are used up, supplementation comes from other permitted models and anonymous stock; strict mode issues only the listed models and waits when short.
- **Blacklist**: models in `blocked` are never issued to that template, even if in stock. The blacklist can exist alone (`design = 0`, with no preferred model).
- The same model cannot appear in both the priority list and the blacklist, nor appear twice; every model must be a complete design compatible with that template; foreign designs in the priority list require the template to allow foreign equipment; strict mode requires at least one model; for mixed-armour templates, the tank category is still allocated by armour family and does not accept category-level policy. When both lists are empty, the policy is cleared.
- Scope: new division training equipment draw, reinforcement, shortfall replacement (readiness), template conversion (`retool`), availability estimation, and automatic re-equipping (`upgrade_equipment` / training queue). Automatic re-equipping claims in list order, and models already held within the list are not replaced.
- After a template change (`clear_incompatible_equipment_policies`), models that are no longer compatible are removed from both lists; the first still-compatible model becomes first; the policy is deleted only when both lists are empty. Previously the entire policy was deleted as soon as the preferred model became incompatible.
- The old single-model interfaces (`set_equipment_policy`, `SetTemplateEquipmentPolicy` command) change only the first model and keep the existing blacklist.

<a id="equipment-priority-接口"></a>

### Interfaces

- Backend: `World::set_equipment_priority(country, template, category, &priority list, &blacklist, automatic, strict)`; `World::policy_allowed(country, template, category)` returns the available models after deducting the blacklist.
- Command: `Command::Army(ArmyCommand::SetTemplateEquipmentPriority { owner, index, expected, kind, order, blocked, automatic, strict })`, which, like the old command, first checks that the template has not been replaced.
- CLI: `equipment-priority template equipment-category priority-list blacklist [on|off] [prefer|only]`, where the list is comma-separated design numbers, or `none`; `equipment-policies` now also lists the following models and the blacklist.
- GUI: the equipment model page is connected to multi-model priority, move up / down, remove priority, disable / restore, the strict list and draft application; see [GUI continuation](equipment.md#gui-template-model-policies). This adds no save version and does not change the issue algorithm.

<a id="equipment-priority-存档"></a>

### Saves

v108 appends `more` and `blocked` lists after each policy; saves of v107 and earlier are read with both empty. When written by the old version, only the first model is kept. The checksum folds these lists in only when they are non-empty. The decision cooldown also occupies v107 (Codex's parallel batch); the two batches do not affect each other.

<a id="equipment-priority-边界"></a>

### Boundaries

- Automatic re-equipping does not replace a held lower-priority model with a higher-priority model from the list; it only fills up the quantity of in-list models.
- Blacklisted models already held are not actively recovered; they are simply no longer newly issued.
- Per-family model policies for mixed armour are still unsupported.

<a id="named-equipment-inventory"></a>

## Army Equipment Model Stockpile and Allocation

This batch continues from design registration to actual equipment quantities. Named army models now enter stockpile, training, deployment, unit reinforcement, loss and capture records; afterwards they are connected to [actual model-weighted combat attributes](equipment.md#named-equipment-combat). This document keeps the acceptance record of the stockpile batch.

<a id="named-equipment-inventory-数量与流转"></a>

### Quantity and Flow

Model quantity is a subset of the existing category totals and is not stacked as an extra copy of equipment. Ordinary production, old saves and unnamed rewards are still handled by category; named production records real delivered quantity. When category stock is insufficient, reaches the integer capacity cap, or a model is moved out of stock, model records and totals stay consistent.

Reinforcement and training first use old stock without a model tag, and then use named stock by design ID; original priority, supply and the foreign-equipment switch are kept. Old designs whose production has ended can still consume stock; production does not need to be re-enabled.

Training entries record the models obtained; completing training transfers the records to the new division, and cancelling training returns the models with the equipment. New entries of an expanded training queue start from empty stock and do not copy equipment already obtained by a previous entry.

Field unit reinforcement records the models actually obtained. At day's end the model is deducted in proportion to the division's strength decline; a destroyed division removes its records; the capturable portion enters the winner's named capture pool, and using that pool still requires the template to allow foreign equipment. A cross-national design ID keeps its original design source; the destruction of the source country does not cause existing equipment to lose its registration.

When a civil war splits a country's stock, ordinary and captured models each stay in their original pool and split along with the corresponding category totals; integer remainders are apportioned by share, with equal remainders ordered by design ID, and the model count on each side is limited to not exceed the respective category total. When the losing side is inherited by the winner of the same civil war, the two pools are merged separately; the creator country and design ID of old models are unchanged. Divisions already issued equipment are still held by their global division ID and change hands with the division, rather than being copied once more from the national depot; the foreign-equipment switch of templates keeps its original value.

Dynamically duplicated national research and templates immediately rebuild production-line resource costs and template combat caches after completion; when the winner inherits the loser's unique templates, the winner's cache is also refreshed immediately. These values can be rebuilt from persistent data, no new save field is added, and first production and combat before and after saving use the same basis.

<a id="named-equipment-inventory-原版奖励修复"></a>

### Restoring Original Rewards

`add_equipment` / `add_equipment_to_stockpile` no longer automatically treat unclassifiable types as infantry equipment. Tank chassis, infantry equipment, artillery and motorised definitions are resolved by category; name rewards support `type`, `version_name`, `producer` / `creator`, `amount`. If a named reward cannot find the specified design or source country, stock is not modified and the reward enters the script audit.

Named removal reduces only that model's existing quantity and does not delete other stock of the same category. Unnamed negative rewards take stock by category and simultaneously deduct the model records of the consumed units.

<a id="named-equipment-inventory-cli"></a>

### CLI

```text
equipment
training
division-equipment 1172
```

`equipment` shows category totals, named stock / capture pool, and the division IDs of this country that carry model records. `training` shows the number of models issued to each training entry; `division-equipment ID` views the models of a specified division of this country. IDs follow the current save query. No named record means equipment is still recorded by the old category model; it does not mean the division has no equipment.

<a id="named-equipment-inventory-存档与验证"></a>

### Saves and Validation

Saves are upgraded to **v69**, storing named stock, capture pool, training equipment and division allocation records. Saves of v68 and earlier are initialised as empty; original category quantities, designs and production lines are kept, and old equipment is not attributed to a design out of thin air. The new state is included in ordered validation; loading rejects duplicate or non-existent design references, illegal quantities, and model quantities exceeding category stock.

The synthetic campaign keeps the independent byte-hash assertions for v65, v67 and v68; v69 is 10,973 bytes, hash `0x8813c0b942ecbd6f`. Real-data tests cover named production, tank reward classification, anonymous stock being taken first, the capture switch, training expansion / cancellation, deployment and reinforcement, proportional loss, capture and destruction, new-save readback, v68 migration, and 1 / 4-thread consistency for real models. An integer capacity-cap protection test was also added.

CLI acceptance starts from a real world reward save exported by the tests, actually walking through the extended queue, cancellation refund, recruitment, production, deployment, and save / load with spaced paths; on day 251 division #1711 keeps design #1's 360 tanks. This test route is not treated as a natural national-focus route. The user's German day-20 old save was loaded read-only and a copy was saved for acceptance; national focus, research, the two training entries and dates were kept; the SHA256 of the original file is `E67C1D5300FD917B4ED3EE2EC5562AB55F8E9AEEC1F8561E1F0E524D17B61836` both before and after.

The 30-day validation of the three war modes is consistent with the v68 fast build before the rebuild, with logs consistent after removing timing; new 30 / 90-day runs of each mode are consistent at 1 / 4 threads respectively. Short single-run timing is affected by system memory pressure; no performance improvement is claimed on that basis.

<a id="named-equipment-inventory-仍待接入"></a>

### Still to Connect

The named ledger already has execution paths for army, aircraft and naval vessels; full lend-lease, the complete flow of all original equipment and anonymous sources remain limited. Army cancellation / conversion returns according to the domestic and captured-pool sources, and changing the total is prohibited.

<a id="named-equipment-combat"></a>

## Army Actual Models and Combat Attributes

Subsequently connected to [priority issue, automatic re-equipping and conversion refunds](equipment.md#equipment-refit); new saves are v70. This document keeps the v69 acceptance and limitation record of the combat-attribute batch.

Continuing from the v69 model stockpile: named equipment already issued to divisions now affects soft attack, hard attack, defence, breakthrough, armour, armour piercing and hardness. Module and upgraded design attributes are used for the calculation; designs or equipment in the warehouse do not directly change a division's combat power.

<a id="named-equipment-combat-计算与战斗"></a>

### Calculation and Combat

First, the full-strength requirement of the template is computed from the nine existing army stockpile categories, then weighted by quantity using the division's allocation records. The anonymous part uses the attributes of equipment the owning country has researched; the named part uses the original design, including foreign designs. Full-model issue does not automatically become a new model when the holder's equipment technology upgrades; unit and country modifiers still apply under the existing rules.

Hourly combat strength loss is handled by the existing proportional model; the model composition remains unchanged within that day's hourly settlement, avoiding double deduction in attributes and strength multipliers. The daily stock is recomputed after synchronisation; anonymous-equipment reinforcement dilutes the original model ratio. When template editing makes the named quantity exceed current requirements, it is normalised proportionally; combat power cannot be inflated by overcounting.

Before each simulated day enters hourly combat, a read-only division-level override table is generated, computing only divisions with model records. Province combat-power totals, combat-side attributes, armour damage reduction and post-movement power updates use the same table; parallel worker threads only query it. Weighting accumulates in stable design-ID order; the table's unordered container is used only for lookup and does not iterate to accumulate floating-point numbers.

Attributes are derived data; no persistent field is added, and the save remains **v69**. After loading, they are recomputed from existing models and templates; divisions whose old saves did not record models keep the original rules.

<a id="named-equipment-combat-cli"></a>

### CLI

```text
divisions
division-equipment ID
division-stats ID
```

`division-stats` allows querying only the player's own divisions and shows full-strength attributes and the current strength percentage. Actual combat continues to apply strength, supply, commander, planning, terrain and other multipliers; the output is not final battlefield damage.

<a id="named-equipment-combat-仍有的限制"></a>

### Remaining Limitations

Anonymous equipment still uses representative attributes and cannot infer chassis and source. All original role / DLC modifiers, full lend-lease and per-unit wear remain to be completed; attributes must not be derived from design names where no such attributes exist.

<a id="exercise-attrition"></a>

## Exercise Equipment Attrition and Reliability

Armies in field exercises lose equipment every day; the losses are deducted from B3b's independent equipment shortfall, not from personnel, strength, experience, national stock or the capture pool. The basis and approximations are as follows.

<a id="exercise-attrition-规则依据"></a>

### Basis

- Installed-version `NMilitary.TRAINING_ATTRITION = 0.05`: the extra attrition units take while training.
- `NMilitary.ATTRITION_EQUIPMENT_LOSS_CHANCE = 0.005`: base hourly probability that attrition destroys a piece of equipment; it grows with attrition strength and shrinks with reliability.
- Formula from the game Wiki (`Attrition_and_accidents`, successfully accessed this time): `hourly loss = 0.005 × attrition × equipment count × (1 − reliability)`; reliability above 100% has no further effect; each equipment model is computed separately. Training attrition is +5%, i.e. `0.05`.
- Therefore the expected loss per piece of equipment per day (24 hours) = `24 × 0.005 × 0.05 × (1 − reliability) = 0.006 × (1 − reliability)`.

<a id="exercise-attrition-引擎实现"></a>

### Engine Implementation

- Each day in `tick_army_exercise`, attrition is computed for divisions that are in the **same batch as experience settlement** and meet exercise eligibility (their corps is exercising, strength not below `TRAINING_MIN_STRENGTH`, located in a province controlled by the home country, no front line, no move order). Training in recruitment queues is unaffected.
- The 24-hour amount is computed from holdings at the start of the day; the hourly decline of holdings within the day is not simulated; armoured / motorised divisions short of fuel still suffer attrition (the fuel multiplier applies only to experience).
- **Reliability sources**:
  - Named equipment: the design's `plan.stats["reliability"]` (synthesised value of chassis + modules + upgrades; upgrades reduce reliability).
  - Anonymous equipment: the "representative model" of each category (the same `best_enabled` as combat attributes), weighted by the battalion equipment requirements of the division's template. Reliability is read from `reliability`, inherited along `parent` and `archetype`; if not found, it is treated as 0.
- Mixed armour and captured foreign models: each named model is computed separately; the loss is deducted from that model only, retaining model identity; anonymous tanks do not substitute for mixed families.
- **Rounding**: the expected value `x` for each (division, category, model) is `floor(x + h)`, where `h ∈ [0,1)` is a deterministic hash derived from (date, division ID, category, model ID), so the long-run average equals `x`; small stocks are not forced to lose at least one unit each day, and it does not depend on thread scheduling or HashMap order. There is no persistent remainder, so **the save version is unchanged (v76)**.
- Losses use the same logic as `lose_division_equipment`, capped by actual holdings; one exercise batch coordinates the shortfall and named allocation only once (`lose_division_equipment_reconciled`), rather than scanning unit by unit.
- **Order within the day**: daily reinforcement (`reinforce_equipment_deficits`) runs in the cleanup phase, and exercise attrition in the day-end exercise settlement, so the day's losses are replenished by priority the next day; the shortfall raises `equipment_need`, and production responds to the demand.

<a id="exercise-attrition-近似与未完成"></a>

### Approximations and Incomplete Items

- Only training attrition is implemented; supply-cut attrition still uses the old strength proxy; combat losses, weather / movement attrition and "recovering lost equipment in combat" are not done.
- There is no "hourly decline of holdings" and no personnel attrition such as `ATTRITION_STR_DAMAGE_CHANCE`.
- Anonymous equipment uses the reliability of the representative model, excluding modules and upgrades; national-technology and advisor corrections to reliability are not connected.
- Recruitment-queue training, garrisons, navy and air force have no training attrition.

<a id="exercise-attrition-存档与兼容"></a>

### Saves and Compatibility

No new persistent state is added; old saves of v73–v76 are all usable. The real v76 old save `equipment-readiness-20261001/CLI Readiness.aoww` (with 17 units short) was loaded and exercised according to this rule; the file hash is unchanged.

<a id="reliability"></a>

## Army Equipment Reliability

In the original game, a division's reliability is "the average of all its equipment" (wiki "Division" page). Reliability affects organisation recovery, organisation loss while marching, losses caused by weather, and equipment losses during attrition. The engine previously used reliability only for exercise attrition; this batch connects it to hourly movement and recovery, and also adds the basic original rule of "organisation lost per hour while marching".

<a id="reliability-依据commondefines00_definesluanmilitary"></a>

### Basis (`common/defines/00_defines.lua`, `NMilitary`)

| Constant | Value | Meaning (our summary) |
|---|---|---|
| `RELIABILITY_ORG_REGAIN` | -0.3 | Effect of reliability on organisation recovery |
| `RELIABILITY_ORG_MOVING` | -1.0 | Effect of reliability on organisation loss while marching |
| `RELIABILITY_WEATHER` | 3.0 | Effect of reliability on the weather impact |
| `HOURLY_ORG_MOVEMENT_IMPACT` | -0.2 | Organisation lost per hour while the army marches |
| `ATTRITION_EQUIPMENT_LOSS_CHANCE` | 0.005 | Base equipment loss chance under attrition; higher reliability lowers it |

The original files and wiki save pages only state the objects these constants act upon; they give no formulas. The following combination method is inferred from the constant names and comments and is uniformly recorded as the "missing reliability" u = 1 − reliability:

1. **Division reliability**: for each battalion's required equipment in the template, take the reliability of the researched representative model, weight by piece count, then add the support company's reliability bonus (maintenance company `reliability_factor`), limited to 0–1. The reliability of each named model is computed per unit only in exercise attrition; here the template-level representative value is used. A template with no equipment is treated as 1.
2. **Organisation recovery**: × (1 + `RELIABILITY_ORG_REGAIN` × u); at 80% reliability it is ×0.94.
3. **Organisation loss while marching** (new rule): marching (non-rail) loses 0.2 × (1 − `RELIABILITY_ORG_MOVING` × u) points per hour, converted to per-mille of the division's maximum organisation. At 80% reliability it is 0.24 points per hour.
4. **Weather marching attrition**: strength loss from crossing provinces in deep snow / mud / monsoon rain × (1 + `RELIABILITY_WEATHER` × u); at 80% reliability it is ×1.6.
5. **Equipment attrition from lack of supply**: hourly loss × u (same constant and same scaling as exercise attrition). This term was not multiplied before, so supply-shortage attrition has dropped substantially: at 80% reliability only 20% of the former remains.

`TemplateCombat.reliability` is computed when template combat statistics are refreshed (refreshed when research completes or the template changes), and the hourly calculation reads only this value. It is not saved.

<a id="reliability-未接入"></a>

### Not Connected

- Country and general `org_loss_when_moving` modifiers (leader traits, general skills, about ten in the original): template combat statistics are not refreshed with country modifiers, so they are not counted for now.
- Equipment-level `reliability_factor` modifiers (technology, doctrine).
- In-combat equipment recovery ("increase recovery chance"), army / navy accidents, and the complete air-force reliability formula; the existing approximation of flight accidents is in [Aces](air.md#air-aces).

<a id="reliability-v109-取整修正codex2026-10-03"></a>

### v109 Rounding Correction (Codex, 2026-10-03)

v109 saves `supply_attrition_carry` per division (one millionth of one point of strength), which accumulates and is deducted only when it reaches an integer; the remainder is kept when supply is restored, and the next supply shortage continues to accumulate. Old saves read in are zero; writing the old format does not modify the running balance. Reading and writing both reject illegal balances ≥ 1,000,000; non-zero balances enter the checksum. The formula still follows the inference above and still uses strength as an approximation of equipment attrition; the per-model supply-shortage attrition model has not been completed.

<a id="design-slot-rules"></a>

## Turret and Weapon Slot Rule Continuation

This batch reads the original equipment / module files' slot-expansion and explicit prohibition rules; the save format stays at v73.

<a id="design-slot-rules-行为"></a>

### Behaviour

- Equipment `type` supports single values and lists; SPG / TD derived chassis keep the armor+artillery / armor+anti_tank types declared by `duplicate_archetypes`.
- Turret `allowed_module_categories` is appended to existing weapon slots. The turret itself is first validated against its original slot, then the expansions are aggregated, and finally all weapons are checked. Attributes and resources are applied once in stable key order, so a weapon slot ordered before the turret slot is also assembled correctly.
- When a turret is replaced or removed, the open categories are recalculated; the parent design's open permissions do not linger.
- `forbid_equipment_type` prohibits by type intersection; `forbid_equipment_type_exact_match` matches the complete type set; `forbid_equipment_type_exact_match_for_category` restricts by the complete type set when the corresponding weapon category is installed. Module parent chains inherit these rules, and a same-named rule in a child definition takes precedence.

Basis: `game-data/common/units/equipment/tank_chassis.txt`, `x_tank_chassis.txt`, `modules/00_tank_modules.txt`. Real-data test coverage includes a medium two-man turret + medium howitzer, an inherited howitzer, a high-velocity gun, and a light fixed superstructure that opens medium weapons while forbidding armor-only single-type fitting. No details from Wiki pages were used for rules not read.

<a id="design-slot-rules-范围与剩余工作"></a>

### Scope and Remaining Work

Complete general mutual-exclusion / quantity / conversion conditions, all DLC special slots, MIO and reductions have not all been verified. Module technology, experience costs, mixed templates and the GUI have follow-up paths; allow_equipment_type is not a prohibition rule that permits only a single role.

<a id="module-technology"></a>

## Equipment Module Technology and Production

This batch connects the technology file `enable_equipment_modules` to the named-design production threshold, reads all same-named subblocks, and judges unlocking by the module's exact ID. A module with no loaded technology declaration is available by default; when multiple unlocking technologies exist, completing any one suffices. Attribute inheritance along a module parent chain does not inherit a child module's research eligibility; advanced guns need their own technology.

Basis: turret / engine / suspension modules in `game-data/common/technologies/NSB_armor.txt`; in `artillery.txt`, artillery1 unlocks tank_medium_howitzer and antitank4 unlocks tank_high_velocity_cannon_2.

<a id="module-technology-玩家行为"></a>

### Player Behaviour

- `designs` shows the combined technology status of chassis and modules.
- `design-tech ID` queries missing modules and their unlocking technologies.
- `produce-design`, named-line switching and script-created production lines check all fitted modules; when technology is missing, the operation is rejected and the production line is not changed.
- Old saves with production lines can be loaded; when module technology is missing, output, efficiency growth and resource needs are paused, while the factory, work in progress, remaining quantity and existing model stock are retained. The factory is still occupied; pausing does not automatically reassign it to another line.
- Production resumes automatically after research completes; when a new model still lacks module technology, `mark_older_equipment_obsolete` is not triggered early.
- A script explicitly setting `allow_without_tech=yes` continues to skip the technology threshold.
- Using stock / captured models does not require the country to have developed their modules; the production threshold does not affect use of existing equipment.

<a id="module-technology-存档与范围"></a>

### Saves and Scope

Still v73, with no new serialised field. The internally saved ready state represents the latch of a design that has been established; the current chassis / script licence is checked immediately; full manufacturing eligibility is computed instantly from saved research state and loaded module data, without rewriting the layout of old saves. Physical attributes, stock, production lines and progress of old designs are retained. Unknown or illegal designs are still rejected under existing validation.

Not complete: experience cost of player-created / edited designs, all module mutual-exclusion / quantity / conversion rules, the design editing interface, the full DLC technology tree and resource-attachment rules, and full original consistency of technology / DLC condition filtering. This batch uses the currently loaded technology set and does not claim that all modes and DLC paths are restored.

<a id="player-equipment-designer"></a>

## Player Tank Module Designer (CLI)

This document preserves the player tank design batch and its tests at that time; the fast / Release build and gaps in it are not the current state. Subsequently connected: [tank upgrades](equipment.md#tank-upgrades), [mixed-armour templates](land.md#mixed-armor) and the [tank module designer GUI](equipment.md#gui-tank-designer); current design and GUI gaps are in the [comparison report](data.md#historical-inventory).

This batch allows players to preview and create new modular tank / SPG / TD models, and to derive new versions from existing same-chassis models of the home country. Old models, old production lines, and issued and stock equipment keep their original model numbers; switching production / re-equipping still goes through the existing commands.

<a id="player-equipment-designer-命令"></a>

### Commands

```text
design-slots light_tank_chassis_1
design-modules tank_small_cannon
design preview light_tank_chassis_1 "My Light" main_armament_slot tank_small_cannon
design new light_tank_chassis_1 "My Light" main_armament_slot tank_small_cannon
design preview-derive 1 "My Light II" main_armament_slot tank_small_cannon_2
design derive 1 "My Light II" main_armament_slot tank_small_cannon_2
produce-design 2 3
```

ID follows your own `designs` query. Module parameters are repeated SLOT MODULE pairs; the same command cannot specify the same slot twice. `empty` removes an optional module; required slots cannot be left empty. New designs fill unspecified slots with the chassis default modules; new design charges are based on all non-empty modules. Derivations inherit the modules of the original model, but do not inherit the script skip of technology licensing.

`design-slots` shows the base allowed categories of the chassis; turret additional openings are still resolved according to configuration; `design-modules [TEXT]` searches module IDs and categories. Preview output shows experience cost, existing experience, IC, resources and the complete module configuration, without deducting experience or generating an ID. Technology and configuration must be legal; a preview is allowed even with insufficient experience.

<a id="player-equipment-designer-保存与费用"></a>

### Saving and Costs

A new player design requires the chassis to be researched along with all non-empty modules, a complete legal configuration, a unique name and sufficient army experience. When an illegal configuration, duplicate slot, insufficient experience, locked technology, copying of a foreign product or ID overflow is rejected, the world is not changed and no experience is deducted. A derivation is saved as a new ID and version; it does not directly edit the old model and does not automatically retire it.

Module costs accumulate in hundredths of experience: a target module with `xp_cost` uses that explicit cost, with attributes / cost inherited along the module parent chain; when undeclared, the original `EQUIPMENT_MODULE_ADD_XP_COST=5`, REPLACE=6, CONVERT=3, REMOVE=1 are used. Deletion takes REMOVE; no change costs 0; without an explicit cost, a parent chain with the same root is classed as a related conversion, otherwise a replacement. Integer and decimal costs both keep hundredths. Definitions come from `common/defines/00_defines.lua`, modules from `common/units/equipment/modules/00_tank_modules.txt`.

This is a basic costing implementation; it has not verified fee matching for all original in-game combinations. Industrial-organisation / designer discounts, national experience reductions, licence-copy multipliers and the full relationship determination of `can_convert_from` are not yet connected, so full restoration of the original designer's costs cannot be claimed.

Saves remain v73; designs and the deducted army experience use existing fields. Script rewards continue to be granted free and do not go through player costing.

<a id="player-equipment-designer-范围"></a>

### Scope

This batch covers only modular army tank chassis; naval and aircraft editing is not provided. Subsequently added engine / armour upgrade-level technologies and experience; see [tank upgrades](equipment.md#tank-upgrades). Still not implemented: design UI, full module mutual exclusion and quantity limits, production equipment conversion, mixed-battalion grids. For full limits see the module technology and role template documents.

<a id="tank-upgrades"></a>

## Tank Engine and Armour Upgrades

The CLI module design now supports `engine N`, `armor N`, and full names such as `upgrade:tank_nsb_engine_upgrade N`. New, preview and derive share configuration, technology and experience validation; a failure does not modify the world.

```text
design preview light_tank_chassis_1 "Light A" main_armament_slot tank_small_cannon engine 4 armor 4
design new light_tank_chassis_1 "Light A" main_armament_slot tank_small_cannon engine 4 armor 4
design preview-derive ID "Light B" engine 5 armor 5
design derive ID "Light B" engine 5 armor 5
design-tech ID
designs
```

Costs and conditions are read from the local `game-data/common/units/equipment/upgrades/land_upgrades.txt`. Engine and armour each cap at level 20; reaching levels 5 / 10 / 15 / 18 requires engine_tech_1..4 and armor_tech_1..4 respectively. All thresholds reached must be satisfied; an unknown script condition is not treated as passed. Each new level on one's own model costs 1 army experience, plus the module change fee; retained levels are not charged again, and downgrading does not refund experience. Not refunding on downgrade is the current editor policy and has not been checked item by item against the original.

Model attributes follow the original add_stats / multiplier parsing, including speed, armour, breakthrough, fuel, reliability, IC and resources. The armour resource threshold reads the total of the highest level reached, and does not cumulatively add the 5 / 10 / 15 levels repeatedly. The model displays its upgrade level; production technology checks include chassis, modules and upgrades together. Existing production lines pause when technology is missing, keeping efficiency, progress and remaining orders and consuming no resources; they resume after research completes. Exceptions explicitly marked `allow_without_tech` in original scripts are retained; player derivations do not inherit exceptions. Issued equipment does not vanish because research eligibility is lacking.

This batch adds no new save field, and the current writer is v120. Still not fully verified: additional fees for licensed models, industrial-organisation reductions, the old non-linear upgrade experience, and the complete simulation of speed / reliability in army movement and training attrition. Parsing model attributes must not be taken to mean these rules are complete.

<a id="gui-tank-designer"></a>

## Tank Module Designer GUI

The production panel adds a "Tank Module Designer" entry, using the existing player-design preview, module composition, technology threshold and experience-charging interfaces. It supports new chassis designs and derivation from the home country's existing modular tank models; a new design is saved with a new ID, and the original model and existing lines are retained.

<a id="gui-tank-designer-操作"></a>

### Operations

1. Open the designer in the production panel, and select an unlocked chassis, or select a source model in the "Derive a home-country model" list. The list supports paging.
2. Click a module slot and select a module compatible with the current full configuration. Technology-locked modules are shown but cannot be clicked; after removing a required module, it must be replaced before saving.
3. Adjust engine / armour upgrades as needed. The upgrade buttons use the original modular tank's `tank_nsb_engine_upgrade` / `tank_nsb_armor_upgrade` and the backend technology conditions.
4. Click the name to edit; Ctrl+A clears; Enter ends editing. View attributes, IC, resource requirements, army experience balance and design cost.
5. Click "Save new model" to submit the command. A new model can start a new production line from the production-model list or be used to switch; saving does not automatically change lines or replace unit equipment.

Return or Escape discards an unsaved draft. Return in the module list only closes the list; while editing the name, Escape first ends editing. Reset draft restores the chassis default modules or parent-model configuration and generates a suggested name that is not duplicated. Switching chassis / parent model also discards the current draft.

Module compatibility is resolved from the full configuration, including the weapon categories additionally opened by turrets. If a turret change makes the current weapon incompatible, that combination does not appear among the candidates; you can first remove the weapon, replace the turret, and then reinstall the weapon.

<a id="gui-tank-designer-规则与边界"></a>

### Rules and Boundaries

A new design must satisfy the complete modules, chassis / module / upgrade technology, unique name and experience balance. The interface preview does not modify the world; the submitted `CreatePlayerDesign` command calls `create_player_design_with_upgrades` again on the simulation thread. If experience decreases after queuing, technology eligibility changes or the name is already taken, the backend rejects the operation without deducting experience or creating a design. The interface uses a "submitted" notice, to avoid describing a command not yet settled as a successful save.

No new save field is added. Costs, module mutual exclusion and designer / MIO boundary rules continue to be governed by the [player design interface](equipment.md#player-equipment-designer), [slots](equipment.md#design-slot-rules), [module technology](equipment.md#module-technology) and [upgrades](equipment.md#tank-upgrades). This batch only provides modular army design entries for tanks / SPG / TD; the aircraft designer already has an entry; a complete naval module designer remains limited.

<a id="gui-production-models"></a>

## Production Model GUI

The production page is connected to new production lines and model switching for the home country's named equipment models. The operations use the existing `World::add_design_production` and `set_production_design`, with two newly queued commands executed by the simulation thread; no production, capture or reinforcement calculation formula is changed, and no save field is added. The shared workspace's current save is v98.

<a id="gui-production-models-操作与规则"></a>

### Operations and Rules

- The top Equipment / Armour / Aircraft buttons open the new-creation list. Selecting a default category or a legal home-country model creates a production line with 1 factory assigned.
- Clicking the equipment card of an existing line opens the model-switch list for that category. The current model is marked; switching to another model keeps the factory count, resets efficiency to 10%, and clears the current production progress. Selecting the current named model again does not reset efficiency or progress.
- Adding or removing factories keeps the model; switching does not delete or convert old model stock. A line's existing finite production quantity follows the backend behaviour.
- The list shows name, number, version, chassis, IC cost and production eligibility. Models whose technology is not unlocked, are obsolete, or lack required modules cannot be newly selected; foreign models do not appear in the list. After interface validation, the simulation thread validates again.
- The list paginates according to window height; the available buttons or the scroll wheel over the list area turn pages. "Cancel" and Escape close the list without creating a line or switching. Disabled rows and blank areas do not trigger the underlying map or display internal control hints.
- A named army line shows that model's stock, and the daily-output estimate uses that model's IC cost. Bombers and transports show their existing aggregate stock. Results of paused commands also automatically redraw the panel, without moving the mouse again.

<a id="gui-production-models-范围与边界"></a>

### Scope and Boundaries

The default categories still use the engine's original aggregate production model and do not represent the generation tracking of the original anonymous equipment. Named army stock and aggregate air stock have different semantics; per-model air stock is not yet implemented. Daily output is an estimate by factory, efficiency, modifiers and IC cost, without deducting resource shortages or factory-allocation scaling; it is not the actual daily settlement value.

Model creation, module editing and experience cost are connected by the subsequent [tank design GUI](equipment.md#gui-tank-designer); this page only produces existing models. The [template model policy GUI](equipment.md#gui-template-model-policies) is connected to multi-model ordering, strict waiting, per-model blacklist and automatic re-equipping. MIO, equipment-conversion production and complete aircraft / naval designers remain pending. Designs that cannot be mapped to existing production categories do not appear in the list.

Related entries: [tank design CLI](equipment.md#player-equipment-designer), [named stock](equipment.md#named-equipment-inventory), [template battalion slots and requirements](land.md#gui-battalion-grid), [current comparison report](data.md#historical-inventory).

<a id="gui-template-model-policies"></a>

## Template Equipment Model Settings GUI

The template designer adds an "Equipment Models" entry, connecting the existing category-level model preference, strict-model waiting and automatic re-equipping rules. This batch adds no per-model blacklist and does not change the equipment family, stock or issue algorithm.

<a id="gui-template-model-policies-使用"></a>

### Use

1. Open an existing template in the deployment panel. After modifying battalion slots or foreign-equipment permission, first save the template and reopen it.
2. Click "Equipment Models" and select the categories the template actually needs.
3. Select a compatible named model, set "Prefer this model, use others when short" or "Use only this model", and the automatic re-equipping switch.
4. Click "Apply model settings". This step saves that category's policy directly; reopen to see the result. Switching categories, going back or Escape discards unapplied selections.

"No model specified" clears that category's policy and restores the default issue. New templates and templates with unsaved changes must be saved first; name, battalion slots, support company and foreign-equipment permission are still edited in the original designer. This batch also restores the foreign-equipment permission button in the custom designer, avoiding a state where only the click handler exists without a visible entry.

<a id="gui-template-model-policies-列表与资格"></a>

### List and Eligibility

The list shows model name, design country, ordinary stock, captured stock and eligibility / production status. Seven models per page, with home-country designs listed first; foreign models appear only when stock is held or they are already selected. Incomplete, incompatible or template-forbidden foreign designs have no clickable row.

Models whose production technology is not met, and obsolete models, can still be used to issue existing stock; production restrictions must not be misused as stock-use restrictions. The category total stock includes the named stock below, and is not an additional quantity to be added to it. Ordinary stock may also include foreign designs given by script; the design country and stock pool are displayed separately.

Mixed armour continues to be allocated by armour family, and one tank-category policy cannot cover multiple families. In strict mode, when stock is short it waits for the selected model and does not automatically switch to anonymous or other models; turning off automatic re-equipping only stops automatic replacement of existing equipment, and later new issues still use the model policy. For policy meaning and algorithm boundaries see [equipment issue](equipment.md#equipment-refit) and [compatibility](equipment.md#equipment-eligibility).

<a id="gui-template-model-policies-实现与验证"></a>

### Implementation and Validation

The main body is `src/gpu/template_equipment_ui.rs`, validated with the existing `World::model_fits` and `set_equipment_policy_mode`. The new `SetTemplateEquipmentPolicy` command hands the interface setting to the simulation thread; the command carries the complete saved template, which is re-compared before application, preventing an old window or queued command from writing to another template after a template is deleted or replaced. This interface adds no save field or experience cost.

Five real game-data regression tests passed:

- Selection, mode and re-equipping switch change only the interface draft; actual command application, reopening, save readback and policy clearing.
- Setting is rejected for new templates and unsaved changes; a generated command is rejected when the template is replaced.
- Foreign-equipment and chassis compatibility restrictions; models pending production technology can still select existing stock.
- Seven-row paging, click areas of disabled rows, and the model page does not let underlying save / edit buttons receive clicks.
- Mixed armour rejects category-level model policies but allows clearing the policy.

Eight final GPU screenshots were viewed one by one: Chinese priority mode, Chinese strict mode at 1280 / 1920 sizes, second-page compatibility and foreign-equipment restriction, English foreign-equipment allowed, English category labels at 1280, the normal designer entry, and a category without named models. The final images are the `*-final.png` files in the material catalogue; earlier screenshots and `model-acceptance.exe` are intermediate products from before the English category label fix; the final acceptance program is `model-final.exe`.

Isolated save and GPU screenshot entry: `--panel template_models:<template-index>:<category-slot>:<page>`, the last two defaulting to 0. This is for acceptance rendering only and does not bypass the save and eligibility validation of the interactive entry. Materials are in `target/verification/template-models-20261002/`; fixture generation tests are ignored by default.

<a id="gui-template-model-policies-多型號優先與黑名單-gui2026-10-03-續作"></a>

### Multi-Model Priority and Blacklist GUI (2026-10-03 Continuation)

The model page is connected to v108's `SetTemplateEquipmentPriority`, adding no save field. Clicking a compatible model or "Prefer" appends it to the end of the list; the list is ordered by priority, with number 1 issued first. Up / down arrows adjust adjacent order; "Remove" only cancels priority, still allowing fallback issue in non-strict mode.

"Disable" moves a model out of the priority list and forbids new issue; "Allow" only lifts the disable and does not automatically add it to priority. Clicking a disabled but compatible model can re-add it to the priority list and simultaneously lift the disable. Equipment already in units is not immediately recalled because of disabling. Up / down arrows can adjust order across pages; the first item has no move-up, and the last no move-down.

Strict mode issues only models in the list; removing the last item exits strict mode. A blacklist-only policy can also be saved; "No model specified" clears both the priority and disable lists and restores default issue. Saved foreign priority or disabled models still show even if stock drops to zero, to make it easy to lift the setting. Templates that forbid foreign equipment may disable foreign models but cannot add them to priority.

All operations first change the interface draft; "Apply" submits the entire current category list, and switching category, going back and cancelling discard unapplied changes. Commands and previews still check whether the saved template has changed; category, compatibility and duplicate models are validated by the backend. Each category is saved separately; no experience cost is added, the re-equipping algorithm is not changed, and equipment already held and listed at low priority is not forcibly replaced. Category-level policies for mixed armour are still rejected.

This round's eight GUI real-data tests passed (five existing, three new); the isolated save generation test also passed. New coverage includes multi-model reordering / disable / re-enable / repeated clicks / clearing policy, save round-trip, zero-stock foreign disabled models, blacklist-only saving, an empty list exiting strict mode, and independent click areas. The three final GPU images at English 1280, Chinese 1920 and Chinese page 2 at 1280 were viewed one by one; the original game font lacks arrow glyphs, so move up / down use localised text buttons.


<a id="military-industrial-organizations"></a>

## Military Industrial Organisations (MIO)

v169 completes the [player trait / policy management entry](player.md#mio-management): CLI / JSON / GUI share read-only eligibility, actual policy costs and cooldowns; the GUI handles this through the player revision / receipt. It only reuses existing MIO state and native reward definitions, does not change the semantics of all MIO values, and does not add AI selection strategy. For validation scope see [current status](current-status.md).

`crates/core/src/mio.rs` reads `common/military_industrial_organization/organizations` (about 530 organisations in the local data), `policies` and `common/equipment_groups`; `crates/core/src/sim/mio.rs` runs them (v127; policies / capacity / variable references appended in v137).

<a id="资料"></a>

### Data

- Each organisation: `allowed` / `visible` / `available`, `equipment_type` (prototype, category or equipment group; equipment groups are expanded recursively), `research_categories`, `research_bonus`, three research callbacks, two manufacturer callbacks and the variant-assignment callback (see below), initial traits and the trait tree.
- Traits: `any_parent` / `all_parents` / `parent = { traits num_parents_needed }`, `mutually_exclusive`, `visible` / `available`, `on_complete`, `limit_to_equipment_type`, `equipment_bonus`, `production_bonus`, `organization_modifier`, position.
- `include` copies referenced organisations (multiple levels allowed), then applies `delete_included_values`, overridden fields, `add_trait` / `trait`, `remove_trait` and `override_trait` (rewriting only the fields that appear).
- Policies: `allowed` / `visible` / `available`, `cost` / `cooldown`, equipment and production modifiers grouped by equipment group or `same_as_mio`, organisation modifiers, `on_add` / `on_remove`; the organisation's optional `task_capacity` supports include / override / delete.

<a id="规则-1"></a>

### Rules

- **Establishment**: at game start (and when loading saves from before v127), each country evaluates `allowed` for each organisation; if true, one instance exists. It is re-evaluated when countries are rebuilt, e.g. in a civil war.
- **Manufacturer**: an organisation can be assigned as the manufacturer of a production line (one organisation may serve several lines, but each line has only one manufacturer); the equipment type must be within the organisation's `equipment_type`, and the organisation must be `visible` and `available`. The engine matches by broad equipment category (for example, a light-tank organisation can also serve medium-tank production lines); prototype subdivision is not distinguished.
- **Manufacturer callbacks**: after an actual assignment, `on_industrial_manufacturer_assigned` runs; a change first removes the old link and runs `on_industrial_manufacturer_unassigned`, then runs the assignment callback for any new link that is retained. Voluntary release or production-line deletion runs the release only once; duplicate selection of the same organisation, invalid commands and loading do not replay. The existing AI selection rule is unchanged; its actual assignments trigger through the same entry. Deleting a production line releases immediately; other vanished historical links are released during daily cleanup.
- **Task capacity (v137)**: the original `ENABLE_TASK_CAPACITY` defaults to false and `DEFAULT_INITIAL_TASK_CAPACITY` defaults to 0; when off, unlimited tasks are kept. When on, manufacturer production lines, unfinished naval engineering manufacturers and research slots are counted together; capacity equals the organisation's `task_capacity` (otherwise the default value) plus the script `add_mio_task_capacity` and the country / trait / policy `military_industrial_organization_task_capacity`, with a minimum of 0. A new assignment must have a free slot; reselecting on the same line / slot does not occupy an extra one; cancellation and release free capacity. Existing tasks remain when capacity drops, and new additions are then rejected; the permanent design binding of equipment variants does not occupy research / manufacturer active tasks.
- **Policy (v137)**: each organisation may select one policy. `allowed` is strictly evaluated when the instance is established and the allowed set is saved; afterwards changing a country flag cannot turn a policy disabled at game start into an allowed one. `visible` / `available` are strictly re-evaluated at each selection. The surcharge is the policy's `cost` (default 25 PP) plus the country script base adjustment, multiplied by max(0, 1 + country / organisation policy-cost modifier). The current policy's `cooldown` (default 180 days) plus the country base adjustment, multiplied by the policy cooldown modifier, is the threshold for the next change / removal; the current selection does not repeatedly deduct points or run callbacks. Payment and the new policy are written first, then the old policy's `on_remove` and the new policy's `on_add` run, both in organisation scope with FROM set to the owning country. A new variant captures the policy's equipment modifier at that time; the old variant snapshot is unchanged; the manufacturer production modifier changes with the current policy. The rounding of costs and cooldowns and the behaviour of policy removal are the engine's interpretation and have not been compared with original in-game behaviour.
- **Foreign invitations**: the original `aat_mio_decisions.txt` is executed through the existing targeted-decision entry; target conditions, relations, war, focus, the 50 PP cost and the one-time constraints are judged by the original script. The decision sets the home-country flag of the invited country; the home-country instance of a foreign organisation whose `allowed` was established at game start becomes available through its `visible` / `available`. It does not copy the original subject's funds, size, traits or manufacturer assignments. A real-data special test uses Ethiopia inviting Germany's Henschel through the actual `TakeTargetedDecision`, and then assigns a home tank production line. `has_opinion` uses an independent total-relations helper, retaining the original modifier query only as a component; the original political, faction, war, treaty and targeted-relation modifiers enter the capped total, and unknown active components are not defaulted to zero. When the government-participation threshold is not public, an interval over the two possible activation values is used; an exact opinion value is obtained only when both bounds saturate to the same cap; the special test's original +200 modifier is shown to yield a total of 100 under this rule. Detailed territorial relations, democratic threat, lend-lease memory and the full semantics of relation-improvement progress remain missing.
- **Funds**: each day, IC invested in the production lines the organisation runs × `FUNDS_FROM_MANUFACTURER_PER_IC_PER_DAY` (0.1), with each organisation capped at `MAX_FUNDS_FROM_MANUFACTURER_PER_DAY` (100) per day, multiplied by 1 + `military_industrial_organization_funds_gain` (traits, national ideas and `add_mio_funds_gain_factor`).
- **Size**: when funds reach `FUNDS_FOR_SIZE_UP` (700) + `FUNDS_FOR_SIZE_UP_LEVEL_FACTOR` (100) × size ^ `FUNDS_FOR_SIZE_UP_LEVEL_POW` (1.8) (multiplied by 1 + `military_industrial_organization_size_up_requirement`), the funds are deducted, size increases by 1, and `UNLOCKED_TRAITS_PER_SIZE_UP` (1) trait point is granted. The formula is combined according to the definition's comment and is the engine's interpretation.
- **Traits**: unlocked for 1 point; the number of parent traits must be satisfied, there must be no conflict with already unlocked mutually exclusive traits, and `visible` and `available` must hold; on unlock, `on_complete` runs (organisation scope, FROM = owning country).
- **Production bonuses**: among initial and unlocked traits, the `production_bonus` applicable to this line's equipment type acts on the line: `production_cost_factor` (per-unit IC cost), `production_capacity_factor` (capacity), `production_efficiency_gain_factor` (daily efficiency gain), `production_efficiency_cap_factor` (efficiency cap, max 100%), `production_resource_penalty_factor` (growth of the penalty for resource shortage).
- **Equipment bonuses**: each organisation records, for each army equipment category (infantry equipment, support, artillery, tanks, motorised, anti-tank, anti-aircraft, rocket artillery, mechanised), the share of that category held by the home country that it produced (v128, parts per million). After each day's production, that day's output is mixed into the country's total holdings (stock plus those carried by divisions): share = (share × holdings before production + its output that day) ÷ current holdings, so combat losses, transfers, captures and other countries' production are all diluted proportionally. The attributes of that category are multiplied by 1 + Σ share × the `equipment_bonus` of unlocked traits (including initial traits, limited to those covering that category): `soft_attack`, `hard_attack`, `defense`, `breakthrough`, `ap_attack`, `armor_value`, `hardness` (capped at 1) act on template combat values, and `reliability` acts on division reliability; the country's template combat values are recalculated on the day the bonus changes. `build_cost_ic` is not weighted by share; like `production_cost_factor`, it directly reduces the per-unit cost on that organisation's production line. The original applies the bonus to the batch that organisation produces; the engine does not distinguish equipment by manufacturer, so the share is spread across all divisions in the army using that type of equipment (an approximation: it does not distinguish which division received which company's goods).
- **AI**: non-player countries each day pick, for production lines without a manufacturer, the available, matching organisation with the largest size (ties go to the lower number), and spend points on the first unlockable trait in the tree (file order; the original `ai_will_do` and `ai_bonus_weights` are not used).
- **Player**: `EconomyCommand::AssignMio`, `EconomyCommand::UnlockMioTrait`; command line `mios`, `mio assign LINE organisation|none`, `mio unlock organisation trait`.
- **Research design team (v134)**: `CountryCommand::ResearchWithMio` assigns to a research slot an organisation that is visible and available to the home country and whose `research_categories` match the technology category or folder. The same organisation may serve several research slots. When research starts, the organisation's `research_bonus` (if unspecified, reads `DESIGN_TEAM_RESEARCH_BONUS`, 0.05), the country / trait `military_industrial_organization_research_bonus` and the script `add_mio_research_bonus` are added as the research speed, then added to the country's normal research speed; limited-count rewards and technology sharing shorten the days under the existing rules separately. Organisation modifiers are added in percentage points; project days remain fixed, and changing teams explicitly mid-course recalculates.
- **Research cost and rewards**: each active research team deducts from the daily political points generated `ASSIGN_DESIGN_TEAM_PP_COST_PER_DAY` (0.1) × max(0, 1 + country / trait `military_industrial_organization_design_team_assign_cost` + script `add_mio_design_team_assign_cost`). On completing research, the technology's `research_cost` × `FUNDS_FOR_RESEARCH_COMPLETION_PER_RESEARCH_COST` (500) × funds-gain factor is granted, and size-up and trait points are triggered as usual; cancellation or replacement grants no funds and stops the points deduction. Costs and funds factors use the modifiers in effect at the time. An invalid assignment does not change existing research and does not consume limited rewards.
- **Mid-course team change (v135)**: `CountryCommand::ChangeResearchMio` carries country, slot, expected technology and new organisation / none; it only accepts a technology still being researched in that slot and a home organisation matching it. Completed work is kept; the remaining duration is recalculated in proportion to the old and new effective research speeds; limited rewards are not consumed again and locked shared rewards are not recalculated. Removing the team continues ordinary research; re-selecting the same team has no side effect; erroneous or expired commands do not change the project. A valid switch first updates the project and team, then runs the old team's cancellation and the new team's assignment; final completion rewards only the team in place at that time.
- **Team-change cost and precision**: the original `documentation/effects_documentation.md` states that `add_mio_design_team_change_cost` is the MIO experience cost for changing the equipment designer, with `DESIGN_TEAM_CHANGE_XP_COST` defaulting to 0; so no extra experience fee may be charged for research switching on that basis. A research switch immediately uses the new team's daily political cost; none is 0; no one-off fee is invented. The first switch converts the already-locked total days and whole-day progress into millionths of a day of work, using the old team plus normal research speed at that time as the baseline; subsequent switches keep the same baseline and completed amount, the interface's whole-day progress is rounded down, and completion is judged by work amount, to avoid rounding gains from repeated switching. The historical modifiers of old projects cannot be rebuilt, so the first switch is anchored at the old speed at that time; the speed-ratio and callback order remain the engine's interpretation and have not been compared with original in-game behaviour.
- **Research operations**: `research mios TECH` lists matching organisations; `research preview TECH [organisation|none]` previews without side effects; `research start SLOT TECH [organisation|none]` starts; `research teams` shows assignments and daily costs; `research cancel SLOT` cancels. Omitting the organisation keeps ordinary research. AI topic selection and manufacturer decisions keep their original behaviour; AI does not yet automatically choose research teams; the GUI research-assignment entry is not connected.
  Mid-course switching uses `research team SLOT organisation|none`; `research team-preview SLOT organisation|none` previews progress, total days, remaining days and daily cost, without running callbacks.
- **Equipment design team (v136)**: the modular tank design preview / create interfaces `preview_player_design_with_upgrades_and_mio` and `create_player_design_with_upgrades_and_mio` accept a team visible and available to the home country that covers that model / prototype / category. The new variant saves the organisation catalogue number and the `equipment_bonus` snapshot applicable at creation; derivation within the same prototype can inherit the team, and an explicit none removes it. Replacement is implemented as a new variant; produced old models, stock, issued equipment and production-line model numbers are unchanged; later unlocked traits also do not change the old snapshot. Named army equipment consumes the snapshot's attack, defence, breakthrough, armour piercing, armour, hardness, reliability and cost; cost no longer stacks the manufacturer's equipment-cost modifier again, while manufacturer production modifiers apply as usual.
- **Designer change fee**: when the new team differs from the parent variant, `DESIGN_TEAM_CHANGE_XP_COST` (default 0 locally) is added to the module / upgrade fee; with the same team or an explicit removal, the additional change fee is 0. The new team's `set_mio_design_team_change_cost` can override the base XP, `add_mio_design_team_change_cost` adjusts that base proportionally, and it is then multiplied by max(0, 1 + country / trait `military_industrial_organization_design_team_change_cost`). The final value is first rounded down to whole XP and then converted to the engine's hundredths of XP; insufficient experience, foreign / mismatched / unavailable teams, missing technology or modules, or ID overflow deduct no cost, create no variant and run no callbacks. The cost and new variant are written first, then the team's `on_design_team_assigned_to_variant` runs; the original `FUNDS_FOR_CREATING_EQUIPMENT_VARIANT` (default 0) multiplied by the funds-gain factor is granted only once. The tank player entry uses army XP; the v137 aircraft team entry uses air-force XP. The formula and the retention of old variant snapshots are engine interpretations, not yet compared with original in-game behaviour.
- **Aircraft design team (v137)**: `aircraft_preview_with_mio` / `create_aircraft_design_with_mio` add to the existing aircraft player designer a matching home-country team, air-force experience costs and a creation-time snapshot. Preview applies equipment modifiers to attributes and cost; creation costs, callbacks and funds follow the tank team rules; insufficient total experience, foreign / mismatched organisations and ID overflow are rejected atomically. For named aircraft in an actual flight batch, air attack, air defence, agility, speed and accident reliability read the snapshot, and later unlocked traits or policy changes keep the old batch. The current aircraft player entry creates entirely new variants and has no parent-aircraft inheritance / derivation cost semantics; complete consumption of range, CAS / bombing / naval-air and other attributes remains a listed gap.

<a id="脚本"></a>

### Scripting

- Scope: `mio:organisation = { }` (triggers and effects; the trigger is false if the country does not have that organisation), `any_military_industrial_organization` / `all_military_industrial_organization`, `every_military_industrial_organization` / `random_military_industrial_organization` (`limit` is judged in organisation scope); inside organisation scope, `owner = { }`, with FROM = owning country.
- Triggers: `has_mio_size`, `has_mio_number_of_completed_traits`, `has_mio_equipment_type` (true when the intersection exists after expanding equipment groups on both sides), `has_mio_research_category`, `is_mio_trait_completed` / `has_mio_trait`, `is_mio_available`, `is_military_industrial_organization`, `has_military_industrial_organization`, `has_mio_policy` / `has_mio_policy_active`, `is_mio_assigned_to_task`. Other triggers and effects in organisation scope are judged and executed by the owning country.
- Effects: `add_mio_size` (also grants points), `add_mio_funds`, `add_mio_funds_gain_factor`, `add_mio_research_bonus`, `add_mio_design_team_assign_cost`, `set_mio_design_team_change_cost`, `add_mio_design_team_change_cost`, `complete_mio_trait` (spends no points and does not check parent traits or exclusions); `set_mio_name_key` / `set_mio_icon` affect only the original interface; the engine accepts them but does not save them.
- National modifiers: `military_industrial_organization_funds_gain`, `_size_up_requirement`, `_research_bonus`, `_design_team_assign_cost`, `_design_team_change_cost`, `_task_capacity`, `_policy_cost`, `_policy_cooldown` in ideas apply to all organisations. `add_mio_task_capacity` adjusts the whole-task count of an organisation; country `add_mio_policy_cost` / `add_mio_policy_cooldown = { policy = TOKEN value = number or variable }` adjust the base PP / days of the corresponding policy, negative values are finally truncated to 0, and are stored in an ordered adjustment table for each organisation of that country.
- Research callbacks: `on_design_team_assigned_to_tech`, `on_tech_research_cancelled`, `on_tech_research_completed` in an organisation definition support inheritance, override and `delete_included_values`. Per the original `_documentation.md`, they execute in that organisation's scope with FROM = the owning country; they reuse `mio_effects` and restore the outer FROM. Assignment runs after the project and team are written and the limited rewards are deducted; a successful replacement first triggers the old team's cancellation, then the new team's assignment. Explicit cancellation first clears the project and releases the team; completion first unlocks the technology, applies technology effects and grants organisation funds, then runs the completion callback. Cancel / complete scripts run only after the team is released, avoiding duplicate triggers; previews, invalid commands, empty-slot cancellation and loading do not trigger; ordinary research has no organisation callbacks.
- Manufacturer / variant callbacks likewise support `include`, override and `delete_included_values`, with the same scope and FROM as the research callbacks. `create_equipment_variant` with `design_team = mio:TOKEN` (or domestic TOKEN) binds the team on grant, fixes the snapshot of applicable traits, grants creation funds and callbacks once, and does not consume player experience; a repeated script grant of the same name / chassis is not replayed.
- Permanent / global variables can save an organisation reference with `set_variable = { chosen = mio:TOKEN }`; `var:chosen = { ... }` enters the original target organisation's scope; `design_team = var:chosen` is used for variant grants. Internal values are encoded by country and catalogue number, with a separate strong-type marker; an ordinary negative number, even if equal to the encoding, cannot become an organisation. Copying a variable keeps the target country; numeric overwrite, clear and arithmetic (including +0) remove the marker; a foreign reference can enter its real owner but cannot be used as a home design team. After the original target instance is deleted, it cannot be reinterpreted as another organisation. Temporary variables and MIO event_target saves are not yet supported; catalogue-number compatibility across different data directories still depends on later configuration-fingerprint work.

<a id="存档v127v128v134v135v136v137"></a>

### Saves (v127, v128, v134, v135, v136, v137)

Saves each organisation's size, funds, points, unlocked traits, responsible production lines and script adjustment values for each country; v128 further saves each organisation's equipment share (in v127 saves, shares read as zero; a world with shares refuses to write v127). Saves of v126 and earlier are rebuilt at game start when read (size 0, no traits); a world containing any progress refuses to write an old version. Only organisations with progress are folded into the checksum.

v134 appends an ordered `(country, research slot, organisation catalogue number)` assignment table, restored together with the existing research progress. Catalogue numbers prevent other countries' rebuilding of organisations from changing instance indices; loading checks research slots, active projects, organisation ownership and category, and rejects duplicate assignments. v133 and earlier read without research teams; ordinary research continues as usual; a world with teams refuses to write the old version. An empty new table does not change the checksum.

v135 appends after the team table a fixed-point work table recording only projects that were switched midway: country u16, slot u8, technology u16, baseline speed u32, total work u64, completed work u64, daily work u32. Ordered by country / slot and unique; loading rejects zero baseline or daily work, invalid totals and completions, and entries inconsistent with existing projects. Cancellation, replacement, completion and country rebuilding clear the entries. Old saves continue with their original progress, and the table is created only on the first switch; a save with the table refuses v134, so even after the team is removed, fractional progress is not lost. An empty table does not affect the checksum; the state payload has an independent fixed hash.

v136 appends to each organisation an optional designer base change cost (per mille XP) and a script ratio (per mille), and to each equipment design an optional catalogue team number and an ordered equipment-attribute snapshot. Old saves default to no binding, no snapshot, and the original base change cost; states with a new cost or binding refuse to write v135. Loading rejects non-existent or foreign organisation catalogue links, snapshots without a team, and non-finite snapshots; retired historical designs may retain organisation catalogues that were once valid. Only non-empty new state is folded in, keeping the checksum of MIO-free worlds unchanged.

v137 appends to each organisation a policy allowed-set / initialisation flag, the current policy / last change day, whole-task script adjustments, policy cost / cooldown base adjustments, and a strong-type reference marker for permanent / global variables. Policy and capacity operations, and non-empty references, are included in the checksum; the start-of-game policy allowed set itself, as a non-progress item, does not change the original checksum. Loading rejects invalid or duplicate policy catalogue entries, unallowed current policies, future change days, duplicate reference markers, and type markers inconsistent with the numeric values; numeric validation is performed after all variables have been fully read. A world containing policy operations, capacity adjustments, cost adjustments or strong-type references refuses to write v136; old versions default to no policy / no reference / no capacity adjustment, and after fully restoring the flags, the policy allowed set is initialised from the loaded state on load, since the original format cannot rebuild a historical policy allowed set. Round-trip and continuation with the current writer do not substitute for genuine old saves or original in-game evidence.

The independent land conversion binding of v137 records country / production line, source / target model, IC and resource cost at creation, and the number of converted units. From v142 the cost follows the wiki: (chassis cost × `BASE_LAND_EQUIPMENT_CONVERSION_IC_COST_FACTOR` (0.9) + new module cost) × each target design module's `build_cost_ic` multiplier + removal cost; conversion speed bonuses (`CONVERSION_SPEED_BONUS`, `equipment_conversion_speed`, manufacturer) now amplify the "cost saved over new construction": effective cost = new cost − (new cost − conversion cost) × (1 + bonus), at least 1% of new cost. The remaining v137 rules: `SetEquipmentConversion` binds an existing named tank production line; one cannot turn an old-numbered chassis into a new number merely because they share an archetype; original role-derived models may keep the same physical chassis. Resource use takes the difference and the original minimum ratio, then applies the target model's resource snapshot and the live manufacturer resource factor. Daily production limits conversion by the unified source-stock budget, and actual finished units are deducted equally from named ordinary / captured sources; a line without sources pauses IC and resource requests. Bindings whose cached profile does not match the currently resolvable model, or that are orphaned or duplicated, are rejected on save and load; old versions default to empty and refuse to downgrade a non-empty conversion. The original conversion costs for changing armour / engine upgrade levels are not yet verified, so this operation is currently explicitly rejected. When the category stock has reached the i64 cap, the equal-number replacement of obsolete ordinary units can still run; captured units moving into ordinary stock must have net capacity, otherwise partial IC is kept and the line pauses.

<a id="尚未建模"></a>

### Not Yet Modelled

- Other keys in army equipment bonuses such as speed, fuel and range; aircraft range / mission-strike attributes, and train equipment bonuses; the four aircraft air-combat and reliability snapshot items are connected to actual batches. Naval snapshots and live manufacturers are connected centrally in this batch's naval engineering; completion evidence depends on actual ship construction / refit and the naval-battle specialist tests.
- Daily automatic recalculation of all historical research modifiers, AI automatic research assignment and GUI entry; MIO fees and full attribute consumption in the ship player designer, and temporary variables / MIO event_target, are not yet connected.
- The explicit land conversion entry, IC / resource profile, stock budget / deduction, and `production_conversion_speed_factor`'s actual daily production / trade connection are implemented; full-category original conversion and upgrade-level difference costs still need completion; the ordinary replacement / captured net increase under stock cap is connected, see the native source-eligibility section on this page. Naval (dock engineering) manufacturers are connected by the naval module; the AI's `ai_will_do` weights and the MIO interface are still missing. The actual resource-request connection of `production_resource_need_factor` has existing fractional-resource and zero-demand real trade / shortage specialist tests; execution evidence must still be checked against this batch's test results.
- 2026-10-11 GLM2 conversion conservation / eligibility inventory: `conversion_inputs` takes, for ordinary / captured source models respectively, the smaller of the named count and the corresponding aggregate stock, and does not treat anonymous stock as a specified source model; before settlement the shared daily budget is revalidated; `take_origin_subset` moves the related origins and batch properties out via `take_model_subset`, with callers updating model counts and aggregates; the original inheritance rules for properties after conversion are not yet verified. Any production-design change (`set_production_design`, `SetProductionLine`) removes the conversion binding at the time of change. Two tests use installed data to build a real world (native), but quantities, extra tungsten need and shortages are injected by the fixture: `conversion_shared_source_daily_budget_splits_and_preserves_sender_origins` pins two lines obtaining 3 / 2 units respectively, ordinary / captured sources deducted per pool, the captured share converted into domestic stock, and sender identity kept; saving and loading occur only after new sources are added, and continued operation must actually convert and the complete save must be byte-identical. `conversion_partial_resource_shortage_and_cancel_retry_stay_atomic` pins the frozen profile, shortage penalty, partial output, rebinding to the same source, and atomicity for unknown sources; unbinding keeps units already produced; zero factories stop output, and after factories are restored ordinary manufacturing increases target stock without consuming conversion sources. Codex ran the above reinforcement tests item by item in an isolated acceptance test binary: shared 1 PASS (217.11 s), partial 1 PASS (210.02 s), both 0 failed / 0 ignored; evidence is `target/validation/glm-round2-accept/targeted-rest.log`, and it does not rely on PASS results from before the GLM2 reinforcement.

Validation: synthetic tests cover `include` / override / removal, `allowed` establishment, funds and size, trait-tree rules and `on_complete`, production bonuses and funds income, AI assignment and points, player commands, script scope and effects, mixing and dilution of equipment shares, share-weighted bonuses and `build_cost_ic`, v127 / v128 round-trips and handling of old versions; real-data tests check the defined values, read all original organisations (all parent traits resolvable), and verify that infantry-equipment organisation's soft-attack trait and share raise a German template's soft attack, and that the German AI assigns an organisation to a production line and obtains funds within 30 days.

The 2026-10-07 design-team special covers preview and actual days, definition / country / trait / script and limited-reward stacking, per-slot daily political point deduction, cancellation / replacement and invalid assignments, a one-time completion funding and upgrade, catalogue links after cross-national rebuilding, v134 round-trip and fixed payload hash, v133 default / refusal to write, and real German organisations with technology categories and the original three definitions. This round only ran these short specials and related old-version regressions; it did not rerun the historical 30-day AI checks above; the scope of evidence is in current status.

The research-callback continuation special covers inheritance / override / deletion, organisation and FROM scope, invalid replacement, cancellation anti-duplication, researched state at completion, no replay on loading and cross-country rebuilding. Real data checks the documented original callback declaration and injects optional callbacks into a real German organisation to verify the lifecycle; the current original organisation files do not configure these three callbacks, so this test does not represent original content actively triggering callbacks. This research-callback batch added no save field; the v135 state for mid-course team changes is above.

The mid-course switch special covers limited rewards not being reused, work retention and prevention of rounding gains from repeated switching, actual completion of remaining duration, daily political cost, invalid / identical / expired assignments, cancellation of the old team and exclusive completion funds of the current team, cleanup on cancellation / replacement / rebuilding, v135 round-trip / fixed payload hash, v134 migration and downgrade refusal, and corrupted work entries. A real German technology verification preserved progress and checked the original equipment-designer cost documentation; the CLI checked that switch previews and errors have no side effects. For execution scope see current status.

<a id="production-licenses"></a>

## Production Licences

`crates/core/src/sim/licenses.rs` keeps v130's original model licences; `license_data.rs` / `license_versions.rs` and `license_imports.rs` add actual diplomacy and named-model imports in v139. The original scripts grant them with `create_production_license` and judge them with `is_licensing_to` / `is_licensing_any_to`.

In v159, player production access / equipment requests, seller acceptance and named sale submission uniformly check the real `allow_licensing` before submission: `FREE`, `BLOCKED`, `SAME_IDEOLOGY`, `SAME_FACTION`; unknown rules are rejected. Both parties must be alive, from different countries and not at war; same-ideology comparison uses the current actual ideology, and same-faction requires both to actually share a faction; old requests cannot bypass rules changed later. This gate does not retroactively cancel existing licences; explicit script grants keep the existing contract of needing no extra diplomatic access. Three fixtures for rule changes / real relations / save and script regression are written, **NOT_RUN**; exact fees and priority are not yet complete; automatic diplomatic acceptance and re-licensing follow the [licence acceptance](#licence-acceptance-rule) engine rule.

- **Original model grant**: effect `create_production_license = { target cost_factor equipment = { type } }`. `type` must be a game-defined non-prototype equipment (e.g. `artillery_equipment_2`), and the original `can_license` must allow it; the missile prototype's `can_license = no` blocks its later models through inheritance. Granting the same model again only updates the fee; both parties must be alive and not at war. v139 has verified exact `version` / `version_name` selection in central effects and an atomic named-script grant transaction that needs no extra diplomatic access, with the scope country as seller and target as buyer; invalid or conflicting selections are rejected atomically. The exact priority rule of `new_prioritised` is still missing.
- **Effect**: the licensed country counts that model among its equippable models (merged with research unlocks); unit attributes are computed from the newest model, and it is revoked when the licence is withdrawn.
- **Original category line speed**: when the licensed model is newer than the country's own latest self-developed model, the army category's classified production line is retooled to produce the licensed model, and output is multiplied by 1 + `NProduction.LICENSE_EQUIPMENT_BASE_SPEED` (−0.25) + `_TECH_SPEED_PER_YEAR` (−0.05) × new years (counted from 1936, up to `_TECH_SPEED_MAX_YEARS` 4 years) + `_SPEED_NOT_FACTION` (−0.10 when the licensee is not in the same faction) + modifier `license_production_speed`. When a category has several licences, the newest model is used. The speed of named lines is computed from their explicit licence source, see below.
- **Research speed**: while a licence is active, when the licensee researches a technology that directly unlocks that model, it receives `NTechnology.LICENSE_PRODUCTION_TECH_BONUS` (0.2, i.e. +20% speed). Holding the licence is enough, no production line is needed; multiple licences count once. It strictly matches the technology's `enables`: fixed equipment such as guns, tank chassis, ship hulls and aircraft airframes can all qualify; other levels in the same category, prerequisite technologies and technologies that only unlock modules do not receive this bonus. It is added to the country's normal speed and the optional MIO speed; limited-count rewards / technology sharing then shorten the days under the existing formula. Ordinary research, MIO research, actual AI launch and preview share this rule; AI topic weights are unchanged. Once a project starts its days are fixed; cancellation / war / one party's destruction affects subsequent projects and does not dynamically recalculate existing progress (an engine convention). The basis is the original definitions and the local wiki Production save pages; not yet compared item by item with the original in-game behaviour.
- **Fee**: while the licence runs, the licensee pays civilian factories: (`BASE_LICENSE_IC_COST` 1 + `LICENSE_IC_COST_YEAR_INCREASE` 1 × years between the model year and 1936) × `cost_factor` × (1 + `license_purchase_cost` + equipment-category modifiers `license_armor/infantry/air_purchase_cost`), rounded. The licensee's civilian factories increase by the same number (counted the same as export trade). According to the original localisation "pay civilian factories during the licence", the specific formula is the engine's interpretation of the two definition values (estimate). Most original scripts use `cost_factor = 0`, i.e. free.
- **End and minimum term**: an ordinary cancellation must reach `NProduction.MIN_LICENSE_ACTIVE_DAYS` (30 days in the original), computed from the saved `since`; cancellation is allowed on the 30th day; renewing the same model updates the fee but does not reset the start date. Each party may cancel its own licence; a third country cannot cancel it. When the two parties go to war or one is destroyed, daily cleanup still applies and bypasses the player's minimum term. The CLI `licenses` lists direction, fee and remaining minimum days; `license-cancel in|out TAG EQUIPMENT` cancels, respectively, a received or issued original model licence. Invalid direction, missing licence and unexpired term are rejected atomically.
- **Save**: v130 saves the licence list (both parties, model, fee factor, start date); older formats with licences refuse to write, and models not in the game data refuse to read. Without licences, nothing is folded into the checksum.
- **Fee and speed-modifier continuation (does not change the v133 format)**: connects the three original modifier groups declared by the original `anti_tank_eq` / `artillery_eq` / `infantry_eq` / `light_tank_eq` (`cost_factor`, `production_speed_factor`, `tech_difference_speed_factor`), and the general `license_tech_difference_speed`. The technology-difference penalty is multiplied by `max(0, 1 − general reduction − category reduction)`, without changing the base licence or the non-faction penalty; category speed is added to the original speed factor. The light-tank category applies only to the fixed light tank or light_tank_chassis prototype and does not spread to medium / heavy tanks. The general and category fees are added using the existing additive factors and then multiplied by `max(0, 1 + equipment category fee)` and `max(0, 1 + suzerain / subject fee)`, so −100% can waive the fee. The autonomy-level `license_subject_master_purchase_cost` applies when either the master or subject buys a licence from the other; third countries are unaffected. When the same model has already been unlocked by the country's own research, it is no longer wrongly treated as only licensable production.
- **Basis and limits**: keys and categories come from the local `documentation/modifiers_documentation.md`, Dutch / German ideas and autonomy-level files; the master–subject combined fee includes the subject-state idea (e.g. China's `idea_CHI_sympathetic_judges`) and its autonomy-level modifier. The combination of technology-difference reduction and fee factors is an engine interpretation based on the local wiki Modifiers / Puppets save pages, and has not been checked item by item against the original executable. Targeted licence modifiers and the exact model selection for anonymous category lines remain limited.
- **v139 diplomatic requests and sales**: the buyer first requests production access, the seller explicitly accepts or rejects, and then requests a specific equipment / named design; only the requested seller can reply. A request saves the real source identifier, fee and a fingerprint of immutable physical content; on acceptance, the source is re-verified (alive, producible, not retired / obsolete, fingerprint matches), then frozen and imported under the buyer's new stable number. A missing source version, a non-finite fee or a fee outside the saved integer range, a reply from a third country, missing access, or a change in source physical content are all rejected atomically. Revoking access removes pending requests; already sold model licences remain bound by the minimum term. Explicit replies do not change AI strategy; AI licensors answer automatically the next day (`tick_license_replies`) by the [licence acceptance](#licence-acceptance-rule) engine rule.
- **v139 real models and attributes**: for land and air sources, the original global design id, complete `DesignPlan`, MIO organisation and frozen bonus are saved; new aircraft also copy an immutable mission profile, and range, main role and extra CAS / bombing capability are consumed by actual named stock and sortie calls. Imported designs exempt the buyer only from technology for the frozen airframe / chassis, parts and existing upgrades; newly fitted parts and crossing upgrade-level thresholds still require the buyer to research them. Warships copy the complete original assembly, upgrades, name group and MIO snapshot, import into their actual hull namespace, and the dock uses real IC, resources and completed-ship attributes. Later new models or MIO growth at the source cannot write back into the physical model already sold. For naval historical sources, numerical version selection is supported only when a per-hull version is retained at the time of actual execution; old saves without such a basis are referenced by real name, and the player stable id is not treated as an original version.
- **v139 named production speed and fees**: an active named licence applies to its land / air lines and warship docks the base −25%, up to four years of technology gap, −10% for non-faction, and the general / equipment-category modifiers; the technology gap is measured from the year of the buyer's researched real same-prototype model. Researching the same chassis eliminates only the year gap and does not give a foreign design domestic authorship. Named fees follow the existing model and add the naval `license_naval_purchase_cost`; civilian factories are actually deducted from the buyer and counted as seller income. After a licence fails, imports and their derived models keep immutable attributes and source and can still be produced, with output using `LICENSE_EQUIPMENT_SPEED_NO_LICENSE`'s −50%. This named speed and fee combination is the engine's interpretation of the original data and has not been compared line by line with the original executable.
- **v139 actual derivation fees**: imports and their derived models can become actual parent designs in the player designer; module / general upgrade experience is multiplied by `LICENSE_EQUIPMENT_UPGRADE_XP_FACTOR = 2`; without enough experience, nothing is created and no charge is deducted. NSB `linear_cost.cost_by_level_for_licensed_equipment` replaces the usual linear cost, with the original engine costing 5 XP per level and armour 2 XP per level; upgrade-level thresholds still apply. The engine treats this explicit per-level override as the final cost and does not multiply it by the global modifier again; the composition order of the two fields in the closed-source implementation still lacks in-game evidence. The MIO switching fee is added after the licensed upgrade fee to avoid extra doubling. By default, a derivation keeps the foreign MIO's immutable bonus without creating a buyer-owned MIO or triggering foreign organisation callbacks; explicitly specifying a buyer MIO uses that organisation's real bonus and switching fee. `LicensedDerivative.buyer_mio_bound` records whether the buyer organisation was explicitly bound: even when both organisations have the same catalogue number, the first takeover is charged; subsequent default inheritance and same-organisation selection do not charge again, and ownership remains the same after saving. The army explicit `_and_mio(None)` can clear a design team; the aircraft existing `mio=None` API means inherit. This cross-country ownership rule is an engine convention; original in-game fee evidence is still needed.
- **v139 save and bad data**: a single `ProductionLicensingState` is added to save access, the request allocator, imported licences, immutable sources and derivation relations; when there is no new state the old checksum is unchanged, and v138 and earlier read as empty. Writing the new state to an old format is explicitly rejected. Reads and writes also check ordered unique identifiers, both parties, dates, source fingerprints, buyer local designs, mission profile and frozen MIO contents, and reject saves whose model identity or physical content do not match.
- **Remaining evidence / functions**: the exact `new_prioritised` equipment priority, targeted licence modifiers, the full limits of the diplomatic game rules, and the exact model selection for anonymous category lines are not yet closed. Licence fees, the combination of addition / multiplication across different modifiers, and the order of NSB per-level overrides versus global multipliers have no original in-game comparison, so passing special tests cannot be used to claim full original consistency with target 25.

Validation: real-data tests verify the defined values, Hungary obtaining Germany's 1939 gun licence and its equippable models, production speed (three new years, non-faction), civilian-factory fees and German income, free licences, unknown models not establishing, three triggers, v130 round-trip and refusal to write v129, revocation on war, and that the checksum is unchanged with no licences and loaded state is empty for old saves.

2026-10-07 backend special and the two existing regressions above passed, with real data not skipped: equipment-category reductions do not affect other categories, general and category technology-penalty reductions add together, master / subject and third-country fees, reading of original China / Dutch ideas, no penalty for models already self-developed, and rebuilding modifiers from ideas after reading v133 saves. Check records and scope are in current status.

The research-licence special covers exact model / module exclusion, non-stacking, validity, preview without side effects and actual days, combinations of national / MIO / limited rewards, resumption of new projects after cancellation, and shared duration with AI; real data verifies the +20% definition, the four original equipment unlocks, research start after script grant, and v134 round-trip. It reuses the existing licence and research save fields.

The v139 new special prefix `license`: the special has passed, covering atomic failures for diplomatic refusal / third country / duplicate request / source change, fees and minimum-term clock on renewal, atomic rejection of forged renewal targets, real imported production line IC, named aircraft stock / mission attributes / foreign MIO, actual derivation experience deduction, new module technology threshold, IC difference between active and inactive lines, byte-identical full 1/8-thread consistency, v138 default / refusal to write and v139 continued operation / bad data, original no-licence inheritance / definition / NSB override, and actual construction of original aircraft and historical warships. First-takeover fees, default inheritance, no double charge for the same organisation, and derivation after saving for land / air / sea with the same numbered MIO have separate actual-path specials; name-group rewriting of warships and wrong MIO ownership markers must be rejected on save. This round's licence filter passed 25 items; full results and scope are in current status. The special tests and the static check against original data do not replace in-game comparison with the original.

2026-10-11 GLM2 added the inventory-flow evidence for imported models, `imported_model_production_inventory_flows_and_survives_license_cancellation`: uses a synthetic world and synthetic gun data (synthetic, installed data not loaded); the imported design's production line actually outputs into the licensee's national stock, and aggregate and named counts are consistent; after the minimum term is met, third-party cancellation is rejected, after the licensee cancels the already-produced stock is retained, imported immutables continue production, and save / load continuation has a consistent checksum. Codex's isolated acceptance run: 1 PASS (0.03 s), 0 failed / 0 ignored; evidence is `target/validation/glm-round2-accept/targeted-rest.log`. This proves the engine's existing contract and does not represent in-game comparison of original licence-cancellation behaviour.

The v129 / v134 / v136 original-model licence save evidence uses explicit old-format fixture copies, excluding the later MIO and naval-history source snapshots that could not be expressed at the time; the current real-data world retains this content and separately asserts that writing to the old format is not silently allowed. The old-format evidence is a migration test constructed by the current writer, not evidence of compatibility with original old saves or old program bytes.

<a id="missile-lend-lease-equipment-v160"></a>

v160 missile physical lend-lease reads the `can_be_lend_leased` and `lend_lease_cost` inherited by the actual model, independent of `can_license`. The local Guided / Ballistic / Nuclear archetypes all have a cost of 1.5 and all forbid licensed production, without declaring physical lend-lease conditions; treating an undeclared condition as no extra restriction is an engine inference, and any existing condition must be explicitly true for the sending country's ROOT / receiving country's FROM. Received physical units still use the original global model and frozen physical attributes, and can be loaded, forwarded and fired according to actual compatibility; this does not create buyer designs, licences, aircraft stock or domestic production rights. Independent model cargo and source chains are conserved through loading, actual consumption, shipwreck losses and capacity caps; the nuclear missile itself does not carry the national nuclear stockpile. The lend-lease path is implemented and the necessary fixtures are written, awaiting unified testing; the old international-market category cargo explicitly rejects missiles. Rules and save boundaries are in missile lend-lease.

<a id="aircraft-conversion"></a>

## Aircraft Conversion / Refit (engine rule, 2026-10-26)

The player's existing `production_conversion` operation and the GUI production-line conversion menu now also accept named aircraft designs. The target must belong to the player, with technology and production conditions available; the source and target must be resolvable complete aircraft models, the same numbered physical airframe, and must satisfy the data's `is_convertable` / `can_convert_from` and module conversion limits. Different airframe generations, unresolved models and insufficient sources do not fabricate aircraft. When the physical airframe conditions are met, a role change such as Fighter / CAS may follow from a weapon refit.

The airframe cost factor follows the user-approved 0.9 (the local `BASE_LAND_EQUIPMENT_CONVERSION_IC_COST_FACTOR`); newly added modules, explicitly resolvable module conversion fees, removal fees, upgrade differences and resource differences follow the existing conversion pricing; the target design's frozen equipment / MIO modifiers are counted only once, and conversion speed uses the existing cost-saving rule. This is an engine rule and does not claim to be equivalent to the original aircraft refit formula.

Aircraft sources are limited to named physical stock not yet deployed: a domestic design must already be marked obsolete; foreign designs held may be refitted. Foreign designs are not claimed to be captured necessarily; aid / capture and other known source countries retain their original batch. Anonymous totals, deployed wings and conversion targets newly produced on the day of manufacture cannot serve as that day's fixed source. A legal binding with an empty source waits for physical units and does not spend conversion IC.

All lines share the daily source budget and role-total capacity, deducting all old models first and then adding all targets, to avoid A→B→C reusing the new B on the same day. Each conversion retains the original source country and manufacturing reliability offset; the target model provides new base attributes, and the refit no longer adds the manufacturing-batch offset of a newly built aircraft again. Across roles the old role is reduced and the new role increased simultaneously, so the physical aircraft total is unchanged; same-role conversion remains possible at `i32::MAX`; finite orders and cancellation follow the existing production-line rules.

Bindings, cumulative units, sources and reliability batches are all saved using the existing persistent ledger. This batch also raises the version to v212 because a naval policy was added; only the current save format is accepted. Synthetic and player cases cover shared sources, capacity cap, deployment exclusion, cross-role, atomic rejection, batch sources, same-day chained reuse, and save / load continuation; actual execution results are in [current status](current-status.md).
