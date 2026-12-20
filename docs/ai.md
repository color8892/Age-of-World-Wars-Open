# AI rules and evaluation

The current version and validation scope are in [current status](current-status.md). Each section explains the rules, operations and explicit limitations. The format version indicates the migration starting point; historical test results are not used as current acceptance.

- [AI inventory: which parts come from original data and which are engine-written](#ai-inventory)
- [Daily national decisions](#daily-national-decisions)
- [AI doctrine development](#ai-doctrine-development)
- [AI attack assessment](#ai-attack-assessment)
- [AI naval invasion](#ai-naval-invasion)
- [Joint sea-land-air dispatch](#ai-joint-operations)
- [AI airborne](#ai-airborne)
- [Follow-up reinforcement through allied ports](#ai-allied-reinforcement)

## Daily national decisions

These are AOWW policy parameters in [national.rs](../crates/sim-ai/src/national.rs).
After declarations, each country counts living formations and the strength currently
available to it. Sea and airborne transit do not contribute to available strength.
A ready formation has at least 500 per mille strength and organisation and less
than 500 per mille supply shortage. Chunks of 4,096 divisions are combined in order.
Only the owner uses this detailed assessment. External power estimates retain the
existing public strength and factory formula.

New discretionary commitments pause if fewer than half the fielded formations are
ready, incoming pressure at the controlled capital reaches 50, or a material crisis
is active. A crisis requires both a factory-weighted penalty of at least 250 per
mille on active lines and an uncovered input of at least one quarter of its need.
For a new discretionary war goal, an empty field army has no available power.
Otherwise the AI uses ready land strength and the share of industrial power
corresponding to the fraction of formations ready. Existing operations, human
orders and scripted decisions retain their own eligibility checks.

The construction queue keeps mandated projects and emergency defences first.
A recovery project must fit a controlled, owned core state. The AI compares the
retained whole units of missing materials per construction cost for infrastructure,
industrial infrastructure and refineries. It observes unlocks, building limits,
slots and conflicting upgrades. It starts at most one such project and waits for
any pending resource upgrade to finish. Under sustained strain with a safe capital it
favours civilian capacity up to parity. The factory mix counts only actual or
queued military and civilian factories. [Economic rules](economy-supply.md#resource-market)
explain the associated production and import choices.

<a id="ai-inventory"></a>

## AI inventory: which parts come from original data and which are engine-written

The original game's AI code is closed source, so the engine's AI is never the original AI itself. It is decision logic written by this project, and some decisions read the original game's data files (focus order, `ai_will_do`, `ai_chance`, `ai_weight`). This document lists the source, location, whether it can be switched off, and known gaps for each area, so that old-vs-new AI matches and item-by-item replacement are possible. Compiled 2026-10-01.

Source column: **data** = the decision is mainly determined by original data files; **self-written** = the engine's own rules; **self-written + data** = the project's own rules plus original weights. "Can be switched off" means whether there is a parameter that restores behavior without this rule.

| Area | Source | Location | What it does | Can be switched off | Known gaps |
|---|---|---|---|---|---|
| Focus order | Data | `sim.rs` focus selection, `focus.rs::load_historical_plans` | Reads the historical focus order from `common/ai_strategy_plans/*_historical_strategy_plan.txt`; chosen when conditions are met, otherwise uses `ai_will_do` weights | No | Focus effect scripts are not all implemented; some branches cannot be followed |
| Focus weight | Data | `sim.rs::focus_ai_weight` | The focus's `ai_will_do` factors and modifier blocks | No | Unrecognized triggers are treated as "not satisfied" |
| Event options | Data | `script.rs` (`ai_chance`) | Event options are drawn deterministically with `ai_chance` weights | No | — |
| Doctrine selection | Self-written + data | `doctrines.rs`, `sim/politics/doctrine_progress.rs::tick_doctrine_ai` | Starting doctrines come from history/scripts; daily AI adopts missing grand doctrines per folder and unlocks empty active track sub-doctrines using `available`, `ai_will_do` weights, and branch XP | `human_country` or `tech_manual` disables it | Does not swap already-chosen grand doctrines or sub-doctrines mid-campaign |
| Research | Engine procedure, weights from data | `world_technology.rs::pick_research`, `research_preferences`, `ai_will_do_weight` | Each researchable technology scores its full `ai_will_do` (base `factor`, then every `modifier` whose conditions hold) × `1 + research_weight_factor/100` from the country's active `ai_strategy` plans, ÷ `1 + RESEARCH_AHEAD_OF_TIME_FACTOR` per year before its date (technologies more than `MAX_AHEAD_RESEARCH_PENALTY` years ahead are skipped), × `1 + RESEARCH_YEARS_BEHIND_FACTOR` per year after it, × `1 + RESEARCH_LENGTH_FACTOR × BASE_DAYS/(BASE_DAYS + days)` (shorter research scores higher) and × `1 + RESEARCH_BONUS_FACTOR × speed bonus`. A `research_tech` entry is taken first. Next comes a technology for a short resource ([rule](#resource-research)). Among the scores within `RESEARCH_WEIGHT_TRUNCATION_THRESHOLD` of the best, a fixed hash of country and day picks one | Yes (engine rule; the combination of the factors is ours, their values and the strategy entries are the original's) | The original's category needs (`RESEARCH_NEEDS_FACTOR`, doctrine need gains), ahead-of-time bonuses and XP use are not weighed; the weights are not refreshed every `RESEARCH_DAYS_BETWEEN_WEIGHT_UPDATE` days but computed when a slot frees up |
| Declaration of war | Self-written | `country_ai.rs::pick_war` | Neighbors, strength comparison (`ATTACK_RATIO` 1.8), ideological aggressiveness, world tension, guarantor states. Countries with historical plans are excluded and driven by focus scripts instead. Justifies first, then declares war (`JUSTIFY_DAYS` 120) | No | Only neighbors and strength are considered; no diplomatic intent, no alliance plans |
| Diplomacy and blocs | Self-written | `country_ai.rs` (guarantees, calls to join the war, ceasefires) | Guarantees, alliance calls to join the war, ceasefires, and, after a state collapses, dividing its land by land distance | No | The division rule can give weak countries many provinces (in an evaluation, the Netherlands received 135 German provinces); not yet verified |
| Recruitment | Engine procedure, role weights from data | `world_recruitment.rs::recruit_by_role`, `sim.rs::recruit_ai_divisions` | Each country recruits at most 1 division per day when manpower and equipment suffice. The `role_ratio` values of the active strategy plans (summed per role, negatives as zero) are the wanted shares; the role furthest below its share of the fielded divisions is recruited, with the country's first own template of that role (the built-in one when it has none). Roles the engine has a template kind for: infantry/militias, garrison (priority 0 templates), armor (needs a tank technology), cavalry, motorized/mechanized/mobile, paratroopers. Without any usable ratio the old cadence applies (armor every 6th, cavalry every 8th/10th, else infantry) | No | `ai_templates` target templates (match scores, upgrades) are not read: the AI never designs templates, it recruits the ones it has; marines, mountaineers, anti-armor and the naval roles have no kind here and are ignored; the role of a template is read from its kind, not matched against target templates |
| Production allocation | Engine procedure, weights from data | `modifiers_rebalance.rs::planned_production_shares`, `strategy_production_preferences`, `apply_min_factories` | At the start and each month the AI's military factories follow what its army lacks (2026-12-10; replaces the fixed weight table): land equipment wants a stock of `NAI.PRODUCTION_EQUIPMENT_SURPLUS_FACTOR` (0.8) times the kit its fielded and training divisions use; trains the railways' need plus the same surplus; aircraft `NAI.WANTED_LAND_PLANES_PER_DIVISION` (20) per division less the planes in wings and reserve, shared among fighters, CAS and bombers. Each gap is priced at its line's cost and scaled by the `equipment_production_factor` entries of every `common/ai_strategy` plan whose `allowed` and `enable` hold (`+20` is a fifth more); factories go out in proportion (largest remainder), and `equipment_production_min_factories` (and `_archetype`) then raise kinds to their minimum. Only lines that can produce count. A modular tank chassis cannot be built as a category line, so the AI designs its own tank (`ai_tank_design.rs`): it spends army experience, like the player's designer, on the newest chassis it has researched, fills only the slots that complete it with the unlocked module of the best combat value for its cost, and points its tank line at the best ready design; it designs again when a newer chassis is researched. Other native-model families (rocket artillery, mechanized and the like) still get no factories. Strategy roles map to engine kinds (`infantry`, `support`, `artillery`, `armor`, `motorized`, `anti_tank`, `anti_air`, `fighter`, `cas`, `tactical_bomber`/`strategic_bomber`, `scout_plane`, `air_transport`, `train`) | Countries flagged as legacy production AI keep the old fixed table | `abort` is not modelled; roles with no category line (heavy fighters, naval and carrier aircraft, convoys) are ignored; ships and named tank models are not allocated here With no gap, a kind already stored to twice its wanted stock is not built, and with every store full the factories stand idle; a country with no kit in use stores rifles for one new division (2026-12-18). The wanted stock also includes the kit of the division the recruitment role strategies will raise next (`planned_recruit_template`), and the pieces of it still missing get as many factories as all the other gaps together, so the reserve for the whole army cannot swallow the factories while the next recruit lacks its equipment (2026-12-19; Historical 1,100 days: armor divisions 49 → 58, motorized 17 → 29, divisions 3,126 → 3,334). Historical 1,100 days with tank designs: armor divisions 58 → 97, motorized 29 → 34. Division counts hide the kit size, so read them with the cost of the tanks and motorized kit in the templates in use (tank and motorized factory work, design cost × pieces): Germany 16 divisions of 240 tanks and 90 motorized (about 3.8 million), Italy 28 divisions of 60 tanks and 70 motorized (about 1.8 million), the United States 15 of 360 tanks and 140 motorized (about 3.3 million). Italy has more armor divisions but a light template, and invests under half of Germany's total. |
| Construction | Engine procedure, targets and weights from data | `country_ai.rs::plan_ai_build_queue`, `ai_build_strategy.rs::ai_strategy_project`, `sim/ai_build.rs` (optional, off by default) | Shared queue, at most 15 civilian factories per project. Per project, first the country's active `ai_strategy` plans: a `building_target` kind below its count (levels over its states plus queue) is built first; otherwise one `build_building` entry that is not already queued and has a place to go (its `target` state or province, else the best open state: core first, then higher infrastructure) is chosen by weight, the engine's factory rule standing in for the original's dynamic strategies at weight 1. Without a plan entry the old rule applies: when threatened (war, tension ≥ 500, etc.) or when civilian factories ≥ 2× military factories + 10, military factories; otherwise civilian. Core states first, then states with high infrastructure | Yes (engine rule; the targets, weights and places are the original's) | Ids the queue cannot raise (`fuel_silo`) and the original's building conversion are not handled; the NAI building constants (`NUM_FACTORIES_IN_STATE_TO_WANT_ENERGY_REDUCTION` and similar) are not read; targets count only slot-taking kinds; resources are not considered |
| Trade | Self-written | `sim/trade.rs` | Each day, resource buy and sell orders are matched first-come, first-served by country ID | No | The buyer order is fixed and does not consider who needs the goods most; transport ships are not considered |
| Front allocation | Self-written | `sim.rs::ai`, `assign_theatres`, `assign_fronts` | Divisions across the country are assigned to fronts through a flow field; border divisions attack when adjacent to an enemy province; once in combat they stop marching | No | No reserves, massing or coordination; campaign plans (defense lines, attack lines, spearheads) are not used |
| **Attack assessment** | Self-written (new) | `sim/combat.rs::attack_target` | AI divisions attack only when the attack power of the stack they stand in, with the modifiers a battle applies to attackers (the target's terrain defence, fort penalty, river crossing), reaches the set share of the target province's defence power | **Yes**: `Defines::ai_attack_min_ratio` (default 300, 0 disables; `eval --attack-ratio`) | Estimate from summed division attack and defence numbers, not a simulated battle: no entrenchment, tactics, air support, weather or supply; the stack's attack is counted whole for each target it could take |
| Tactical directives | Self-written | `country_ai.rs::ai_tactical_directives` | LastStand when the capital or a high-value province is attacked; ForceAttack when armored divisions break through, consuming command points | No | — |
| **Naval invasion** | Engine strategy (self-written) | `sim/ai_naval.rs` | Scores real ports and sea routes; holds land-combat reserves; assembly leases; multi-wave reinforcements with valid supply; departs through the player's formal process | No (player-controlled countries do not trigger it) | Sea and air dispatch share operational targets; cross-country supply through allied-controlled ports is still bounded by the existing endpoint boundaries; strategy quality awaits long-term acceptance |
| Air and naval missions | Engine strategy (self-written) | `sim/ai_joint_operations.rs` | Based on actual landing/airborne, transport and front needs, arranges patrol, escort, landing support, interdiction, air superiority and air support; allied operations against the same enemy can coordinate | Player-controlled countries and `ai_legacy naval` do not trigger it | Existing formal missions, actual sea routes and air range remain hard constraints; strategy quality awaits long-term scenario acceptance |
| Airborne | Self-written + data | `sim/ai_airborne.rs` | Legal templates and paid training, airfield assembly, preparation and formal airdrops; targets are handed to joint air allocation | Player-controlled countries do not trigger it | One operation per country, at most two divisions per operation; only for countries with the paratrooper technology; the full takeoff thresholds and failure release are in [AI airborne strategy](#ai-airborne); transports and air supply in [Air transport](#air-transport) |

<a id="ai-inventory-评测与开关"></a>

### Evaluation and switches

- `aoww eval` takes its scenarios from `--scenario` files and prints a score table. The recorded baselines of the original batches were removed on 2026-11-21 (git history keeps them); record a fresh baseline under `target/verification/` when comparing AI changes.
- "Attack assessment" has a runtime parameter, `ai_attack_min_ratio`. The three rules added on 2026-10-01 (attack assessment, production gap, naval invasion) can be switched back per country to the old AI (`eval --old-ai`, see the end of this section). The other self-written rules do not have switches yet.

<a id="ai-inventory-规则级开关与测量方法"></a>

### Rule-level switches and measurement method

The syntax for `--old-ai` is `TAG` or `TAG:rule+rule`. Rules can be `attack` (attack assessment), `production` (production gap), `naval` (naval invasion) and `build` (construction extension); writing no rule means all of them. For example, `--old-ai FRA:build`.

**A single battle result is chaotic.** Using the same scenario and changing only the start date (days 1240 to 1320), the German–French war result can change from France holding out to France collapsing (net province change from −8 to −232). So whether a rule is good cannot be judged from one battle. Evaluation must average over several start dates. The start date is used as a random seed; the original `ai-sweep.sh` used 8, which was removed on 2026-11-07. More samples give a more stable result.

<a id="ai-inventory-建造扩展先不启用"></a>

### Construction extension (not enabled for now)

`sim/ai_build.rs` lets the AI build land fortresses on border provinces when threatened (up to level 6 in wartime, up to level 3 in tension; each level reduces the attacker's attack by 15%, up to −85%, at a cost of about 5% of a factory), and fills infrastructure in core states that have industry. It is controlled by `Defines::ai_build_defences`, which defaults to off. `eval --build-defences` turns it on, and `--old-ai TAG:build` can switch off this one item for a single country.

Measurement (1939 Germany vs. France, average over 8 start dates, France's net province change after 100 days):

| Condition | German full-strength divisions | German net provinces | French full-strength divisions | French net provinces |
|---|---|---|---|---|
| All new AI (including construction extension) | 30.6 | +73.8 | 1.0 | −74.0 |
| France only switches off construction extension | 34.6 | +86.4 | 0.9 | −91.4 |
| France all old AI | 12.1 | −71.2 | 2.4 | −2.6 |

- The construction extension helps France slightly (−74 vs. −91), but the sample is only 8 runs and single-run results swing between −5 and −229, so **the difference is within noise and does not prove effectiveness**.
- The cost is measurable: after three years, German military factories are 43 vs. 48, and American 81 vs. 93 (about 10% fewer), because fortresses and infrastructure take up construction capacity.
- The same measurement also shows that when France uses the entirely old AI, it holds down a Germany that uses the new rules (German net provinces −71). This is the opposite of my earlier battle (old Germany lost to new France). It means the conclusion "the new rules are stronger overall" is currently supported only by a single scenario with a small sample. It needs a larger-sample recheck and cannot be treated as settled.

<a id="ai-doctrine-development"></a>

<a id="resource-research"></a>

### Resource research (engine rule, 2026-12-17)

The original script weights leave the excavation technologies far below the other industry technologies, and `RESEARCH_NEEDS_FACTOR` (need by technology category) is not modelled. Instead, a country whose last trade settlement left it short of a resource it mines at least 10 units of takes, for a free slot, the first researchable technology (load order) that raises that resource and is not ahead of its year. It studies one such technology at a time, and a `research_tech` plan entry still comes first. Ten units is the least output from which a 10% level adds one.

A country short of rubber that holds a synthetic refinery also takes a refining technology, whatever it produces (2026-12-18).

<a id="air-wings"></a>

## Air wings (engine rule, 2026-12-18)

A country's reserve of fighters, CAS or strategic bombers that holds a full wing (`AIR_WING_SIZE`) forms one, through the same order a player gives, at the country's air base with the most free room (200 planes a base level). At most one wing per kind a day. No wing is formed while the fuel store is below half of the base capacity. Countries under player control and governments in exile are left alone; transports belong to the airborne planner and scouts to no planner. A new wing stands by; [joint tasking](#ai-joint-operations) gives it a mission in war.

<a id="air-allied-fronts"></a>

### Allied fronts (own design, 2026-12)

A country's air wings used to serve only its own land fronts and sea lanes, so a country with no front of its own (Italy, the United States, an exiled France) kept every wing on standby while its allies fought. The joint dispatch now adds the land fronts of every partner (`ai_joint_partners`: an ally at war with a common enemy) to the country's plan at half the front's weight, so the country's own fronts still come first. The wing is then placed by the usual rule: a base that reaches the front's provinces, counting airfields held by allies as the country's own, so wings fly to an allied airfield and fight the common enemy. Mission orders keep the legality checks of the player's orders.

<a id="air-strategic-targets"></a>

### Strategic targets (own design, 2026-12)

The joint dispatch knew only fronts, operations and sea lanes, so a strategic bomber wing with none of them in reach stood by, although a raid needs no front. Such a wing is now sent to bomb industry: each air zone that holds states of a country at war with the wing's own, with civilian or military factories in them, is a target (`bombing_zones`). The zone with the most factories for each bomber wing already sent there comes first, and the wing must reach at least one of those state capitals from its own base, or from another usable base with room. Fronts and lanes still come first, the 20-day stay applies to raids too, and other wing types are not sent.

<a id="air-home-defence"></a>

### Home defence (own design, 2026-12)

The joint dispatch sent fighters only to fronts, operations and sea lanes, always on air superiority, so nothing met the strategic bombers over a country's own industry. It now sends interceptors first:

- A zone is raided when the country holds a state with factories in it and an enemy's strategic bombers flew a bombing mission there at the last settlement (`zones.bombers`, saved). The threat is the planes of those wings.
- The most threatened zone comes first. It gets fighter wings on `Interception` until they have as many planes as the bombers. A wing needs the usual base in reach of one of those states.
- Standby wings go first, without a limit. Wings on another mission give at most a third of the country's fighter planes (`HOME_DEFENCE_SHARE`), counting the interceptors already in place, and only after 20 days in their region.
- Interceptors stay while the zone is raided, and through a pause for their first 20 days there. After that the normal plan may take them back.

Only the country's own states count, not an ally's. The player's wings keep their orders.

<a id="air-refuge-base"></a>

### Wings without a base (own design, 2026-12)

A wing whose base was captured or has no airfield cannot fly, and used to stay that way whenever its country had no front to serve (the dispatch stopped at an empty plan). The dispatch now moves such a wing to the nearest base with room for it among the country's and its allies' bases, with or without a front. A wing on a usable base is not touched. In the 1,461-day historical run the planes blocked by an invalid base fell from 816 to 200.

<a id="air-zone-stability"></a>

### Air zone stability (own design, 2026-12)

The joint dispatch used to re-sort every wing each time it ran, so a wing could change region every few days; each change restarts the region-change recovery (`days_in_zone = 0`) and cuts its sorties. In a Historical run the German wings averaged one day in their region at day 1,100. A wing that took its region less than `AIR_ZONE_MIN_STAY_DAYS` (20) days ago now keeps it while the plan still has a priority for that region and the same order is still legal; it counts toward the region's share like any assigned wing. Wings the plan no longer wants there, or whose order became illegal (out of range, no base room), are moved as before.

<a id="peace-training"></a>

## Peace training (engine rule, 2026-12-18)

A country with no war puts its wings on `Training` until each reaches `AIR_WING_XP_TRAINING_MAX`, then stands them by, and puts its idle divisions into one exercise army (named `Exercise`, exercising, no commander and no plan; any other army of the country is never touched). The army is kept: new idle divisions join it, a division that reaches the exercise level cap (`TRAINING_MAX_LEVEL`) leaves it and goes back to the AI, and the army is disbanded only when empty, when the country goes to war or when fuel runs short, so army ids are spent a few times a war, not daily. No exercise army is started past id 60,000 (65,535 means "no army"). Training uses only a surplus of fuel: it starts with the store at three quarters of the base capacity and stops below three fifths. The planner runs right after the war declarations and before the tactical directives, so a war frees the divisions the same day. Wings tied to a carrier, in a raid or in carrier recovery keep their orders; transports and scouts are not trained (reconnaissance gathers intelligence only on a country at war). Countries under player control keep their own orders; governments in exile and countries on the naval rules are only stopped. Training costs aircraft accidents and exercise equipment attrition, so a long peace leaves fewer new divisions: in the 1,100-day Historical run 3,126 divisions instead of 3,375, with average experience 3,293 instead of 1,418 (590 at the cap against 5).

## AI doctrine development

`tick_doctrine_ai` runs daily right after research for living AI countries (`human_country != Some(c)` and `!tech_manual[c]`). Candidate node IDs are pre-sorted lexicographically so `HashMap` order never affects choices:

1. **Missing grand doctrines**: For each folder (`land`, `naval`, `air`, `special_forces`) where the country holds no grand doctrine yet, eligible grand doctrines (`available == true`, branch XP ≥ scaled `xp_cost`, finite `ai_will_do` weight > 0) are scored and the highest-weight option (lexicographically smallest ID on ties) is adopted, deducting XP and running any `effect`.
2. **Track sub-doctrines**: For each active track on an adopted grand doctrine that has no sub-doctrine selected yet, eligible sub-doctrines (`resolve_sub_doctrine(..., paid = true)` and finite `ai_will_do` weight > 0) are scored and unlocked via `set_sub_doctrine`, deducting branch XP and immediately applying any banked mastery.

<a id="ai-attack-assessment"></a>

## AI attack assessment

The engine's land-combat formulas are consistent with the wiki (Land battle page), but originally the AI's border divisions attacked whenever they were adjacent to an enemy province (`attack_target`). The 1939 Germany–France war evaluation (`eval --scenario france39 --from-day 1280`) showed that dozens of divisions on each side were packed into fewer than 15 frontline provinces, about 30 divisions per province. Over 120 days both sides lost about 90% of their troops and the front barely moved. 96% of the losses came from frontline combat, not from supply or movement.

<a id="ai-attack-assessment-规则"></a>

### Rules

`Defines::ai_attack_min_ratio` (per mille, default 300; **this is not a define from the game files, it is an engine heuristic**; 0 means always attack, as before). Non-manual (AI) divisions attack only adjacent enemy provinces `p` that satisfy the following:

`attack power of the own stack × (1 − target province bunker penalty) × 100 / target terrain defence % × (1 + river attack modifier) ≥ ratio/1000 × defense strength of target province`

The own stack is the non-manual divisions in the province on the same side, with their experience-weighted attack numbers. (Until 2026-12-10 the rule compared the own province's defence strength with the target's.) The default was set on the four limited wars of `eval --scenario all` (120 days): at 300 Germany takes Poland (+149) and advances in France (+69), the Soviets take Finland and Japan gains 36 provinces in China; at 600 France collapses (+614) but Poland is only +24; at 1000 Germany loses ground in France (-35). Single runs jump between a stalled front and a collapse, so the threshold is not fine-tuned. `eval --attack-ratio` and `--build-defences` did nothing before the same day (the override silently failed on shared data); earlier runs with them are void.

The bunker penalty uses the same `LAND_FORT_ATTACK_PENALTY` (per level) and `LAND_FORT_MAX_PENALTY` (cap) as combat. Targets that do not satisfy this are not selected. If none satisfy it, the divisions hold position and the opponent must attack; when attacked, they defend as usual. The player's frontline orders, move orders and manual divisions are not affected.

<a id="ai-attack-assessment-近似与未做"></a>

### Approximations and omissions

- The "defense strength of the province the division is in" is used as a proxy for troop strength. Terrain, rivers, plan bonuses and air support are not calculated.
- Main attacks and feints are not distinguished; there are no reserves, massing or coordination. The AI still does not use campaign plans (the player's frontline and attack lines).
- Both sides' AIs use the same rule, so on a balanced front they may wait for each other.

<a id="ai-naval-invasion"></a>

## AI naval invasion

Computer-controlled countries carry out landings and the following waves along the same `create_naval_invasion` / `execute_naval_invasion` flow as the player, in `crates/core/src/sim/ai/ai_naval.rs`. Operations that the AI claims for itself are consolidated daily, and planned or advanced once every 5 days. The following is the engine strategy explicitly listed on 2026-10-26. It uses the existing country and technology transport caps, preparation time and the formal pre-departure checks, and does not claim to reproduce the original AI.

<a id="ai-naval-invasion-规则"></a>

### Rules

- **Operational reserve**: planning starts only when the home territory has at least 8 living divisions. Normally at least half are kept; when there is an enemy land border, at least three quarters are kept; in both cases at least 4 divisions remain. So limited flank forces can be committed alongside land combat. Each wave, and the total in transit, is still bounded by the current country and technology caps.
- **Real ports and routes**: departs from an actual port that can be reached from the capital over controlled land, with positive throughput and supply of at least 80%. Targets are only enemy ports, or adjacent beachheads where a port can be captured. Provinces already in contact with our own land front do not get a separate sea attack. Exit-port searches look for politically passable real sea routes; straight-line distance is not passed off as a route, and unknown sea areas or closed straits are not crossed.
- **Bounded planning budget**: each country searches at most 8 source ports and 32 targets per round. Sources are sorted first by ready division count, home distance and port ID; targets are sorted first by beachhead reinforcement, port, VP, air projection and garrison. A nested rotation by `day/5` is then used, so that with fixed inputs every source/target batch combination comes up in turn and no other ports are permanently skipped. Ports and targets with existing assembly leases have priority and remain stable. Each source uses at most one Dijkstra run to find the real sea routes to all of that round's targets, which avoids repeatedly traversing all ports in large-power or multi-country wars. Garrison strength and counts are indexed once per country per round, rather than rescanning all divisions for each target.
- **Target scoring**: +500 per port level, +50 per VP point (up to 50 points), + the number of sorties for actually available air superiority or CAS projection (up to 1000), +1000 for sea control currently along the route, −2500 per garrison division, −1 per kilometer of actual sea route. A province whose garrison exceeds twice the available wave capacity is not attacked directly. Ties are sorted by sea distance, target province and departure port ID; container and unit iteration order does not affect the choice.
- **Real troop selection and assembly**: only idle home-based divisions with at least 80% strength and at least 70% organization, not in an army, and not in a campaign, sea-transport or airborne plan or in flight, can be claimed. Manual orders not claimed by this AI are always kept. When a port has fewer than two divisions, candidate divisions from the same land region are moved to that port, within limits. Assembly, preparation and transit are all recorded with persistent leases of owner, division, port and target, so an existing assembly does not get extra troops and ports are not switched back and forth because of temporary score changes.
- **Formal departure**: after preparation completes, the source, target, divisions, political sea route, the actual sea control along every sea area passed, and the transport ship budget are all re-verified. If sea control is missing, preparation progress is kept while waiting for the fleet to actually arrive. If the sea route is closed, the identity or target has become invalid, or there are too few ships, the operation is cancelled and only the divisions originally claimed by the AI are released. After launch, the transit still takes time on the real route, occupies actual transport ships and can suffer losses; nothing teleports.
- **Multi-wave reinforcement**: priority goes to reinforcing ports that are now actually controlled by us, are not land-connected to the home territory, and still have an enemy border in the same land region. The port must receive funded sea supply that is valid that day, with supply of at least 80%. The friendly divisions in each beachhead region, both present and in transit, are topped up to at most twice the current per-wave cap. Reinforcements likewise build formal preparation and transit. A port that has been lost, lacks ships, has lost supply, or has a neutral target cannot count as a valid beachhead. Actual friend or foe is not inferred from legal all-country status.
- **Landing and takeover**: after actually arriving at a controlled beachhead, only divisions holding this AI's lease are handed back to the front AI. When a player takes over the country, changes a division's manual destination, or places a division into an army, the original lease becomes invalid; the taker's orders are not cleared. Human countries, and any country under manual control of recruitment, construction, production, focus or technology, never have new landing operations created automatically.

<a id="ai-naval-invasion-说明与近似"></a>

### Notes and approximations

- Plans, assembly and transit targets are shared through the core's common interface for naval and air strategic dispatch coordination. The dispatch order itself is not evidence of achieved sea control. Sea combat, sinkings, crossing time and beachhead combat are still handled by [naval invasion](navy.md#naval-invasion).
- For scripted or player-created landing plans without an AI lease, the AI does not take over their preparation, cancellation or members. A lease only stores operation identity; it does not copy divisions, port capacity or ships.
- Sea supply is currently funded through the import and export endpoints we control. The reinforcement strategy does not pass off allied-controlled ports as our funded ports. This existing supply boundary and the full strategy for cross-national shared ports should be understood separately.
- Synthetic cases cover real ports and sea routes, closed straits, land-combat reserves, sea-control waiting, real ship counts, manual and airborne exclusivity, two-wave real transit, same-day supply loss, beachhead caps, and 1/24-thread continuation after save and load. Native cases check historical ports and formal plans. Actual run results are governed by [current status](current-status.md). Long-term strategy quality and desktop operation are not replaced by these cases for acceptance.

<a id="目标决议候选准备"></a>

## Target-decision candidate preparation

The preview only builds the candidate sources needed for the target description, and each time it still reads the live World. Candidates, the AI decision order, rules and save semantics are preserved. No gameplay state cache is introduced. The naval, airborne and joint-operations strategies are connected through the bounded engine rules listed on this page; long-term strategy quality and broader cross-country supply scenarios still need separate acceptance.

<a id="ai-airborne"></a>

## AI airborne strategy (engine rule, v213)

The AI evaluates new airborne operations once every five days, with at most one per country at a time and at most two divisions per operation (still bounded by the plan and division caps in the data). Existing operations advance daily. It selects an enemy port, a victory point, or a bridgehead adjacent to the home country's land only when the country is at war, has a real, available and standing-by transport regiment, and the airfield province is still controlled by the home country and has supply. Targets are ordered by victory points, ports, army support, coordination with existing landing targets, garrison and actual distance; ties are sorted by province or airfield ID. A two-division raid does not choose a target whose known garrison is more than two divisions. These caps and scores are explicitly listed engine strategy, and do not claim to reproduce the original AI.

Existing paratroopers must be available, with sufficient strength and organization, and must not be manually managed or be in an army, campaign plan, landing, other airborne operation, raid or ongoing transport. Divisions are moved only over home-connected land toward the real airfield where the transport aircraft are located, with no instant transfer. The airfield's actual reachable transport capacity must be enough to carry the division's real establishment. When no suitable paratroopers exist, the AI selects an existing airborne-capable establishment, or uses a battalion-of-paratroopers draft through the formal template order: technology/DLC, configuration, experience and special-forces caps are all re-verified, and normal army experience is paid. The formal `Recruit` training queue is used only when manpower and qualified equipment are sufficient. Manpower, equipment and training time are paid through the normal training process, and no completed divisions are created directly. Ordinary real-time AI recruitment excludes the paratrooper template, to avoid bypassing this training path.

After assembly arrives, the formal `create_air_invasion` is created, specifying the actual transport wing at the assembly airfield. Preparation days, aircraft range, weather and congestion, air superiority along the whole route, fuel, command points, and used and reserved aircraft are all re-checked by the existing `execute_air_invasion` and physical flight path. During assembly and preparation, the operation's target is public to this country's joint-operations mission allocation. Without air superiority it waits, and it cannot take off directly through AI strategy or reuse a busy wing. Takeoff, arrival and return are preserved in the existing flight ledger.

The AI operation separately stores its own claimed divisions, airfields, targets and plan identity, along with the creation day and deadline. The deadline is frozen at creation as "required training days + twice the airborne preparation days + seven days of waiting". If the target is no longer an enemy, the base is lost, or the deadline passes, operations not yet taken off are cancelled, and only the own leases still holding their original orders are released. Flights already airborne first complete normal delivery or return handling; after arrival the divisions are handed back to the front AI. If the player changes orders, moves a division into an army, or takes over the country, the automated lease is abandoned, and the player's new orders are not overwritten. Current format validation checks ordering and uniqueness, ownership, dates, actual airfields and plan or flight identity. Save-and-load continuation does not recruit again or charge again.

Synthetic regression coverage includes real training cost and time, rejection of locked or insufficient resources, ground assembly, preparation, the actual takeoff threshold, cancellation and overdue handling, player takeover, full save and load, and 1/24-thread consistency of hourly flight. Results of concentrated runs are governed by [current status](current-status.md).

<a id="air-transport"></a>

### Air transport (2026-12-19)

Airborne operations, and the transports they need, are for countries that have researched the technology that unlocks the paratrooper battalion (`aoww_world::helpers::paratroopers_researched`). The `Historical` start gives it to the Soviet Union and Japan; Germany's data sets it only in the 1939 start, and Britain, the United States, Italy and France must research it. The AI does not research it for this.

- **Production**: such a country wants `paradrop_min_planes` times one and a half transports (75) in wings and reserve, priced like any other gap; when the gap is short of one factory's worth it still gets one factory, taken from the largest share. A country without the technology wants none.
- **Wings**: a reserve of that many transports forms one wing (`transport_wing_size`), at the air base with the most room.
- **Air supply** (`ai_air_supply`): a country at war with no airborne operation under way sends each idle transport wing, worst zone first and one wing a zone, to an air zone where its divisions are short of supply by at least 500 per mille (sum of the shortages), if the wing's base reaches it and the command power covers it. With no such zone the wing goes back to standing by. Wings an airborne operation holds, wings on a raid and player-controlled countries are left alone. The delivery itself is the existing air supply mission.
- **Research** (`paratrooper_wanted`, in `pick_research`): the paratrooper technology comes first, as a `research_tech` entry does, for a country whose active `ai_strategy` plans weight it by 100% or more (the data gives Germany +100% from 1937.5.1, so its battalions stand before it attacks) and for any country at war from 1940 (the year the other great powers raised parachute units in earnest; our own date, not from the data). A smaller weight stays a weight.
- **Before the war**: with the technology and transports for one operation (`paradrop_min_planes`) in wings or in store, a country has one paratrooper division raised every five days it has none (`prepare_ai_airborne`), through the same template and paid training as an operation does, so the first operation does not wait for training. It stops at one division that exists or is in training.
- Historical 1,100 days: Japan and the Soviet Union have a transport wing of 75 and 78 aircraft from about day 730; Japan and Germany (80 aircraft from the start) airlift supply; one Japanese airdrop landed. Before this, no airborne operation happened in 1,100 days: the only transport wing in the world was Germany's.

<a id="ai-tank-design"></a>

## AI tank design (engine rule, 2026-12-19)

A modular tank chassis (for example `light_tank_chassis_1`) cannot be built as a category line: with no design, production reports "anonymous production model is incomplete". Only fixed models such as `light_tank_equipment_1` can. Before this rule Germany, Britain and Italy built no tanks at all, because only the USA, Japan, the Soviet Union and France had tank designs scripted.

- **Who and when**: every living AI country whose production the AI manages and that holds army experience, each time production planning runs (`ensure_tank_design`).
- **Which chassis**: the newest one it has researched, and only if it is newer than the chassis of its best ready design. The design is made again when a newer chassis is researched.
- **Modules**: only the slots needed to complete the design are filled, each with the unlocked module of the best combat value for its cost (soft attack, hard attack, defense, breakthrough and armor, per 100 of factory cost).
- **Cost**: army experience, the same as the player's designer pays (`create_player_design_with_upgrades_and_mio`); with too little experience nothing is made.
- **Which lines the AI manages**: open-ended category lines, as before (anonymous ones, `design_id == 0`), and tank lines on a design whose name starts with `AI ` (the prefix `AI_DESIGN_PREFIX`). Scripted and player designs and finite script orders keep their factories and progress. The tank line is pointed at the best ready design, chosen by the newest chassis, then the best value, then the highest id.
- **Result** (Historical 1,100 days): armor divisions 58 to 97, motorized divisions 29 to 34. Taking the resources each division type costs into account (tanks times their cost), Germany fields 16 armor divisions with 240 tanks and 90 motorized vehicles each, about 3.8 million in cost; Italy 28 divisions with 60 and 70, about 1.8 million; the USA 15 divisions with 360 and 140, about 3.3 million. Italy has more armor divisions than Germany, but light ones: the count alone does not rank armies.

<a id="air-fuel-lift"></a>

### Air fuel lift (engine rule, 2026-12-19)

A transport wing on the air supply mission now carries fuel as well as supply, for any country (the AI or a player), in the same daily flight; no new mission and no new saved state.

- **Cargo**: each surviving transport sortie carries five units of fuel (`AIR_FUEL_UNITS_PER_SORTIE`), so a wing of 75 carries up to 375 units a day, about the 379 units an average division's buffer holds (one unit a plane in the first version, 2026-12-19, moved too little). The original game gives no figure; the number is our own. The default air supply cargo (`air_supply_scale` 0.01 of supply a plane) would carry under one unit a wing, so fuel is counted by the sortie, not converted from supply.
- **Who gets it**: the divisions in the target zone that the wing's transports reach and whose owner the wing's owner may supply (the same test as air supply), and that hold a fuel buffer with room. Divisions that burn no fuel (infantry) have no buffer and take none. The emptiest buffer (stored over capacity) is filled first, the lowest division id on a tie.
- **Cost**: the fuel comes out of the wing owner's national stock, and no more than the stock holds is carried. Each buffer takes at most its room.
- **Order**: fuel first. The share of the flight's cargo that was fuel is taken off the supply the same flight delivers.
- **AI** (`ai_air_supply`): a division whose buffer holds under 30% of its capacity counts as wholly unsupplied (1000 per mille, `AIR_FUEL_LACK`) when the AI picks the zone for an idle transport wing, so a zone of tanks without fuel outranks one of half-supplied infantry.
- **Result** (Historical, 1,100 and 1,600 days): the lift still moves very little, under 200 units more than the earlier version by day 1,100 (961,984 against 961,802 units delivered to buffers in all). A wing of 75 transports covers one division's buffer a day.
- **Where the fuel shortage is** (read from the saves, 2026-12-19). A count of empty division buffers overstates it: at day 730 ten of the Soviet Union's fifteen empty buffers belonged to divisions on peacetime exercise (#216), which burn more an hour than the buffer refills while the national stock sat above its cap, and four of Italy's five empty buffers at day 1,100 were idle divisions with a 10-unit buffer that had neither been refilled nor consumed from for about 530 days. The real shortages are national: by day 1,600 the stocks of Germany (0 of 800,000), France (0 of 600,000, in exile) and Czechoslovakia (0 of 200,000) were gone, and Japan's five divisions overseas had no supply route (their buffers were empty and unchanged between day 1,100 and 1,600). Germany's stock fell from 569,197 to 1,971 between days 1,100 and 1,461, and of what left the stock about 2,584 units a day went to airfields and 271 a day to the army (none to the navy); from day 1,461, with nothing in stock, airfields still took 347 a day against 13 for the army. Aviation is where the German fuel goes, and the airlift cannot change that.

<a id="ai-allied-reinforcement"></a>

## Follow-up reinforcement through allied ports (engine rule, v214)

When an AI force is fighting in overseas allied territory, follow-up reinforcements can be sent through that ally's port, using the assembly, preparation, boarding, sailing and disembarkation flow of [AI naval invasion](#ai-naval-invasion). Nothing moves instantly.

- **Target port**: a port controlled by that ally, not at war with the AI, through which the home country's sea supply is being delivered today (see [allied port receipt](economy-supply.md#allied-ports)), and with a sufficient supply rate.
- **Shortfall**: the theater is connected land controlled by that ally, departing from that port. Shortfall = number of enemy divisions on the theater border − number of friendly divisions in the theater (home, that ally and other allies). Home divisions already at sea heading for the theater also count as friendly. Admission additionally requires that the theater already contain real combat strength and home-country entity divisions that are not in sea transit. Allied units, zero-strength divisions, home divisions in disconnected theaters and waves in transit cannot substitute for this prerequisite. Real sea supply on the day still has to pass this check.
- **Quantity**: at most one transport lift per instance, meaning the existing landing plan's division cap and what the transport ships available at the time can carry, capped by the shortfall.
- **Frequency**: considered only on every other planning round (every 10 days), so at most once per 7 days, and only one landing plan at a time.
- **Home forces**: the existing rules apply; forces kept at home are not dispatched.
- **Landing target**: a plan may point to an ally's coast that is not at war with the home country. On arrival, troops land directly, just as at a home port.

The weights and tie-breaking are a self-designed strategy and do not claim to equal the original AI.

<a id="ai-joint-operations"></a>

## Joint sea-land-air dispatch (engine rule, v213)

[Live lanes](../crates/sim-ai/src/ai_joint_operations/lanes.rs) come from surviving
supply shipments, active trade contracts and funded troop crossings. A lane
must still be open. An embargo, invalid port or cancelled trade removes its claim.
Partners share routes against a common enemy. The importer's extra weight for
critical imports stays private. A shipment starts at 100 points plus four per
convoy up to 25. Supply disruption adds up to 100. Troop crossings contribute
200 points each to escort and operation priorities.

The first eligible screen fleet in a zone with live traffic can provide escort.
Submarine raiding has its own assignment count. Existing surface assignments
contribute alongside new orders. A surface assignment raises the live-lane
weight for air support by half. The allocator maps actual sea waypoints into
their air zones and requires coverage there. A mixed coastal zone can still
receive a compatible land mission if the wing can reach a real front there.
A sea-only zone cannot use that fallback. Shared airfield reservations follow
country order. These scores rank legal orders and confer no combat bonuses.

Workers may plan air orders from the same initial airport loads. Each proposal
records all source bases and every eligible destination, including full bases
that an earlier country could vacate. At commit, a changed load at any of these
bases triggers a fresh plan for that country. Unrelated reservations remain
valid. Single-worker dispatch uses the same allocation directly in country
order. The [allied airport test](../crates/core/tests/operations_contracts/ai_joint_operations_tests.rs)
compares both resulting worlds when two countries compete for the last 100 slots.


Each day, airborne and landing operations are updated first. Then the home country's available fleets and air wings are arranged according to those operations' known targets, actual sea transit, sea supply and trade routes, and enemy land borders. Countries allied with the home country that share a common enemy can provide operation targets and routes for the same war. Alliance alone does not pull them into their independent wars, and allied unit orders are not rewritten. Human countries, countries with a manual-management flag, and countries with this naval AI turned off are not dispatched automatically.

The navy selects zones by mission need and assigned load. In-transit routes take priority over general coastal patrol. Pure submarine groups interdict enemy public port approach waters, and surface groups patrol, escort or support landings. Only named fleets with real ships that are available and not reserved by combat, pursuit, raid or engineering are used. Home port transit range and the political passable route from the current physical position are both checked. At most eight priority sea zones and four alternative boarding ports are considered. Positions cannot be rewritten directly, and sea control cannot be conjured from nothing. Named fleets' zonal presence, landing sea-control judgments and mixed naval battle strength count only once they have actually reached the sea area. Anonymous legacy fleets still use the existing approximations.

Air allocation reads actual mission compatibility and range. Air superiority for airborne operations covers the whole actual route from the transport aircraft's real base to the target. Fighters must cover the actual route provinces in every airspace that needs coverage; touching a distant part of the same airspace is not enough. A new base is searched for only when the current base cannot perform the mission. Switching to a usable airfield counts against the cross-national shared slot budget for the whole round (keeping the existing rule of 200 aircraft per level). The government in exile and the host country cannot each commit the same airfield slot twice. Base admission still uses the original home and legal-host rules. It does not open arbitrary allied bases, and it does not accept a base whose state centre is still held but whose actual airfield province has been lost. Transport aircraft, raid-reserved fleets and carrier air wings are not taken over by this general allocator. All actions go through the existing `SetFleetMission` / `RebaseAirWing` / `SetAirMission` commands. Sorties, fuel, readiness and physical flights are still settled by the normal timing.

Weights, tie-breaking by stable ID and bounded search are a self-designed strategy and do not claim to equal the original AI. Tests cover player protection, busy ships, ships that have not arrived providing no sea control, actual airborne and air-superiority connection, airfield loss, allied joint wars, repeated dispatch having no side effects, and save/load and 1/24-thread continuation. Execution results are in [current status](current-status.md).
