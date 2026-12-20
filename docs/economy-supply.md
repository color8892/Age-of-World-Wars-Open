# Economy, energy and supply

## Hourly settlement and invalidation (2026-12-14)

The engine keeps three distinct layers of work. These caches are derived again on load.

- [Route projections](../crates/sim-economy/src/supply/route_update.rs) store up to three ordered root sets per owner. A changed control, rail, permission, train scale or source invalidates the owners that can depend on it. Land and sea queries share reusable projections. Last-mile spreads track the provinces and neighbours they read.
- [Domestic settlement](../crates/logistics/src/fairness/domestic.rs) joins owners that could compete for the same transit territory or recipient in either snapshot. The ordinary ground spread ends at control boundaries. Other consumers can use the full recipient index. Demand, opening credit, access, rail, source and hub changes dirty the entire affected group. Unaffected groups retain grants, physical reservations and fractional credits. The active solver preserves the original indices and ignores links to zero-demand provinces.
- Country or province count changes and a lack of reusable grants select the full solver. Rail, hub and source list edits can reuse a matching shifted suffix in independent groups. A capacity change on an owner-only capital link invalidates that owner's route projection. Shared links still invalidate transit readers. The sea stage uses the newly assembled reservations and remains global. Exact cache hits still require all inputs for the respective stage to match. With `test-support`, every partial settlement is compared with a fresh full allocation and its credits. Shared rails and convoy capacity are never independently spent by two groups.

The airport and division passes validate the same ground allocation. A reusable result requires the same supply demand, effective local supply, rail and hub inputs, projected deliveries, truck work and settled fairness state. Hourly checks also compare the effect of currently active air drops. Once the last convoy delivery disappears or a drop expires, unchanged troop positions alone cannot preserve it. A refresh reapplies existing cargo without charging another sortie. The regression cases in `crates/core/tests/logistics_contracts/hourly_supply_tests.rs` compare a warm network with a full recalculation, including repeated requests inside one hour.

Land trade checks both capitals before reusing a result for up to 45 days. Sea trade checks the ports, the selected path and the previously blocked edges encountered before the winning destination was settled. A reopened passage can improve a still-open route. Read-only queries and settlement use the same conditions. When a country leaves play, its shipping reservations and funded delivery rows are retired during reconciliation. Claims and cargo of active owners stay subject to normal validation.

Catalog modifiers follow the controller of the building's province, or of the state capital for state-wide buildings. Day and command reconciliation refresh both sides of a change in country ID order. Loading rebuilds the transient control index.

The rail export cache stores the last set of payments for busy exporters. It compares the source, allowed links, remaining slots, train scale and each request in settlement order. A different request drops the remaining payment history. Other countries can renumber links, so a matching history maps its charges to the current graph before spending. Voyage queries still obtain route details from the full solver.

An industrial organization with existing production shares can change template combat values as soon as it unlocks an equipment bonus. Recompute those values before applying completion effects, and refresh them again if the organization is reset. See `mio_trait_unlock_and_reset_match_cold_template_combat`.

<a id="resource-market"></a>

## AI allocation and material demand (2026-12-15)

[Production and trade](../crates/sim-economy/src/production.rs) share the eligibility check for named aircraft. Demand follows [the per-factory rule](#resource-demand), before today's energy and shortage penalties.

[AI planning](../crates/sim-economy/src/production_plan.rs) applies the national starting efficiency to new lines. Existing zero allocations keep their line IDs, but can receive spare factories only after a technology check. When no category qualifies, factories remain available. Explicit strategy minimums follow discretionary allocation.

At the monthly review, an AI country with a fixed budget stages a proposed transfer if the estimated extra steel exceeds the last settled surplus. It moves half the requested changes, rounded up in stable category order. The estimate is the change in factories times each recipe's steel, scaled by the share of factory capacity still standing. A separate restart check applies from day 30 to idle category lines that previously reached the 500 per mille penalty. If one factory's steel still exceeds spare supply, the line retains half its bid, rounded up. This uses the existing maximum loss as an engine tuning choice. A sole remaining bid can still win. The two adjustments exclude player-managed and legacy plans.

## Daily resource market matching (engine rule, `aoww-economy`)

[Factory capacity](../crates/sim-economy/src/factory_capacity.rs) combines
controlled state factories at their current efficiency, off-map factories,
hosted government contributions and proportional subject transfers. Each giver
transfers from its original pool. Capacity received today cannot be passed on
again. Commands and the planner use nominal factory counts. Production and
material orders scale assigned work down to the effective pool when it is
overbooked. Import requests use this rate before energy and material penalties.
A finite line requests at most its remaining quantity.

Manual contracts settle first. AI buyers enter in country ID order with their
receipts already deducted from need. Each successful deal spends one free civilian
factory and, when required, convoy capacity. Seller privileges and reserved
quantities remain limited. The productive policy prefers an eligible land quote
and retains the first eligible sea quote as a fallback. It reprices all remaining
inputs after every deal. The first ranking is the recoverable factory work from
reducing a line's worst shortage, capped at 500 per mille. Uncapped relief and
usable units break ties. Coal for power is weighted by its share of total coal
demand. The simple in-order policy remains available to independent callers.

The [production planner](../crates/sim-economy/src/production_plan.rs) counts
each used template once per owner and multiplies by fielded and training demand.
It preserves finite orders, named designs, manual choices and strategy floors.
The AOWW policy splits discretionary demand weight equally between long-term
need and feasible output. A continuing shortage on a line at maximum loss can
reduce its remaining weight by a quarter if there is an unaffected alternative
or a recipe using at most half as much of the scarce input per factory
without another shortage. The combined reduction leaves at least three eighths
of the original weight. It applies once per line across all materials.

At the 30-day review, the planner estimates the change in steel consumption
from the factories each category gains or loses. The comparison includes new
categories and retired categories with zero requested factories. A switch
above the settled surplus moves half the reassigned factories, rounded up,
when the budget is unchanged and old lines can still produce.

The [market audit](simulation-workflow.md#market-audit) distinguishes physical
world deficits, unfilled purchases and undelivered shipments. This makes the
effect of changing allocation measurable without changing resource deposits.

<a id="resource-demand"></a>

## Resource demand of production lines (2026-12-17)

Every military factory assigned to a line uses the resources of the line's recipe each day, so demand is `assigned factories × recipe resources`, rounded per line. Factory damage reduces the assigned share. The game data gives recipe resources per factory, and its production screen labels them "Resource use per factory".

Output, line efficiency, unit cost, energy, manufacturer capacity and licensed speed change how much a line builds, not what it uses. The manufacturer's and design's resource modifiers still apply. A line with a finished order, and a conversion line without source stock, uses nothing. Dockyards were already charged per assigned dockyard.

Before this change demand was the items built per day times the recipe, so cheap equipment needed several times more: in one Chaos campaign at day 1,100, 7,533 steel requested against 2,218 produced.

<a id="fuel-oil"></a>

## Oil for the fuel store (engine rule, 2026-12-19)

Fuel is made from oil, but the resource demand counted only production recipes and the coal for energy, so no country ever imported oil for fuel: a country burning more than it made ran its store down to nothing and stayed there. A country whose store is below its reserve (half of its base capacity, the level below which the AI forms no new wing) now asks for oil: the shortfall spread over 30 days, divided by the 48 fuel a unit of oil gives, rounded up. At or above the reserve it asks for none.

The demand is ordinary resource demand. Own output covers it first, the rest is imported for civilian factories and convoys, and a seller short of fuel itself keeps the oil it asks for. No production line waits on it, so inputs that release factory time are bought before it. It applies to the player's automatic trade as well; a country with manual trade orders its own. The market report lists it in the `energy` column of the oil row.

<a id="refinery-rubber"></a>

## Synthetic refinery rubber (2026-12-18)

Each synthetic refinery level gives its holder one rubber a day, plus the amounts of the holder's researched technologies with `on_research_complete = { modify_building_resources = { building = synthetic_refinery resource = rubber } }`. The same effect in a focus or character script raises the country that runs it; that raise is saved (v233). The AI counts the raised amount when it chooses a recovery project, and a country short of rubber with a refinery asks for a refining technology ([AI](ai.md#resource-research)).

<a id="country-resources"></a>

## Country resource modifiers (2026-12-17)

[Extraction](../crates/sim-economy/src/trade/extraction.rs) adds the controller's country modifiers to the state ones:

- `local_resources_factor` and `local_resources_<resource>_factor` are added to the deposit's bonus, with the state and building bonuses. A concession's receiver gets the output after the controller's factor.
- `country_resource_<resource>` is a flat amount per day, rounded, for a country that still exists. It needs no deposit, and the factors do not apply to it.

The sources are those of the other country modifiers: ideas, leader and advisor traits, doctrines, decisions, and the excavation technologies (`local_resources_factor` and the per-resource factors). Before this change all of them were ignored. The AI research weights do not yet react to a shortage.

<a id="supply-engine-rules"></a>

## Supply and energy engine rules (2026-10-26)

The following are self-designed engine rules and do not claim to be equivalent to the original.

<a id="reinforcement-distance"></a>

- **Route distance for reinforcements**: a division's daily reinforcement cap (3% of strength, multiplied by the supply coverage ratio) is further multiplied by a distance speed factor. Daily reinforcement of personnel and equipment uses the same result.
  - Transit days = `RAILWAY_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED` (0.3) × number of railway provinces + `NAVAL_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED` (0.08) × number of sea areas crossed by sea transport + `TRUCK_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED` (0.01) × number of truck provinces, capped at `SUPPLY_PATH_MAX_DISTANCE` (15). Sea transport uses sea-area units: several sea provinces in a row within the same sea area count only once. Leaving and re-entering that sea area is a separate visit. Land provinces that are ports are not counted. A path segment without a legal sea area keeps its time unestimable. Sea areas are not invented, and such a segment is not treated as zero days.
  - Speed = 1 − (1 − `REINFORCEMENT_DELIVERY_SPEED_MIN`) × days ÷ 15, between 0.6 and 1.
  - Domestic route: from the capital along railways (through provinces controlled by our side or allies) to a supply hub, then by land from the nearest hub to the province where the division is located. Among equally near hubs, the one with the shorter railway segment is chosen. Provinces reachable by existing land routes keep this priority and result, and do not switch to the sea-transport shortcut.
  - Overseas route: used only for provinces that cannot be reached by domestic land routes. It chains "capital to export-port railway → sea supply route still valid today → railway from the landing port to a hub → final truck leg". The landing port itself may also serve as the starting point of the final segment. The hub with the shortest final truck leg is preferred. Ties are sorted by long-distance time, number of railway provinces, number of sea areas, actual sea distance, and fixed port ID. For both the export and landing railways, the judgment uses the positive throughput of actual supply. A track that has been built but is fully destroyed still counts if it retains `RAILWAY_MIN_FLOW`. Adjacencies never built as rail, and edges with zero throughput during a conversion period, do not count. This overseas correction does not change the original domestic route rules.
  - Uses the existing shortest physical sea route and the **sea route actually funded this time**. The current transport ships, strait and canal passage, blockades, export railways and the capacity of the ports at both ends must all hold. One cannot borrow an unfunded source port merely because a route once existed, or because a receiving port still has supply. Losing transport ships, a port, passage or the country's export margin removes the route immediately. Places that cannot be reached are assigned the maximum of 15 days. Actual reinforcement is also limited by the existing physical supply reachability. Without a route, equipment is not obtained merely because of this cap.
  - No new in-transit ledger is added. Time estimates do not separately deduct transport ships or double-reserve cargo capacity. Physical availability uses the shared supply capacity. The time searches for all countries share one settlement of the current sea cargo volume. Read-only queries, recalculation after saving and loading, and different thread counts all use a fixed ordering.

<a id="captured-hub-trucks"></a>

- **Trucks at an occupied hub**: at the moment a hub is occupied by an enemy, the reserved trucks are settled.
  - Capture ratio = `NRailwayGun.BASE_CAPTURE_CHANCE` (0.2) + the occupying country's `equipment_capture_factor`, clamped to between 0 and 1. The original has no truck-specific value, so the capture chance for railway gun emplacements being overrun is borrowed.
  - Captured trucks (rounded down) enter the occupying country's captured-equipment stockpile, keeping their model and source country. The rest are destroyed, and the original owner cannot recover them.
  - The old "pending disposal" state can appear only in manual scenarios that have not yet been settled. It is not produced by occupation.
- **Power allocation**: civilian factories, military factories and docks share the same national energy coverage ratio = min(1, output ÷ demand), computed in f64. The category-priority policy `project_energy_priority_v1` is kept as an explicit optional policy and is not used by default.

<a id="civilian-mixed-energy"></a>

- **Mixed sources for civilian factories**: the energy coverage ratio for construction points is weighted by factory count. Civilian factories transferred from a subject use that subject's coverage ratio. Factories held by this country and factories obtained through trade or licensing use this country's coverage ratio. The player's and the AI's construction queues share this rule.

<a id="production-modifiers"></a>

## Production line efficiency modifiers (engine rule, 2026-11-08)

The country-level modifier values are added to the manufacturer (MIO) bonuses:

- `production_factory_efficiency_gain_factor`: the daily efficiency growth (baseline 10‰ per day) is multiplied by `1 + country value + manufacturer value`.
- `production_lack_of_resource_penalty_factor`: the daily output penalty for resource shortage (baseline 50‰, cap 500‰) is multiplied by `1 + country value + manufacturer value`.
- **Resource shortage penalty (engine rule, 2026-12-10)**: a line works towards a penalty equal to the worst shortage among the resources it uses (in per mille of output, rounded, at most 500‰), rising by the daily step above and falling by 50‰ a day. Before this rule any shortage, however small, drove the line to the full 500‰, so a 1% steel shortage halved every steel-using line (Germany in the historical scenario lost its infantry equipment within 30 days that way).
- **Exports (engine rule, 2026-12-10)**: the forced minimum export and the kept-back offer of a resource together are capped at what the country's production leaves after its own need (manufacturing plus special projects), so a country that is short of a resource does not export it.
- `production_factory_start_efficiency_factor`: the starting efficiency of a newly built or re-tooled production line (baseline 100‰) is multiplied by `1 + value`, and is not below 0.
- `line_change_production_efficiency_factor`: the proportion of the original efficiency kept when changing models within the same equipment category (0..1, default: not kept). The result is not below the starting efficiency.

- `global_building_slots_factor`: added to the building slot coefficient of the state's actual holding country (added to the state-level `local_building_slots_factor`), `state_building_slots`.
- `industry_repair_factor`: multiplied onto the construction points a repair project gains each day (`1 + value`, not below 0). It does not affect new construction.
- `fuel_gain_factor`: multiplied onto daily fuel output (`scaled_fuel_gain`, not below 0).
- `supply_node_range`: scales the flow range of supply centers (Supply Node/Hub), raising a hub's initial flow value.
- `supply_combat_penalties_on_core_factor`: scales the out-of-supply penalty when units fight in a core home state (multiplied by `1 + value`).
- `extra_marine_supply_grace`: extra supply grace period (hours) for marine units, extending the supply grace cap from the baseline 72 hours to `72 + value`.
- `special_forces_out_of_supply_factor`: scales the out-of-supply penalty for special forces (multiplied by `1 + value`).

Not connected: factory conversion cost (the engine has no mechanism for converting civilian factories to military factories). Test: `sim/gap_modifier_tests.rs`.

<a id="energy-rule"></a>

## Energy (engine rule, 2026-11-27)

Energy is an engine rule. Its parameters are the `NProduction` energy defines read from the local data ([values](#script-energy-evidence)); the combination below is this engine's design and is not claimed to match the original's internal arithmetic.

1. **Production** = `BASE_COUNTRY_ENERGY_PRODUCTION + coal × RESOURCE_TO_ENERGY_COEFFICIENT × max(0, 1 + energy_gain_factor)`, where coal is what is mined, less exports, plus imports from the day's trade book. The gain scales only the coal part.
2. **Factories that draw energy**: off-map factories count fully; every state's civilian, military and dock factories count with the share its controller can use (`controlled_factory_cap`, 0..=1). A core uses all its factories, scaled by the state's `local_factories`; an occupied state uses the non-core cap plus the occupation law's and active thresholds' `local_factories` (see [below](#occupied-energy-factories)). Fractions add up per country and are rounded once.
3. **Cost per factory** = `min(ENERGY_COST_CAP, BASE_ENERGY_COST + ENERGY_SCALING_COST_BY_FACTORY_COUNT × N)`, with `N` = the factories of step 2 plus export-earned factories × `ENERGY_SCALE_PER_TRADE_FACTORY_EXPORT` × `max(0, 1 + energy_scale_per_trade_factory_export_factor)`. Export-earned factories only raise the scaling count; they draw no energy themselves.
4. **Demand** = cost per factory × `max(0, offmap + Σ_states usable_share × factories × factor)`, where a state's `factor = max(0, 1 + factory_energy_consumption + local)` and `local` sums the state's `local_factory_energy_consumption` (dams, working reactors, state modifiers, energy infrastructure) and `local_factory_energy_consumption_per_infrastructure × infrastructure`. The sum is floored once, so a positive country value can offset a state value below −1 and the other way round. Off-map factories use factor 1.
5. **Coverage** = `min(1, max(0, production) / demand)`, 1 without demand, shared by the three factory categories. `out_of_power_impact_factor` makes up that share of the shortfall. A country may instead set category priorities (`project_energy_priority_v1`): demand is split by category with the same weights as step 4 and filled in priority order.
6. **Output** interpolates each category between its no-energy and full-energy defines by coverage ([output](#energy-output)); positive totals of the powered modifiers scale with coverage, negative totals apply in full.

One computation serves production, the one-country report and the priority weights, so the report a player sees is the number production uses. Before 2026-11-27 the daily batch skipped the usable share in step 4 and cores skipped `local_factories` in step 2; the one-country report applied the share. Results with occupied states or `local_factories` on cores changed with this fix.

<a id="occupied-energy-factories"></a>

### Occupied states (engine rule, 2026-10-25)

An occupied state's factories draw energy only for the share its controller can use, the same share that sets their output: the non-core cap, plus the occupation law's `local_factories`, plus the [activated thresholds'](country.md#occupation-threshold-schedule) `local_factories`. The state's consumption term uses the same share. Garrison-ratio blending of laws is not used.

<a id="occupation-law-inputs-v198"></a>

## Occupation law catalogue (v198)

The occupation law catalogue has all 22 definitions: general and suppression modifiers, fallback laws, the internal garrison-shortage laws, and the compliance and resistance threshold metadata. Selection checks `visible` (ROOT is the occupier, no FROM) and `available` (ROOT is the occupier, FROM is the occupied country); Unknown rejects the selection or disables it in the menu. The energy count uses the selected law and the active thresholds as described in the [energy rule](#energy-rule).

<a id="native-energy-factors-v197"></a>

## Energy evidence before 2026-11-27

The v197 to v200 batches read the original's energy arithmetic statically (modifier addition order, off-map factor, fixed-point merge rows, threshold hysteresis) to fix the formula. Under the rule-source principle that evidence is no longer the source: the [energy rule](#energy-rule) states the combination as the engine's own. Threshold membership keeps its hysteresis as an engine rule driven by each threshold's `threshold` and `margin` from the content data ([occupation thresholds](country.md#occupation-threshold-schedule)). The old evidence stays in `target/validation/energy-native-v197/` and `target/validation/naval-capacity-rounding-v200/` as history only.

<a id="physical-market-cipher-rail-v190"></a>

## Named market trades, cipher intelligence access and rail cooldown (v190, bounded validation passed)

When an existing hostile controller changes, NSupply.RAILWAY_CONVERSION_COOLDOWN_CIVILWAR applies only to "non-core states that still have a recorded civil war relationship". The native value is 0. The ordinary non-core value of 10 and the core value of 5 are unchanged. The existing max(remaining, duration) is kept. The priority order of civil war plus core, or the capture source after a civil war has ended, is not guessed. A custom civil value extends the current save-read boundary. A value beyond the old normal/core boundary rejects a downgrade to v189, and no new save field is added.

The v190 historical scope is limited to the existing ordinary LAND stock. The current version also connects the exact AIR described in the next section, and [trains, named-model army families and captured stock](#market-trains-captured-v214). Missiles trade by model only (see below). Country collapse, war-time delivery and national resets follow the existing disposal policy. Payment refunds, the complete original quote rounding and political eligibility are not guessed. Historical counts are not treated as acceptance for this batch.

<a id="market-trains-captured-v214"></a>

## Trains, named-model army families and captured stock (v214, engine rule)

- **Trade by model only**: trains and new army families that require a named model (armored cars, helicopters, land cruisers, locomotives, etc.) can only be listed, quoted and delivered by model. They cannot be traded by category quantity, because anonymous quantities would lose the model.
- **Trains**: a seller can only commit trains of that model that it actually holds. Anonymous trains are not sold. On delivery, the source country and reliability batch of that model are transferred together, and the buyer enters the train into its physical-equipment ledger.
- **Quotes**: as with named army units and aircraft, the price is the effective industrial cost frozen per model × market IC→CIC × price multiplier. The unit price is frozen at contract signing.
- **Transport**: if a model does not declare `lend_lease_cost`, trains and new army families are charged the lend-lease transport amount for their category. They are not treated as zero cost.
- **Captured stock**: captured named army equipment can be listed separately.
  - It forms a separate commitment pool from the national stock. The same model can have one offer in each pool at the same time.
  - The price is multiplied by 0.5, because only formations that allow foreign equipment can use it.
  - On delivery, it is deducted from the seller's captured stock. The buyer still receives it as captured stock, and the original model, source and reliability are unchanged.
  - **Anonymous captured stock (2026-12-10)**: captured pieces with no model (the captured count less the named captured lots) can be listed as their category (`model` 0 with `captured`), in the kinds the category market carries, at the same captured price factor. They leave the seller's captured count and enter the buyer's captured count without a model; no identity is made up for them. Captured aircraft and trains do not exist as stock, so there is nothing of theirs to list.
- **Missiles (2026-12-10, engine rule)**: a missile model the seller holds (guided, ballistic or nuclear missile, not a warhead) can be listed and bought by model, never by category, and never as captured stock. Price is the model's IC cost like other models; transport uses the model's own `lend_lease_cost` (a model without one cannot be listed). Delivery draws the missiles the way lend-lease does, so the buyer's lots keep their provenance chain; sunk convoys count toward the contract's losses. The save format is unchanged: the shipment already carried missile lots.
- **Interface**: the GUI and JSON stock lists show the same model separately for national and captured stock. `market_offer` and `market_buy` add `captured: true`. In the CLI, `captured` is appended after the model, for example `market sell KIND AMOUNT PRICE MODEL captured`.
- **Storage**: offers, contracts and in-transit goods record the captured flag and train cargo (see v214).

<a id="exact-air-market-v213"></a>

## Named aircraft market (v213, engine rule)

The existing `MarketOffer` / `PurchaseContract.model` can now specify a parseable complete air model for Fighter, CAS, Bomber, Transport and Scout. The model must have a positive industrial cost and usable physical attributes. A seller may commit only the named reserve it actually holds. Ground wings reserved for deployment, carrier operations and raids are excluded. Anonymous aircraft or a different model cannot fill in for a specified source. Foreign physical equipment held may be resold, and the buyer does not thereby gain blueprints, manufacturing rights, licenses, or a new MIO assignment.

The quote uses the frozen equipment / MIO effective IC cost of that model, multiplied by the existing market IC→CIC and the low / normal / high price multipliers. The unit price is saved when the contract is signed, and later price changes do not alter old contracts. Named and category offers, and contracts not yet shipped, share the same physical reserve budget and cannot be committed twice separately. Category shipments protect already-committed named aircraft first. When other uses such as units have already consumed the source, existing contracts may legally wait for restocking and keep their payment, but they will not be substituted with other models or anonymous aircraft. New listings and new contracts still revalidate actual capacity.

Exact AIR freight first reads the nearest valid `lend_lease_cost` of the model or its parent type. Only when the complete source chain declares none is the explicitly listed engine default used. Each aircraft counts as one base equipment point, multiplied by the existing `convoys_per_lend_lease_point` (the local NProduction base weight and freight factor). The local native `transport_plane_equipment` does not declare this cost. Under this rule it still needs real transport ships, so it is not treated as zero-cost and does not borrow the rate of another airframe. Explicit negative numbers, non-finite or bad values, unresolved sources or inheritance cycles are all rejected, and the default cannot be applied to them. The original LAND freight rules are kept. This is an engine default with a data source, and it does not claim the original transport plane's internal rate.

Shipment deducts the seller's stock, payment and unshipped quantity in equal amounts, and happens only when goods actually ship. It uses the buyer's available ships and the actual sea route, and waits when ships are missing or the route is blocked. AIR uses the existing `planes` / `aircraft_models` cargo and keeps the original source country and reliability batch. It is not mixed into LAND models. Sea losses are settled once, based on the real surviving proportion of ships. On arrival, goods are subject to the `i32::MAX` role capacity limit. Remaining aircraft are held as ashore goods awaiting stocking. The transport ships are released and the route cleared. Retries do not count sinking again. Cancelling returns only quantities that have not yet shipped and still have physical backing to the offer. Goods in transit or ashore remain with the original buyer, and an old contract number is not reused while its goods exist. If the buyer collapses or fights the seller, delivered goods are lost under the existing policy. If only the seller collapses, goods already sent do not turn back into the seller's stock.

The GUI and JSON market stock lists show the named AIR actually held by this country. A public offer announces only the listed model and quantity, and does not enumerate other countries' private catalogs or stock. The existing `market_offer` / `market_buy` `model` field and the CLI `market sell KIND AMOUNT PRICE MODEL` and `market buy SELLER KIND AMOUNT FACTORIES MODEL` can be used directly. Successful receipts are kept in the full save. Tests cover real payment, shared commitments, deployment exclusion, resale of foreign equipment, source and reliability, sinking, cancellation and full capacity, national collapse, illegal rejection, the native Atlantic and transport-aircraft defaults, and save-and-continue. The actual execution results are in the [current status](current-status.md). Full desktop operation remains scheduled for final acceptance.

Naval independent reserve fuel storage and actual berth refueling are described in v183 return-to-port wiring. They share the national treasury with land divisions and fleets, allocated by demand. Internal transfers do not deduct the treasury a second time. Full piece-by-piece fuel rail freight and the refueling cost of sea transport ships are still incomplete.

<a id="allocated-production-v179"></a>

## Separate validation of idle capacity and actual consumption (v179)

Military-industrial equipment output now passes only through formal production lines. With no equipment order there is no hidden anonymous rifle or its model or resource ledger. With no production line, the existing non-energy raw material demand and the weekly equipment output projection are both zero. With a formal line, additional unallocated capacity does not increase its non-energy raw material demand or equipment delivery.

This batch did not arbitrarily change energy demand because the rifle bypass was removed. The existing energy rules for physical factories, state modifiers, category priority and the consumption of cross-country transferred capacity still follow the original flow. The energy tests check coal supply, shortage recovery, positive and negative modifiers, and the mixed sources of suzerain and subject, using real allocated lines. The old model-less idle IC is no longer counted as current-period output. The exact original rules for whether and how idle factories consume energy, and the calibration of state-local and labor-mix sources, remain unfinished.

<a id="hq-mobility-supply-v177"></a>

## HQ logistics and airdrop demand consistency (bounded validation passed)

HQ logistics wiring takes its source from the physical HQ support of the same command. It consumes the native `supply_consumption_factor` before the per-division demand is summed into province-level figures. Ground supply, reapplication of existing airdrop stock, new airdrop shortfalls and priority all share the per-division demand calculation. Existing frontier logistics for war also enters airdrop demand. Non-members and other countries in the same province do not borrow HQ consumption reduction. After withdrawal or loss of the source, the original demand is restored.

<a id="energy-version-boundary-v177"></a>

## Version boundary for energy sources

The local `launcher-settings.json` is still Operation Postern 1.19.3.0.c01a (5632). The data uses the existing coal-to-energy conversion, factory energy consumption and `energy_infrastructure`. The [official 2026-10-07 energy public test](https://store.steampowered.com/news/posts/?appids=394360&enddate=1791417600&feed=steam_community_announcements) states explicitly that this is a reworking not yet decided for official release. It adds new power plants, consumption per production line, coal burned on demand and reserve capacity bonuses, and it removes the old energy buildings. This test branch is not evidence for the local 1.19.3 category allocation or the labor-mix source formula. This batch did not mix the test-version design into the existing version. If the installed data version is later switched, the schema, sources and formulas must be verified again. Constants alone cannot be swapped.

<a id="delivery-distance-source-v177"></a>

## Reinforcement distance and supply-allocation source review (no new formula added)

The `SUPPLY_PATH_MAX_DISTANCE=15` comment in the local `common/defines/00_defines.lua` is in fact the maximum reinforcement time. `RAILWAY_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED=0.3`, `TRUCK_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED=0.01` and `NAVAL_DISTANCE_FACTOR_FOR_REINFORCEMENT_SPEED=0.08` each affect time by the total distance of that transport leg. This provides three leg-timing sources, but it does not give the time or distance units, the combination method, or how they combine with the `NCountry` delivery speed. The 15 cannot be treated as a map distance cap, nor inferred as a daily delivery count.

The [official 2021-09-01 Trains and Supply](https://store.steampowered.com/news/posts/?appids=394360&enddate=1631710858&feed=steam_community_announcements) post states that train demand depends on the supply that nodes actually use and on the delivery distance. It also withdraws the earlier per-province "supply amount" decay from an earlier development diary. Terrain and weather affect the coverage area. Multiple hubs share demand, and any shortfall is borne jointly by the drawing divisions. This is a source from the 1.11 development period. The current version's range and capacity allocation still need to be checked against the local data, and the earlier design cannot be taken directly as the exact 1.19.3 algorithm. This review did not find a conversion from equipment pieces, weight or IC to rail freight slots, nor a native disposal rule for trucks reserved at an occupied hub (returned, transferred or destroyed). The existing pending physical stock stays unchanged.

## Batch 3: physical trucks at captured supply stations and fair-allocation regression

The third batch of GLM2 keeps the v165 physical reservation. A battle capture clears the hub's motorization level and payer, but does not refund the old owner's stock, and does not discard trucks already dispatched or the named source. While the enemy controls the hub, `live_hub_trucks_at` is zero, and a new owner cannot overwrite a dispatch while the remaining trucks are unsettled. When the main ledger accepts the state, it tightens the `!active` pass-through condition of the original delivery. An active record must keep a built hub, a positive level, a payer equal to the record owner, and the level cost bounds. A pending record must have `level=0` and `payer=NONE` and still have a built hub. The held count of every record must be non-negative and must not exceed the native maximum motorization cost. Named quantities, types and origin validation are unchanged. A controller difference is no longer a free pass through validation. A pending record after recapture can still wait for the old owner to settle it through the existing resize.

A synthetic witness was added: `captured_hub_keeps_its_physical_trucks_pending_disposal_and_recapture_settles`. It first has a real loss, and a full `save_to/load_from` round trip with `world_bytes` matches. In both the unloaded and the loaded world, after recapture only the surviving quantity is refunded, and a refund overflow is rejected atomically. `captured_hub_pending_shape_and_quantity_reject_corruption_atomically` checks excess held amounts, inconsistent payers, and non-hub records. It reads in a real corrupted file to confirm the rejection and that the original world bytes are unchanged. These two, together with fair-allocation interruption recovery and the existing named-source, loss, unit-bottleneck and save-load fairness witnesses, make seven items. All seven PASSED in bounded fixed-point runs on the main-ledger v170 candidate. The evidence is in the current status. This does not settle the original capture disposal rule, and it is not complete delivery acceptance.

The original rule for whether captured trucks should be automatically returned, transferred or destroyed still lacks a source or project decision, so they remain pending. No disposal algorithm has been guessed. Named dispatch, loss and return-to-stock for trucks already have other witnesses. This batch's new capture regression is mainly about anonymous physical stock, so it cannot claim that the full named-capture workflow or the complete original final-leg delivery has been accepted. What the fair-allocation batch adds is a combined test for clearing remainders after interruption and restarting on recovery. It does not change the delivery production algorithm.

## Batch 3: energy input checks and error propagation within a day

`energy_demands_checked` and `energy_reports_checked` return diagnostics with the country tag, state ID and modifier when a state condition or value is unknown. `try_production` takes a full snapshot before source reconciliation or stock entry, and military and dock production share it. The check runs again before daily trade. Energy reads after production and after AI scripts propagate errors to `try_step_day`, and unknown quantities are not treated as zero. Checked single-country queries still do not fail because of unknown quantities in other countries.

The JSON Advance keeps the existing staging world and receipt contract. The GUI's fixed-point stepping and automatic time advance also advance first in a one-day staging world. A rejection within the day does not commit production or combat already performed, and automatic time advance pauses and reports. A Runtime cache for a failed command_id still replays the original error. After a correction, a retry requires a new command_id, and the revision does not rise because of the rejection. The native component `try_step_day` itself only returns the error, and it is not claimed to roll back all of the earlier half-day writes. The player entry point is responsible for staging. Calculating usable factories for a snapshot no longer also reads the energy rate, so a world with unknown energy can still be published for diagnosis.

The three energy synthetic regressions, the case where a player's actual decision brings unknown input into effect, and the two Runner paths are listed for the exact acceptance of batch 3. No new guess was added for the normal priority order, the powered multiplier, or the native unknown-allocation rule. No persistent field or save version changed. Execution results are in the current status. The supply and final-leg delivery for GLM2 in this batch will be accepted separately.

## v165 export trade energy ratio in development

`NProduction.ENERGY_SCALE_PER_TRADE_FACTORY_EXPORT` (original value 0.25) now enters the scale term of per-unit factory energy consumption. The term is physical factory count plus the count of trade export factories from resource exports received, times this ratio. `energy_trade_export_factor` is now consumed. Total energy demand still multiplies by the actual number of energy-consuming factories. Trade income is not counted again as a batch of physical factories consuming energy. A buyer cannot use the factories it pays for to add to the scale term of anyone other than the seller. The new synthetic trade regression has not been run (**NOT_RUN**). The powered output modifier follows the already connected IC-weighted source path. State dynamic modifiers, historical dam and actual energy infrastructure are connected, and final behavior validation awaits unified acceptance.

Energy infrastructure and industrial infrastructure are physical state entities in v165. They use the original cost, state_max, shares_slots, and `infrastructure_keystone`, which share a first-level cap. Existing, damaged and cross-country queue occupancy is excluded. Damage and repair use the same physical ledger. Energy infrastructure consumes `local_factory_energy_consumption_per_infrastructure=-0.075` according to its actual working infrastructure level, and industrial infrastructure consumes `local_resource_gain_efficiency_per_infrastructure=0.10` according to its level. Batch factory energy consumption and daily coal demand share one single-pass snapshot in state-ID order, which avoids each country rescanning all states and trade. States with zero factories do not query unrelated energy conditions. Unknown dynamic conditions in states with non-zero factories keep an explicit error, and are not defaulted to zero.

The 2026-10-09 online check of [Construction](https://hoi4.paradoxwikis.com/Construction), [Building modding](https://hoi4.paradoxwikis.com/Building_modding) and [Modifiers](https://hoi4.paradoxwikis.com/Modifiers) returned 401 for the page bodies. Only search summaries were available, and they support the energy infrastructure figure of -7.5% energy consumption per infrastructure level, along with the corresponding modifier. The implementation constant comes from the local 1.19.3.0 data. It is not claimed that the full wiki text, a version snapshot, or live-game verification has passed.

Consumer goods use the combined count of civilian and military factories, including damaged factories. The base includes the existing occupation and the transfer accounting of `puppet factory_handovers`. Dock factories and factory income from exports, licensing and the market are not included in the base. The expected ratio is multiplied by `max(0, 1 + consumer_goods_factor)`, and the original minimum threshold of one factory or 10% is applied before rounding down. The total-factory, damaged-factory, multiplication and rounding conventions follow the [Construction wiki](https://hoi4.paradoxwikis.com/Construction). The minimum threshold follows the local `NProduction` defines. The occupied and puppet counts keep the existing engine approximation (not the exact original one-eighth model), so this part must not be claimed as an exact original calculation.

Volunteer forces' permission to receive equipment supply in the receiving country's territory uses the receiving country's war status. Inventory and actual expenditure still belong to the sending country. An existing physical supply route and supply coverage must also be present. Travel cargo holds do not enter new equipment delivery requests. Regression tests for the related production path have not been run.

The current version and the validation scope are in the [current status](current-status.md). Each section explains its rules, operations and explicit limits. A format version marks the starting point of the corresponding migration. Historical test results do not count as current acceptance.

- [Calculation of national factories and manpower](#economy-count)
- [Energy shortage and factory output](#energy-output)
- [Coal and energy: original-game basis and test plan](#script-energy-evidence)
- [Supply: implemented rules and approximations](#supply)
- [International equipment market](#market)
- [Aviation fuel settlement](#air-fuel)
- [Dynamic supply construction, equipment delivery, and army and navy fuel](#logistics-v161)

<a id="air-fuel"></a>

## Air fuel settlement (v152–158)

Training and combat missions for non-transport aircraft are settled using the weighted average of `fuel_consumption` across the actual model batches, mission sorties, 24 hours, the original `MISSION_FUEL_COSTS` and `FUEL_COST_MULT`. The holding country's equipment and MIO bonuses and `air_fuel_consumption_factor` are then applied. The national budget is allocated by full request share. The original fuel-shortage efficiency of 0.25 is kept. The efficiency interpolation for partial shortages is a current engine derivation. Integer stock is never negative, and fractional remainders are saved per country. The unfueled portion is not a debt carried into the next day. Sortie missions, aircraft counts and fuel-shortage status are saved. Repeated daily settlement does not pay again, and new missions on the same day take effect the next day. Stock and standby aircraft are no longer charged fuel by the old nationwide count proxy, and disbanding does not refund fuel already spent.

v155 maritime patrol uses the original fuel mission index 15 and still shares the already-paid daily budget of the real aircraft. Maritime observation and cumulative sorties are charged by elapsed hour, and the full day's fuel is not deducted again every hour. After a nuclear strike or raid deadline changes the current aircraft count and base, the remaining reachable sorties are used immediately in subsequent hours.

<a id="airport-fuel-v158"></a>

The above is the historical v152 implementation of the national pool and the daily settlement of sorties. In v158, land-based wings pay from the fuel buffer of the actual airfield province instead. Replenishment first transfers from national stock, and sorties then deduct from the airfield. The two steps never deduct national stock twice. Different airfields cannot borrow reserves that have already been transferred to one another. Carrier wings use the national pool and existing fractional remainders according to their actual carrier binding, and do not consume the airfield fuel of the old `base_state`. Even when an automatic task inside a naval battle is None as its ordinary mission, it is included in the national retention request. Ordinary carrier missions and internal naval battles still share the same real national pool.

The airfield buffer capacity targets the full **24-hour scheduling request** of the tasks currently executable. Existing reserves are kept when tasks decrease. This scheduling window is an engine derivation. It does not use `NMilitary.FUEL_CAPACITY_DEFAULT_HOURS = 96`, which belongs to unit and army rules. `NAir.MAX_FUEL_FLOW_MULT` (currently 1) limits the transferable amount by the day's supply coverage. The capital, or an import port that is actually funded, must be able to reach the airfield through the current railway, hubs and the final-leg spread. The conversion of supply points to aviation fuel freight is not confirmed in the local public data. Therefore there is no guessed exact formula such as "a certain number of aircraft occupy one railway point". The current rule is a route-eligibility and supply-ratio threshold, not a complete hourly fuel-truck model.

Replenishment happens once per day per airfield. After consumption, the daily replenishment is not replayed, and no debt rolls into the next day. When the national stock is insufficient, it is allocated in proportion to each airfield's remaining request and the carrier national-pool request. Integer micro-remainders are sorted stably. Naval battle requests are derived as 24-hour demand from the actual carrier batch and current cycle cost. It is not claimed that the duration of the day's combat can be predicted. When an airfield is captured or destroyed, the remaining reserve is recorded as a loss, and the national pool is not refunded. The ledger keeps `transferred = stored + consumed + lost`. An invalid base may not hold usable reserves. Older versions read as an empty cache, and any airfield ledger causes a downgrade write to v157 or earlier to be rejected.

The read-only airfield projection shows actual capacity, reserves, transferred / consumed / lost amounts, replenishment dates, the current scheduling request, the amount still to be replenished, base validity, route eligibility and the supply ratio. Before the first daily replenishment, "still to be replenished" is shown separately from stored fuel, and other bases or national fuel not yet transferred are not disguised as stored. Transport aircraft use the existing one-time delivery cost. For the later hourly buffers of land and sea forces, see [v161](#logistics-v161). This section does not claim that per-model integer aviation sorties or the complete fuel freight model are complete on the basis of daily airfield replenishment. For the rules and explicit derivations, see air training. For saving and atomic rejection, see [save compatibility](save-compatibility.md). All 11 `airport_fuel` regressions run in this batch passed. Scope is in the [current status](current-status.md).

<a id="fuel-reach-sea-funded"></a>

Among the supply sources used for fuel reach (airfield replenishment, route eligibility for unit fuel buffers), the import-port capacity comes from the sea-transport deliveries **actually funded by the most recent full ground-supply recalculation** (v208 save field `sea_supply_funded`). Only owners who are still alive and still control that port are counted. Previously, a "preview" separately recalculated the entire domestic plan and sea funding. Its demand and fair-remainder state were not exactly the same as the actual allocation, so one matter had two answers. Fuel and supply now read the same result. This is a unification of engine rules (approved by the user on 2026-10-25). It changes simulation results and the checksum baseline, and it is not an original-game formula.

<a id="logistics-v161"></a>

## Dynamic supply construction, equipment delivery, and army and navy fuel (v161)

Daily land combat freezes equipment holdings per division. A deadline event that changes only the aid sender or anonymous equipment batches refreshes that division's holdings and sender credit. Earlier combat losses in other divisions stay frozen until their own refresh.

This batch connects five supply functions to the actual commands, the daily construction flow and the military hourly flow. The existing v158 multi-source allocator continues to be used. Railways, sources, hubs, ports and the final-leg spread share capacity, and the same supply is not claimed repeatedly for each destination. New ports and hubs are built as additional construction records sorted by province, layered over the static historical buildings. The actual level is then reduced by damage. The original game data is not changed.

A province's unmet demand first deducts local supply and is then truncated to zero. Only then is it converted to an unsigned freight quantity. Empty provinces with no consuming units keep their map potential displayed, and do not enter physical delivery requests. This avoids negative demand overflowing and taking the capital's or the import port's budget. The regression also checks that in the real world the sole consumer receives full delivery, and that after the consumer is removed, the actual delivery from all sources is zero.

| Function | Actual execution path | Specialized regression |
| --- | --- | --- |
| Dynamic ports and railways | Ordinary province construction, the railway adjacency graph, and real-time supply after damage, repair or occupation. Naval creation and port changes, repair, shipbuilding, trade, landing and script queries read actual ports. | Completion, caps, rejection of inland locations, recovery from destruction, change of control, railway conversion, new port commands and saves |
| Multi-source supply | The capital, multiple hubs, and multiple import and export ports share physical edges and source budgets. The existing residual path algorithm is unchanged. | Multiple sources to the same destination, branch competition, reverse shared railways, alternate paths, existing export reservations, train shortages |
| Equipment delivery | Division personnel replenishment and filling of named and anonymous equipment both require a real national freight route. Existing delivery rates are scaled by the current supply coverage. | Local supply without a national route still stops. Restored after building a hub railway. Stops again after a cut. |
| Army fuel buffer | Actual equipment and template fuel demand, hourly replenishment and consumption, and local fuel-shortage effects during movement, combat and exercises | With national stock empty, local stored fuel is still consumed, and stops once exhausted. Each prototype in mixed armor and frozen MIO. Clock for newly created units. |
| Navy fuel buffer | Usable physical ships in the formation and their models, MIO, and mission or engagement activity of the formation. Local fuel shortage affects mission efficiency, speed and weapons. | Correct determination of formation members, conservation on split and merge, refund on return to reserve or disbandment, port supply cut-off, immediate save after pause |

Ports can be built only on coastal land, with a total built-level cap of 10. The hub cap is 1. Damaged levels and all ordinary additional construction queued by any country also count against the cap. Costs, provincial building rules and modifiers follow the original building definitions and the existing construction queue. A building is operated by its current controller. Damage, hub motorization, port repair policy and actual throughput all use the dynamic helper. When every port in a province is damaged, the repair policy can still be saved and repair can still be queued, but the port cannot be used for the current route or shipbuilding. After a province changes hands, the original controller loses operational eligibility.

Equipment delivery eligibility comes from the capital or from an actually funded import port, reaching the garrison through the existing railway, hub and final-leg spread. Local supply, airdrops or a sufficient national stock cannot by themselves form this route, and divisions at sea also cannot be re-equipped from the national depot. Named equipment is still constrained by template model, source permission, shortfall and the country's actual stock. The exact conversion of equipment pieces or railway points is not confirmed by the local files. The current route eligibility and supply-ratio speed limit are explicit engine approximations, not train-by-train freight delivery.

<a id="reinforcement-native-timing-20261012"></a>

On 2026-10-12, a read-only check of the local **1.19.3.0.c01a (5632)** found the following. In `common/defines/00_defines.lua`, `NCountry` (not `NSupply`) provides an equipment replenishment speed of 0.3 (line 315), a manpower delivery speed of 10.0 (line 316, whose comment explicitly lists travel time), a manpower batch equal to 10% of the template's full requirement (line 317), a minimum delivery distance factor of 0.6 (line 314), and a garrison equipment speed of 4.0 (line 584). `NMilitary`'s replenishment request has a minimum interval of 7 days (line 977) and a maximum production wait of 14 days before dispatch (line 976), both with direct comments. `localisation/english/equipment_l_english.yml` lines 3827–3835 distinguish waiting for production, currently being delivered, and the next manpower batch quantity and arrival hour. The reachability gate at line 3829, which blocks equipment replenishment when there is no capital supply, is already consumed.

None of this proves that 0.3 is 30% per day, that 10.0 is a daily manpower ratio, or that 4.0 is 4 pieces per day. The current low-strength replenishment cap is 30/1000 per day, scaled by supply coverage and limited by both manpower and equipment payments. Equipment shortfalls for units at full manpower also have a separate fill path (3% of the template's full equipment requirement per day, at least one piece when coverage is positive). Garrisons currently draw payable shortfalls in real time. The full request, collection, in-transit and arrival ledger, batch sizes, conversion of distance to time, integer rules, and conversion to rail freight have not yet implemented the original formulas. This correction only fixes the erroneous description that "native speeds are connected". The constants above were not multiplied directly into the current approximation.

Fuel is stored in units of one millionth. Army demand is the sum of the proportions of equipment prototypes actually issued to each battalion of the template. For mixed armor, the light, medium and heavy tanks each use their own demand as the denominator, and missing pieces consume no fuel. Named models already issued use the frozen equipment and MIO fuel modifiers. Anonymous legacy equipment uses the physical properties of the representative model for its prototype, and does not receive a guessed identity. The division-wide modifier of logistics companies and `own_equipment_fuel_consumption_mult` are connected. Logistics companies themselves do not consume fuel by default. Physical ships count only if they are in an available state. Repairing, sunk or reserve ships are not charged fuel by the national ship-count proxy. Legacy ships without an actual model still use an explicit estimated base weight of 2 for capital ships and 1 for escorts and submarines. Synthetic legacy armies without equipment data still fall back to the category-based demand.

The local `game-data/common/defines/00_defines.lua` provides these constants: `NMilitary.FUEL_CAPACITY_DEFAULT_HOURS = 96`, a maximum replenishment factor of 2 for both army and navy, an army cost factor of 0.5, a navy cost factor of 0.1, and the respective mission multipliers. Hourly capacity is the base hourly demand multiplied by 96. The maximum replenishment is the base demand multiplied by 2 and then by the current supply coverage ratio. Fuel delivery stops when actual demand exceeds 1.5 times supply. Army movement and combat each multiply by 1 and can be added together. Exercises multiply by 1. Idle, sea transport and strategic rail movement are 0. Navy patrols and similar use the original mission arrays. Training is 0.6, and actually engaged ships are 2. Cost in port is 0, and the port-waiting factor of strike fleets multiplies the cost in port, so by default the original does not burn fuel there. Named fleets already have independent physical positions and voyage segments. Movement charges for Hold, strike fleets and refits are triggered by actual positive-distance sailing. A late engagement adds the difference based on each ship's highest hourly demand, and is not added on top of movement. Anonymous legacy ships still keep the mission estimate. Physical fuel stock for independent repair return is not yet complete.

When local stock falls below 25% of capacity, the fuel-shortage penalty increases linearly. Fully fuel-starved army movement has a coefficient of 0.4 and equipment combat a coefficient of 0.1. Training experience reads the original fuel-shortage multiplier. Divisions that do not need fuel do not inherit the penalty from the national fuel pool being empty. Fully fuel-starved navies suffer −75% speed, −50% normal attack and −80% torpedo effectiveness, interpolated by the formation's stock. Division-wide combat scaling, partial shortage interpolation, the supplementing of sea formations through their home-port route eligibility, and the conversion of base-model values into hourly demand are all current engine interpretations. No original executable program has been used to compare them. Supply-edge fuel penalties, complete sea refueling tanker logistics and the exact fuel-freight capacity remain open.

Supplementary transfers from the national pool to the locality consume only once locally. The complete hourly path allocates the unmet supplementary shares of army and navy in a stable way. Airfields, carrier aircraft and transport missions share the same national pool and the same `air_fuel_carry` fractional balance, so fuel already given to aviation cannot be given to army or navy again. The current scheduling still follows the existing daily aviation settlement and military hour order, and does not claim an original unified priority across all three services. Each day, navy pre-processing supplements only fleets. Army supplementation and consumption happen only at actual hours. Navy consumption is settled by actual navigation, pursuit and gunfire events. See v182 per-ship hourly clock. The global pre-fill hours, the replenishment clock of each cache, and the attempted per-ship demand block replay. Newly recruited divisions at the end of each day, and new formations generated while paused, cannot backfill already completed hours.

Hourly replenishment requests are sorted by `(service, country, unit ID)`, and a country grouping is built with a single scan. The repeated scan of all unit requests for each country is no longer performed. Within each country, the original order is kept: army before navy, and within the same service by ID. The integer remainder of the proportional allocation still determines tie-break priority by original request position. The country debit and the fractional balance algorithm are unchanged. The sea-transport identity for this request calculation is looked up in the set of division IDs in `sailings`. It strictly follows the identity predicate of `division_at_sea`, and no new owner, arrival date or route filter was added. It is used both to stop refueling and to select the sea-activity multiplier. The set is not cached across hours. Base fuel, strength, issued equipment and missions are still read from the current state. The new behavior fixtures check army and navy competition between two countries, hand-computable same-remainder allocation, fractional treasury remainders, duplicate sea-transport identities, and 1/8-thread continuation after a full save. Execution results are recorded uniformly in the [current status](current-status.md).

The pause command completes the cache lifecycle coordination in one step. When a unit changes hands, its physical stored fuel is kept and the internal transfer is recorded. When a fleet is split or merged, stored fuel is moved according to the base fuel share of the ships actually transferred out, and the consumed hours are inherited, so the same hour cannot burn fuel a second time. Transfer to reserve or disbandment returns the balance to the national account, and a loss is recorded only if the national capacity is exceeded. Combat losses delete the unit and record the actual loss. Internal movement records no national replenishment and creates no false loss. The per-line ledger is `national replenishment + internal transfer-in = current stored + actual consumption + actual loss + internal transfer-out + national refund`. The global national balance plus all local stored fuel, plus actual consumption and loss, is conserved.

Successful returns from script annexation, the start or inheritance of a civil war, surrender, and waiting for a peace conference also first reconcile unit fuel, so the state can be saved immediately after the operation. A civil war moves physical fuel along unit ownership, and merges the national pool according to the country's actual millionth-of-a-unit balance. The losing side's unsettled integer and fractional debits cannot be turned back into new fuel. Dynamic country slot reclamation records the remaining unit fuel as an actual loss and empties the reserve, while preserving the old unit's consumption, transfer and loss history. Global unit IDs are not reused, and new units cannot claim old caches. A row with `active=false` in a query is historical accounting, not usable stored fuel.

After the peace conference's final territorial division, the survival of the losing side is calculated again. A country that has lost its last state but still holds fleet records immediately records the physical fuel buffered by that fleet as a loss in the original ledger, and empties its reserve. The fleets and national fuel balances of countries still alive are not changed by this cleanup. The state can then be saved, which avoids carrying an extinct country's old fleet reserves into the next hourly settlement.

v161 saves dynamic construction, the army and navy ledgers, and the global hour. Loading from v160 or older produces empty construction and fuel caches, and no fuel is gifted. The first replenishment is deducted from the actual national balance at load time. Any older writer that encounters non-empty unit fuel state refuses to downgrade. The synthetic legacy-layout test must first explicitly call `testkit::project_pre161_live_state` to discard the v161 state. Production `state_*` does not use a synthetic flag to pass. Reading validates province, coast and caps, ordering, owner, capacity, clocks, the surviving units to which stored fuel is attached, and ledger conservation. A full read uses the existing staged atomic path, so a corrupted record does not change the original world.

`query::logistics::panel` is a pure projection. The public state number of a building uses the original `state.id`. It shows built and working levels, additional construction levels, unit reserves and capacity, the current request, the consumption and replenishment clocks, and the transfer ledger. The JSON queries `logistics_buildings`, `unit_fuel` and `supply_hubs` are for player reading. They show only the player's own controlled buildings and the player's own fuel, and do not expose foreign stock. The GUI consumes the semantic projection and does not require holding the World.

<a id="economy-count"></a>

## Calculating national factories and manpower

`crates/core/src/sim/economy/trade.rs` computes each country's `(military factories, civilian factories, manpower)`. Since 2026-10-04 there has been only one implementation, `World::economy_with`, which exposes two entry points. The previous three (`economy`, `economy_of_all`, `economy_of`) produced results identical country by country before and after the merge.

<a id="construction-intel-budget-20261012"></a>

### Shared civilian-labor budget for intelligence preparation and construction (2026-10-12)

Labor available for construction is now debited from the same `free_civs` account as consumer goods, imports, institution establishment and upgrades, licensing, market contracts, and the factory-days still needed for intelligence preparation. Previously, construction used its own copy of the formula and omitted the last item, so the same labor provided construction CP and also paid for intelligence-preparation factory-days. The player's `build_free` was also overestimated. Now the player, the AI construction executor, the queue allocation and the snapshot all use the same budget, and the construction quantity has a floor of zero. Energy changes only CP and speed, not the physical reserved quantity. It is not a new original energy-category formula.

Two bounded regression groups `intelligence_construction_*` passed. The two preparation ledgers plus the construction queue together do not exceed available labor. Covered cases: energy-free and full-energy CP, player and AI, continuation after a full save and load, same-day intelligence retry, cancellation, release on completion, and pause while an institution is being established. The existing preparation, consumer-goods and energy construction cases were also re-run. In total this batch has 9 synthetic plus 3 native fixed-point tests, and the core and App GUI no-run **PASSED**. No test was ignored. See the consolidated evidence. No persistent field was added, and the save format remains v174. The full labor-mix energy source and the original category formula are still unverified.

<a id="economy-count-計算步驟"></a>

### Calculation steps

1. **`economy_raw`**: sums the states each country controls, plus off-map buildings ([`add_offsite_building`](scripting.md#script-for-offsite)).
   - A state belongs to its "controller" (`state_holder`, meaning the controller of the capital), not its legal owner.
   - States with a core are counted in full. States without a core (occupied territory) count one-eighth of their factories and one-tenth of their manpower, so that a small country absorbing a large one does not end up stronger than it.
2. **Subject transfers**: a subject hands part of its civilian and military factories to its overlord, according to the autonomy level's `cic_to_overlord_factor` / `mic_to_overlord_factor`. The shares are calculated from the counts before the transfer and rounded down. See [autonomy levels](scripting.md#script-autonomy-levels) for details.
3. **Export income** (computed only by `economy()`): each export contract the seller holds adds one civilian factory. The buyer's payment is not deducted here; it is deducted in `free_civs`.

<a id="economy-count-兩個入口"></a>

### The two entry points

| Entry point | Includes export income | Used for |
| --- | --- | --- |
| `economy()` | Yes | Construction, national AI, script conditions (`num_of_available_civilian_factories` via `free_civ_factories`), intelligence agency spending, GUI |
| `economy_for_imports()` | No | The AI buyer budget in the daily market, and the check for player manual orders (`add_trade`) |

The original rule is that civilian factories obtained through exports can be used for construction and count toward national focuses and conditions that require a number of factories, but they **cannot** be used to pay for the seller's own imports.

**Sources and limitations**: this rule is known from summaries of web search results. The summaries agree with the wiki's Trade and Construction pages and with Steam discussions. The current working environment cannot open the original pages, and no original game files are available to check, so it has not been verified against original data or live play. Whether consumer goods are calculated from the total including export income has likewise not been checked.

<a id="energy-output"></a>

## Energy shortage and factory output

Military production lines, idle military factories, and the construction queue shared by the player and the AI now interpolate between the original no-energy and full-energy factory baselines, using the existing energy coverage ratio. No World field is added and the save version is unchanged.

<a id="energy-output-依據與實作"></a>

### Basis and implementation

The `NProduction` section of the local `game-data/common/defines/00_defines.lua` provides two pairs of endpoints: civilian 4 / 5 CP, military 3.5 / 4.5 IC, and dock 2 / 2.5 IC. The existing [energy basis](economy-supply.md#script-energy-evidence) records the energy-shortage warnings and the interpolation structure. The endpoints have direct data support, but the exact original energy allocation has not been tested live.

The pure helper `Defines::factory_speeds_at_energy(r)` uses `base + (powered - base) × clamp(r, 0, 1)`. The per-country coverage follows `energy_report`: production divided by demand, at most 1. Zero demand gives 1, and negative supply does not produce negative coverage. When factories lack energy, the no-energy base is still provided. The full output is not simply multiplied by the coverage ratio. Actual military output uses `mil_ic_per_factory_at_energy`: the two endpoints are first converted to rounded hundredths of an IC, the full-energy endpoint follows `mil_ic_per_factory_day()`, and values are interpolated between the endpoints. A non-numeric (NaN) coverage ratio is treated as no energy.

Military output first computes the IC shortfall from the energy of the source country, and then transfers it together with the existing state efficiency and the subject military-factory transfer ratio. Allocating production-line factories and idle factories still uses the original physical effective capacity. This avoids misreading an energy shortage as "fewer factories" or deducting it twice. An IC shortfall of zero at full energy keeps the original exact rate, which avoids rounding differences from floating-point averages when there is no shortage. Production-line efficiency and the equipment-resource penalty are each applied once. A negative factory-output modifier is floored at zero.

According to the 2025-11-19 [official development diary](https://steamcommunity.com/games/394360/announcements/detail/603046864900588092), the factory output, construction speed and dock output modifiers are scaled by the energy ratio **only when their combined total is positive**. A negative total keeps the full penalty. The engine first sums the ordinary modifiers, the technology modifiers, and the corresponding entries of the original `industrial_capacity_factory_powered`, `production_speed_buildings_powered_factor` and `industrial_capacity_dockyard_powered`, and then applies this rule. The Czech `CZE_powerhouse_of_europe_idea` contributes +0.10 to each of its two original `industrial_capacity_*_powered` entries, which is covered by a data parsing assertion. The base IC and CP are still interpolated between the no-energy and full-energy endpoints described above, and the two steps are each computed once.

When a received subject's military factories are used, factory energy comes from the source country, while technology and national modifiers still come from the receiving country. For source group `i`, with effective capacity `cap_i`, source base daily output `rate_i`, and source energy coverage `r_i`, and with the receiving country's positive modifier total `M`, total output before production-line efficiency is `Σ(cap_i × rate_i) + M × Σ(cap_i × rate_i × r_i)`. A negative total becomes `(1+M) × Σ(cap_i × rate_i)`. The implementation weights the coverage ratio `Σ(cap_i rate_i r_i)/Σ(cap_i rate_i)` by **base IC**, not by factory capacity average. For 10 full-energy source factories (450 IC) and 5 transferred no-energy source factories (350 IC), with a +20% modifier, the receiving country's base daily output is 6250 IC, with an additional 900 IC from the energy modifier. The test measured 3575 IC at 50% idle efficiency. This is an engine choice that conserves the source, and the original subject mixed-source behavior has yet to be measured live.

Civilian output in `run_build_queue_with_cp` multiplies the energy-adjusted CP and the construction-speed modifier above through a shared executor. Each day, the AI takes one energy snapshot for all countries, and the manual and AI queues share the executor. Running a single country's queue directly still uses the same source. Factory payments, consumer goods and agent reservations are unchanged, and energy does not change the number of factories available for allocation. The actual progress of named dock orders also uses the positive-total scaling, and refit speed modifiers are still added separately.

Output uses the current coal import/export ledger, with the normal daily order of trade first and then production. Output no longer deducts coal from the ledger. `resource_need` keeps the full-energy estimate. It includes the complete powered-factory modifiers and floors negative capacity at zero, so trade can try to make up energy and equipment resources without locking itself into a shortage because of low output. The full-energy production preview also includes the powered-factory modifiers. After a technology is researched, and when a save is loaded, the two newly added modifier keys are rebuilt from static technology data.

<a id="energy-output-明確限制"></a>

### Explicit limitations

- v120 named-ship projects interpolate between the 2 and 2.5 IC endpoints using the country's energy coverage. The full category allocation is still limited.
- Demand, production and coverage follow the [energy rule](#energy-rule).
- By default the three factory categories share the national coverage ratio. There is also a category-priority policy explicitly marked `project_energy_priority_v1`, which must not be treated as the original's exact allocation. Transferred military factories keep the energy of their location. This is a conserving engine choice, and there is no live measurement of the original transfer yet. The civilian labor budget, which includes trade and subject factories, uses the coverage ratio of the building country, and has not yet been weighted by factory source.
- The three powered modifier keys described above and the positive-total scaling are implemented.
- The GUI production summary and per-line preview still use the full-energy estimate. This slice connects only the shared simulation calculation, and does not claim the UI is fully synchronized.
- No cross-day remainder is added for sub-IC / sub-CP amounts. The existing per-line daily integer IC and per-item integer CP rounding is used, so output below their precision is truncated.

<a id="energy-output-astra-p2軍工端點取整修正"></a>

### ASTRA P2: rounding correction for military endpoints

A legal non-default `POWERED_FACTORY_SPEED_MIL = 4.6`, stored as f32, becomes `4.599999904632568`. The first version multiplied the unrounded endpoint by 100 and then truncated per day, so one factory at 80% efficiency produced 367 IC. The rounded endpoint is 460, which should give 368 IC. Military output now uses a dedicated helper that interpolates between the rounded endpoints, so the energy IC shortfall is exactly zero at full energy. The civilian CP and dock endpoint helpers keep their original precision. A NaN coverage ratio falls back to the no-energy endpoint.

Focused validation added or extended:

- Non-default no-energy and full-energy endpoints 3.6 / 4.6. One factory at 80% efficiency yields 288 / 328 / 368 IC at 0 / 50 / 100% coverage. Both the actual finished goods and the remaining progress were checked, not just the helper.
- Subject source state efficiency restored from 39% to 40%. 10 physical military factories are equivalent to 4. After transferring half, each side keeps 2 source capacity. The full-energy overlord has 2600 IC and the no-energy subject 350 IC, for a total of 2950, the same as without the transfer.
- The actual Italian 20 military factories (keeping the original coal, energy consumption and factories, and isolating only the factory output, technology and equipment-resource modifiers): coverage `0.54399246 → 1`, daily IC **6470 → 7200**, finished goods **129 → 144**, and remaining IC **20 → 0** (50 IC per item). `production()` was called for real, and the whole-market coal import/export conservation check was kept.
- Focused `sim::energy`: **12 passed, 0 failed, 0 ignored** (real-data-tests, AOWW_REQUIRE_DATA=1). The program target passed strict Release Clippy, and local rustfmt and the diff check passed.
- An extra strict `--all-targets` run was blocked by 48 lint warnings in existing tests. The diagnostics involve only 27 files that are byte-identical to the specified base. They were not modified, and the warnings were not relaxed. The log is recorded at `target/verification/energy-p2/clippy.log`. The normal program target log is `clippy-bin.log`.

After P2, `bench --days 1100 --war dynamic --threads 8 --cores all`: **2356 divisions, `80b61904d954d22c`, same** (56.39 ms/day). This matches the 8-thread result of the first version, a08ade1. This non-default endpoint correction did not change the result for this default data scenario, and it was not used to explain the 47-division difference between the first version and the base. The log is at `target/verification/energy-p2/bench1100.log`. The parent task still needs to schedule the narrow ASTRA recheck and integration. Nothing is pushed.

<a id="script-energy-evidence"></a>

## Coal and energy: original-game basis and test plan

Coal is the seventh resource. Energy modifiers, AI coal buying, military and civilian production, and the v120 dock energy output are all connected. The original constants and the inferred formulas are kept below. A combination that has not been measured must not be promoted to a confirmed original rule.

Initial investigation: on 2026-10-03, the original constants for factory output at full energy and at no energy, and the original text of the energy-shortage warning, were found in the local 1.19.3 game files. The original gap 1 is resolved, and the structure of the output formula has an original basis. The items still to be checked below are the open questions about energy demand and allocation. The scaling rule for the combined positive and negative modifiers was supplemented by the follow-up official development diary cited in the section above.

<a id="script-energy-evidence-一原版依据"></a>

### 1. Original basis

### A. `common/defines/00_defines.lua` (`NProduction`, lines 624–639)

| Constant | Value | Original comment / meaning |
|---|---|---|
| `ENERGY_RESOURCE` (`NGame`) | `"coal"` | The resource that produces energy |
| `RESOURCE_TO_ENERGY_COEFFICIENT` | 9.0 | Energy per unit of coal |
| `BASE_COUNTRY_ENERGY_PRODUCTION` | 10.0 | Base national energy |
| `BASE_ENERGY_COST` | 0.25 | Energy consumed per factory |
| `ENERGY_SCALING_COST_BY_FACTORY_COUNT` | 0.0225 | Increases with total factory count |
| `ENERGY_COST_CAP` | 6.6 | Cap on energy consumed per factory |
| `ENERGY_SCALE_PER_TRADE_FACTORY_EXPORT` | 0.25 | Proportion of trade-derived factories counted in the increase |
| `BASE_FACTORY_SPEED` / `_MIL` / `_NAV` | **4 / 3.5 / 2.0** | Output per factory with no energy (civilian, military, dock) |
| `POWERED_FACTORY_SPEED` / `_MIL` / `_NAV` | **5 / 4.5 / 2.5** | Output per factory at full energy |

This full-energy set is exactly the classic values from before the energy system was added (civilian 5, military 4.5, dock 2.5). In the development diary, "5 / 2.5 / 4.5" refers to the full-energy values, and the "base output" in the diary's examples is `BASE_FACTORY_SPEED*`. This resolves the original gap 1.

### B. Localization text (`localisation/english/`)

- The energy-shortage warning in `alerts_l_english.yml`: each civilian and military factory and each dock "provides" a fixed amount less, and the three modifiers for construction speed, factory output and dock output each "decrease" by a percentage. The heading reads "demand X% met". This matches the development diary: factories do not stop, and output is interpolated in proportion between the no-energy and full-energy values.
- `production_l_english.yml`: civilian (Building), military (Military) and dock (Dockyard) each have an energy ratio (`INDUSTRIAL_ENERGY_RATIO` and similar), and each has a "powered capacity" (`BUILDING_IC`, `MILITARY_IC`, `NAVAL_IC`). There are also demand, the energy actually obtained, and the state's "energy efficiency" and category consumption.
- Top-bar tooltips `TOPBAR_TOTAL_COAL` / `TOPBAR_COAL_CURRENTLY_USED` separate the coal that could be used from the coal being consumed now. This suggests coal is consumed on demand, and surplus coal can be kept for other uses such as export.
- Modifier names: `production_speed_buildings_powered_factor` (construction speed), `industrial_capacity_factory_powered` (factory output), and `industrial_capacity_dockyard_powered` (dock output). The [official development diary](https://steamcommunity.com/games/394360/announcements/detail/603046864900588092) of 2025-11-19 gives the rule for the **combined** total of these three modifiers: scale with the energy satisfaction ratio only when the total is positive, and keep the full penalty when it is negative.

### C. Documentation and content data

- `triggers_documentation.md`: `energy_ratio` is the "current energy satisfaction ratio, 0 to 1". The original scripts use it in two places, both as `energy_ratio < 0.9` in AI weights.
- `modifiers_documentation.md`: `energy_gain_factor`, `factory_energy_consumption` and `energy_scale_per_trade_factory_export_factor` apply to countries. `local_factory_energy_consumption` and `local_factory_energy_consumption_per_infrastructure` apply to states.
- Values in the original scripts:

| Source | Modifier | Value |
|---|---|---|
| Economic laws (`_economic.txt`) | `factory_energy_consumption` | Isolationism / Civilian Economy −0.3, Low Mobilization −0.15, Early Mobilization 0, War Economy +0.25, Total Mobilization +0.5, etc. |
| Tech `improved_` / `advanced_equipment_conversion` | `energy_gain_factor` | +0.15 each |
| Dams, nuclear power plants | `local_factory_energy_consumption` | −0.65 / −0.50 |
| Hardened power grid `energy_infrastructure` | `local_factory_energy_consumption_per_infrastructure` | −0.075 (per state infrastructure level) |
| Czech, Siamese, Spanish national spirits, leader traits | Both | ±0.02 to ±0.45 |

- Coal is tradeable in `common/resources` like any other resource (`cic = 0.125`, `convoys = 0.1`), and the AI setting "minimum civilian factories to want to import coal" is 10 (`MIN_FACTORIES_TO_WANT_TO_IMPORT`). No equipment consumes coal.

<a id="script-energy-evidence-二据此整理的公式"></a>

### II. Engine rule

The formulas are in the [energy rule](#energy-rule). Output per factory = `BASE + (POWERED - BASE) × r` (civilian 4 + 1·r, military 3.5 + 1·r, dockyard 2 + 0.5·r with the local defines), and the powered modifiers scale with coverage only when their total is positive, as the developer diary describes. Military factories transferred from subjects keep their source's coverage, weighted by base IC; civilian construction weights handed-over factories by their subject's coverage ([mixed sources](#civilian-mixed-energy)).

State local modifiers enter the batch demand, the one-country report and the category weights through `state_energy_consumption_modifier` in `crates/core/src/sim/energy.rs`. `checked_state_energy_reduction_reaches_military_output_and_priority_once` checks demand, category coverage and military IC; `export_trade_factories_scale_energy_cost_without_duplicate_physical_consumption` checks export scaling; `energy_counts_each_state_with_its_usable_share_in_batch_and_single_reports` checks that cores and occupied states count their usable share the same way in production and in the report.

<a id="supply"></a>

## Supply: implemented rules and approximations

This document retains the supply implementation and its historical checks.
Later [air combat](air.md#air-combat) adds interception losses, and
[air supply](air.md#air-supply) adds transport-plane supply missions. Save versions
and timings below describe the original batches, not the current executable.

Supply decides how far an offensive gets and whether a pocket holds. The
engine follows the game's own rules and constants (`NSupply` and `NMilitary`
in `common/defines/00_defines.lua`, read into `Defines`), with the
approximations listed at the end.

<a id="supply-daily-where-supply-is-worldsupply"></a>

<a id="supply-routing-v158"></a>

### v158: multiple sources and shared route capacity

`World::supply` first snapshots actual division demand, including province consumption and border-war factors. Local supply covers it once. Capital-funded domestic allocations then share the country's native industrial supply budget, every undirected physical railway and each source node's throughput. Sea exports use the remaining **same** capital/rail/port ledger. Imported capacity then supplements remaining demand through the remaining rail and node budgets. One province may combine several hubs and imported ports; one hub may receive supply over several routes. No source, railway segment, receiving port or source-to-province last-mile limit can be reused above its budget.

The pure allocator repeatedly finds residual widest paths, chooses a currently viable source/node for each unmet recipient, and scales the round's requests by their common source, rail and node limits. Once a bottleneck is exhausted, another source or alternative rail path can supply the remainder. Province order breaks sub-hundredth rounding ties. Train shortage converts remaining rail slots into cargo using the country's existing native train factor; delivering cargo charges the inverse number of slots, rounded up. Thus a rail bottleneck of 10 with train coverage 0.5 carries at most 5, even when the capital's budget is 20. Direct local service at an imported port does not charge trains until it traverses a railway. This common-slot interpretation for allied traffic, demand-proportional rounds, domestic-before-export priority and stable country order for export reservations are explicit engine allocation choices; native data does not establish an exact fairness or optimal-flow algorithm. Greedy residual paths are conservative and need not find a mathematically maximal multicommodity flow.

Every sea destination considers each usable export port. Source ports, capital output, physical railways, convoys and the destination's unloading capacity are jointly bounded. v158 permits several saved shipments with the same `(owner, destination)` and different source ports; ordering/identity is `(owner, destination, source)`. v116–157 single-source saves retain their old validation, and writing a multi-source destination into those formats is refused. Live loss, capture, rail conversion, blockade, nuclear damage and repairs revalidate the existing voyages without allocating replacement hulls in the same day.

<a id="allied-ports"></a>

**Allied port receipt (from v214, engine rule)**:
- **Condition**: when domestic units fight in territory controlled by an ally, and there is no overland railway connection between the two countries, domestic convoys may use that ally's port as a receiving port for sea-supply transport. Departure ports, export railways, and convoys are still paid by the domestic country.
- **Controller priority**: ports supplied by the ally itself via sea (not on the domestic railway network) are not shared.
- **Allocation**: other allies share port unloading capacity in proportion to their units' supply requirements inside that ally's territory (largest remainder method, tie-broken by smaller country ID), each country not exceeding its own demand, and the total not exceeding port capacity.
- **Delivery**: supply delivered to an allied port acts as a domestic supply source and is distributed locally to meet demand.
- **Voiding**: if the port changes hands in transit, ceases to be an ally, or its share disappears, that day's transport is voided.

The following paragraph is a historical record from 2026-10-11, when only domestic ports were permitted:

Allied combination (GLM2 audit, 2026-10-11): ground rail traversal crosses provinces held by the country or an ally, and the delivered projection spreads over owner-or-allied land, but sea-supply export sources and receiving targets remain ports the owner itself controls (`sea_trade_ports`), and voyage revalidation requires owner control at both ends. The regression `sea_supply_allied_land_relays_exports_but_allied_ports_are_not_endpoints` pins this combination: an ally on the mid-rail province keeps both export ports funded within the same shared edge budgets, the same handover to a non-ally cuts the relay, an allied port is neither an export source nor a receiving target, and a level-1 allied port removes exactly its own 800 (hundredths) share. Whether vanilla allows an ally's port as a convoy endpoint is still awaiting a usable source; the wiki was unreachable again on 2026-10-11 (same access failure as 2026-10-09), so the owner-only endpoint rule stays an explicit engine interpretation rather than a native-data rule.

Native `NSupply` explicitly says capital industrial output also caps other nodes, and `NODE_FLOW_BONUS_PER_RAIL_LEVEL` uses the node's **bottleneck railway level**. Both now use that data: the bonus follows the route to the node rather than the largest incident branch. Damaged railways retain the native minimum-flow floor; capture cooldowns, train shortage, node disruption, motorization and effective damaged port/hub levels feed the live graph. The existing player/script railway construction and repair queues update that same graph. v161 adds ordinary new port/hub construction to this same live topology; see [the implementation below](#logistics-v161).

Positive-demand province values represent actual allocated supply plus local supply. Empty provinces retain the existing best individual-node potential for the supply map and arrival preview; those advertised values reserve no goods and are not allocation receipts. Hourly nuclear/repair refresh keeps the daily division-demand snapshot and re-adds only already delivered air drops, so it cannot relaunch an air supply sortie or pay its fuel twice.

Current-format loading retains the saved daily `supply` and `rail_connected` projection even when later movement or recruitment has consumed the next export budget. Unsaved hub capacity and train requirements are rebuilt after infrastructure and template modifiers; loading does not launch shipments, charge stock or advance the supply tick. The next normal supply update refreshes both the projection and runtime caches. Pre-v116 saves retain their explicit ground-supply migration.

Deferred v158 fixtures cover combined sources, demand-proportional source sharing, common and opposite-direction railway bottlenecks, alternative paths, last-mile reservations, live multi-port sea supply and save refusal, actual-base fuel transfers, fractional debit, isolated airports, capture loss, carrier pool selection, pending projections and atomic corrupted-save rejection. The selected `supply_distribution_`, `sea_supply_` and `airport_fuel` fixtures passed in the v161 unified run; other air-drop fixtures are outside this batch. Native constants were read from the installed files; the original executable's exact allocation and fuel-cargo conversion remain comparison work.

### Historical daily model (v49–116)

1. **Rail capacity to hubs** (`World::rail_capacity_to_hubs`). The directed
   railway graph, active levels and damaged levels are mutable world state.
   v50 saves also contain province-level railway conversion cooldowns and the
   prior-controller snapshot; v49 saves initialize these to zero/current
   ownership. v51 adds fractional train-loss carry by country; v50 and older
   saves initialize it to zero. v52 adds province-level supply disruption;
   v51 and older saves initialize it to zero. v53 adds state-level fractional
   railway spill-damage carry; v52 and older saves initialize it to zero.
   v49 saves contain the graph and damage; v47–v48 saves have
   topology and active levels and initialize damage to zero. Earlier saves rebuild the original topology
   and use their saved levels when available (or initialize from
   `map/railways.txt`).
   Scripted `build_railway` effects add adjacent land-province links or raise
   existing links by the requested level, capped at the rules maximum. For each
   country, a widest-path search runs from its capital along the live railway
   graph (initialized from `map/railways.txt`, then extended by scripts)
   through land held by it or its allies. A rail edge with
   `built = active level + damaged level` carries
   `max(RAILWAY_MIN_FLOW, RAILWAY_BASE_FLOW + RAILWAY_FLOW_PER_LEVEL * (built - 1) - RAILWAY_FLOW_PENALTY_PER_DAMAGED * damaged)`
   (10 + 5 per extra built level − 5 per damaged level, with a 5 minimum).
   An existing segment stays connected at minimum flow when all its levels
   are damaged; an absent segment carries no flow. A hub (`map/supply_nodes.txt`) gets the
   bottleneck of its best route. A province captured from a country it was at
   war with blocks rail traversal for `RAILWAY_CONVERSION_COOLDOWN` days, or
   `RAILWAY_CONVERSION_COOLDOWN_CORE` when the captor has a core there.
   Networks cut off by land receive only funded daily overseas shipments,
   limited by connected capital/source-port, shared rail/port capacity, the
   legal sea route and allocated convoys; see v116. Countries run in parallel on per-thread buffers;
   each writes only the provinces it controls. Train demand is estimated from
   each reachable land hub's source flow (including railway-level and
   motorisation bonuses, capped by railway throughput) and its shortest
   railway-hop distance to the capital, using `NUM_RAILWAYS_TRAIN_FACTOR` and
   `SUPPLY_POINTS_PER_TRAIN`.
   When demand exceeds `MIN_TRAIN_REQUIREMENT`, the train stockpile scales
   rail capacity between `MIN_TRAIN_SUPPLY_FACTOR` and full capacity. New
   games start with `DEFAULT_STARTING_TRAIN_RATIO` times that estimate.
   The construction panel also accepts a railway start and end province in
   the same controlled territory. It finds a shortest land route and queues
   one project per unfinished segment and level. Each project costs the
   original `rail_way` base 170 construction points plus 130 per additional
   level; completed projects update this same live graph. In the supply map,
   damaged segments remain visible as dashed amber lines, including segments
   with no active level, so the repair queue has a visible location reference.
2. **Sources** (`World::supply_seeds`):
   - The capital: flow `CAPITAL_INITIAL_SUPPLY_FLOW` (5.0), capped at
     `CAPITAL_SUPPLY_BASE + 0.3 * civilian + 0.6 * military + 0.4 * dockyards`
     over the country's factories.
   - Every hub the railway reaches: flow `NODE_INITIAL_SUPPLY_FLOW` (2.8) +
     `NODE_FLOW_BONUS_PER_RAIL_LEVEL` (0.34) per level of its best railway,
     plus the motorization bonus, capped at its rail capacity. The supply map
     cycles through off, half and full motorization. Full motorization commits
     `SUPPLY_HUB_FULL_MOTORIZATION_TRUCK_COST` trucks from that country's
     stockpile; the half level currently costs half that amount. Lowering the
     level returns the corresponding trucks to the same stockpile. Capturing
     a hub clears its level and payer without refunding the former controller.
   - Naval bases with land supply or a funded sea delivery: flow
     `NAVAL_BASE_INITIAL_SUPPLY_FLOW` (3.3), capped at their actual funded
     capacity and port throughput. A convoy stock alone is not a source.
3. **Spreading** (`spread_flow`). From each source, breadth-first over
   provinces held by the same country. Each step into province `p` costs
   `(STARTING_PENALTY + ADDED_PENALTY * steps_taken) * m_p`, using the
   source kind's `*_STARTING_PENALTY_PER_PROVINCE` and
   `*_ADDED_PENALTY_PER_PROVINCE`. `m_p` is the terrain's
   `supply_flow_penalty_factor`, times `1 - SUPPLY_FLOW_DROP_REDUCTION_AT_MAX_INFRA
   * infra / 5`. The flow is used up after two to four provinces. A province
   keeps the best flow any source brings: the most supply
   (`min(flow, cap)`), then the most flow left, then the fewest steps.
   Sources run in parallel and combine with an atomic maximum on a packed
   key (`Flow::key`), so the result does not depend on the thread count.
4. **Local supply.** Every held land province adds
   `(infra * INFRA_TO_SUPPLY + VP_TO_SUPPLY_BASE + round(vp * VP_TO_SUPPLY_BONUS_CONVERSION)) * SUPPLY_BASE_MULT`
   (the victory-point terms only where there are victory points).
5. **Demand and ratio.** A division needs the sum of its sub-units'
   `supply_consumption` (a 1936 infantry division about 1.0). A province's
   ratio is `min(1, supply / demand)` (`World::supply_ratio`, per mille).

Values are stored in hundredths of supply points (`supply`,
`supply_demand`).

<a id="supply-hourly-what-supply-does-move_one-battle_one"></a>

### Hourly: what supply does (`move_one`, `battle_one`)

- **The division's shortage** (`Division::supply_lack`, per mille) moves
  towards its province's shortage by at most
  `ARMY_MAX_SUPPLY_RATIO_GAIN_PER_HOUR` (15%) an hour.
- **Combat**: the four `COMBAT_SUPPLY_LACK_*` penalties, scaled by the
  shortage:
  - attacker: attack −25%, breakthrough −65%;
  - defender: attack −35%, defence −15%.
- **Organisation**:
  - Recovery goes from the supplied to the unsupplied rate with the
    shortage, and loses up to `OUT_OF_SUPPLY_MORALE` (20%) more.
  - Maximum organisation falls towards `SUPPLY_ORG_MAX_CAP` (35%) when fully
    cut off.
- **Attrition**: below `SUPPLY_THRESHOLD_FOR_ARMY_ATTRITION` (35% supply),
  attrition grows to `OUT_OF_SUPPLY_ATTRITION` (0.2). Each hour it costs
  `attrition * ATTRITION_EQUIPMENT_LOSS_CHANCE` (0.005) of full strength,
  which is at most one point an hour, about 2.4% a day.
- **Reinforcement** stops for a division with no supply at all.

<a id="supply-approximations"></a>

### Approximations

- The damaged-rail flow equation interprets the vanilla define comments as a
  per-damaged-level capacity penalty with a `RAILWAY_MIN_FLOW` floor. It has
  not yet been compared against measurements from the original executable.
- Conversion cooldowns distinguish captures during an active modeled war and
  whether the captor has a core in the state. The game's civil-war-specific
  zero-day override is parsed but is not yet connected to the current civil_wars
  context when selecting conversion cooldowns.
- The game's exact penalty accumulation and its logistics falloff curve
  (`SUPPLY_FLOW_DIST_LOGISTICS_FALLOFF_*`) are not public. The rule above
  uses the published constants in the obvious way.
- The historical per-province source-cap approximation was superseded in v158.
  Sources now share a total goods budget across all consuming recipients; the
  map preview for an empty province reserves no goods.
- Rivers are not in the map data the engine loads, so
  `SUPPLY_FLOW_PENALTY_CROSSING_RIVERS` is not applied.
- Hub motorisation has off/half/full levels on the supply map. The full bonus,
  full truck cost and marginal-effect decay are read from `NSupply`; level 1
  receives the larger diminishing-return increment and level 2 completes the
  full bonus. The original automatic priority allocation across multiple hubs
  is not modelled. Proportional half-level truck cost and the two-increment
  bonus split are deterministic interpretations of the vanilla three-frame UI
  and define values, and still need comparison against the original game.
- Logistics strikes reduce the attacked country's train stockpile using
  `AIR_WING_ATTACK_LOGISTICS_TRAIN_DAMAGE_FACTOR`; fractional train losses are
  saved between days. This logistics path still uses effective plane count as an attack proxy,
  rather than all named-model bombing statistics. The engine accumulates
  per-hub disruption, applies `SUPPLY_DISRUPTION_DAILY_RECOVERY`, and uses the
  NAir disruption curves to mitigate train damage. Throughput currently loses
  1% per disruption point, capped at 100%; this conversion is an explicit
  approximation and has not been measured against the original executable.
  The NAir railway spill factor now accumulates the corresponding fraction of
  train damage per target state and damages a controlled live rail segment when
  it reaches one whole level; the carry survives v53 saves. Train attack value
  is still proxied by effective plane count, and the segment selection and
  one-level damage conversion need calibration against the original executable.
  Interception losses are handled by the air-combat system. Province-level
  train routing is not implemented.
- Railway conversion cooldowns are visible as blue dashed segments on the
  supply map; bomb-damaged rail remains amber and dashed. Civil-war-specific
  cooldowns remain unavailable because wars do not yet distinguish civil wars.
- The 30-day ramp to the maximum out-of-supply penalty
  (`MAX_OUT_OF_SUPPLY_DAYS`) is not implemented. `SUPPLY_GRACE` is implemented
  per division as emergency rations consumed hour by hour and restored when
  fully supplied. Train demand currently uses a deterministic shortest-hop
  estimate; the game's internal routing and load-balancing algorithm may
  differ.

<a id="market"></a>

<a id="international-market"></a>
## International equipment market

`crates/sim-economy/src/market.rs`, `crates/sim-economy/src/market_ai.rs` (v133): the international market from Arms Against Tyranny (the engine treats installed DLCs as owned). Countries list equipment, buyers sign purchase contracts paying with civilian factories and equipment subsidies, and goods are periodically delivered overland or via convoys.

- **Offers**: one listing per army equipment type or aircraft (trains not supported), containing quantity and price level (low, normal, high). Players use `EconomyCommand::SetMarketOffer` (CLI: `sell KIND AMOUNT [low|normal|high]`); 0 unlists. Listed equipment remains in the stockpile and is issued from the seller's live stockpile upon delivery.
- **Price**: unit price = engine IC cost * `NMarket.IC_TO_CIC_FACTOR` (2) * price level factor (`LOW_PRICE_LEVEL_FACTOR` 0.75, 1, `HIGH_PRICE_LEVEL_FACTOR` 1.25), measured in CIC (civilian industrial capacity).
- **Purchase contracts**: `EconomyCommand::BuyFromMarket` (CLI: `buy SELLER KIND AMOUNT FACTORIES`).
  - Conditions: market access, sufficient seller listed quantity, assignment of 1 to `MAX_CIV_FACTORIES_PER_CONTRACT` (15) idle civilian factories, and seller acceptance.
  - Upon signing, quantities are deducted from the listing, and the price is locked at the current price level.
  - During the contract, the buyer's idle civilian factories are reduced accordingly, and the seller's civilian factories increase by the same amount (counted like export trade).
- **Payment**: each factory pays `NProduction.BASE_FACTORY_SPEED` (4) CIC per day. Eligible equipment subsidies provide an additional matching amount (`PURCHASE_CONTRACT_SUBSIDY_BONUS_SPEED_FACTOR` 1), deducted from the subsidy balance; payments never exceed the remaining contract total.
- **Delivery**: occurs once every `PURCHASE_CONTRACT_DELIVERY_TOTAL_DAYS` (30) days following contract signing; quantity is the minimum of what paid funds can buy, remaining contract amount, and seller current stockpile (reserve aircraft not in wings).
  - Delivered on the same day when both capitals have an overland connection.
  - Otherwise shipped along convoy routes from buyer to seller using buyer idle convoys (using identical berth calculations to lend-lease; scaled down if convoys are insufficient) at convoy speed; ships can be intercepted and sunk, losing cargo proportionally.
  - When fully delivered with no goods in transit, the contract concludes and factories are released.
- **Cancellation**: `EconomyCommand::CancelPurchase` (CLI: `cancel-contract ID`). Automatically cancelled daily if trading is no longer possible (embargo, war, market closed, one party capitulated). Undelivered quantities return to seller listings; paid unused CIC is forfeited.
- **Contract IDs**: new IDs are assigned as max ID among active contracts and all in-transit goods + 1. Cargo still at sea after cancellation retains its original ID and arrives at the original buyer without being credited to subsequent contracts; safe reuse only occurs after all references clear. `u32` overflow is rejected before modifying listings or factories. Using existing persistent fields, isolated convoys read back in v133/v134 preserve IDs without new formats or counters.
- **Seller acceptance**: AI sellers score offers via `NDiplomacy.EQUIPMENT_PURCHASE_ACCEPTANCE_*`: same ideology +15, non-aggression pact +25, differing factions −30, embargo −200, plus [relations](country.md#relations) * 1.1 (v141). Accepted when total score > 0 (threshold is engine approximation); trade influence is unmodelled. Player listings are automatically accepted.
- **Equipment subsidies**: `add_equipment_subsidy = { cic equipment_type seller_tags | seller_trigger }` (293 occurrences in original files).
  - `equipment_type` archetype maps to engine categories: small airframes map to fighters and CAS, medium airframes map to CAS, large airframes map to bombers (engine approximation), tank chassis maps to tanks; trains not applicable.
  - `seller_trigger` evaluated with seller as THIS, buyer as ROOT (e.g. `is_fascist_seller_trigger`).
  - A subsidy is removed once fully consumed.
- **Embargoes**:
  - `send_embargo = TAG` / `break_embargo = TAG`. Players use `DiplomacyCommand::Embargo` (CLI: `embargo TAG on|off`), costing `NDiplomacy.EMBARGO_COST` (100) political power; original "target generated threat 30" threshold unmodelled.
  - Triggers `is_embargoed_by = TAG`.
  - When either party embargoes the other, neither can conduct resource trade (existing contracts cancelled the next day), and market access is severed.
- **Market access**: `has_market_access_with = TAG`.
  - Access exists when both parties are alive, able to use the market, not at war, and not embargoed, as the original game automatically sends and accepts access requests by default (`REQUEST_AUTOMATION_AUTO_SEND/ACCEPT_MARKET_ACCESS_DEFAULT`).
  - Country rule `can_access_market = no` (isolationist economies, etc.) disables the market; `give_market_access = TAG` grants separate access for that country pair.
- **AI** (added standalone routine, not altering existing AI decision trees; runs every `NAI.EQUIPMENT_MARKET_UPDATE_FREQUENCY_DAYS` 11 days):
  - Selling: for each army equipment type, lists `EQUIPMENT_MARKET_BASE_MARKET_RATIO` (0.2) of stockpile minus unit/training needs at normal price; delists if below `EQUIPMENT_MARKET_DEFAULT_CIC_CHUNK_FOR_SALE` (150 CIC).
  - Buying: for each deficit army equipment type among sellers with access willing to sell, prioritizes subsidized sellers then cheapest sellers, requesting deficit quantity.
    - Factory counts must pay off within `EQUIPMENT_MARKET_NR_DELIVERIES_SOFT_MAX` (10) deliveries, not exceeding `EQUIPMENT_MARKET_MAX_CIVS_FOR_PURCHASES_RATIO` (0.1) of idle civilian factories.
    - Only one active contract per equipment type at a time.
  - Unmodelled: AI strategy market weights (`equipment_market_*`), convoy caps, cancellation upon poor efficiency or heavy losses, AI embargoes; player named aircraft trades connect to [exact AIR market](#exact-air-market-v213).
- **CLI**: `market` (listings and prices), `contracts`. Currently no market GUI.
- **Saves**: v133 persists listings, contracts, subsidies, embargoes and explicitly opened access; in-transit cargo records associated contract (by buyer convoy). Older formats reject writes if any exist; when all are empty they do not fold into checksums.

Validation:
- Synthetic tests cover price/category mapping, contract payment/delivery and factory balances, subsidy acceleration and seller restrictions, embargoes (triggers, access, contract cancellation and listing return, political power), market closure and reopening, AI listing/buying/delisting, and v133 round-trips.
- Real data tests verify all define values, original `is_fascist_seller_trigger` evaluations for GER/ENG, and transatlantic deliveries of rifles purchased by the US from the UK fully arriving.
- Numbering fixes cover new contracts by same/different buyers, cancellation after partial delivery, isolated high IDs, multi-batch cargo, v133/v134 round-trips and overflow rejection; real data verifies transatlantic UK-to-US shipments arriving post-cancellation without adding deliveries to subsequent contracts.

<a id="nuclear-production"></a>

## Reactors and nuclear weapon production (in development, v146)

Nuclear research facilities are used for special projects; nuclear weapons are produced by state buildings `nuclear_reactor`, `nuclear_reactor_heavy_water`, and `commercial_nuclear_reactor`. Reads original construction cost, icons, country/state modifiers, tech and DLC gates, `shares_slots`, and `group_by`. All three original reactor types share the per-state level-1 cap of the reactors group; damaged levels also consume capacity; queued projects across all countries in the same group count together. Historical and script grants may pre-exist; normal player queuing still requires unlocking technology.

Operating output belongs to the state controller; stockpiles and fractional production progress belong to the country. Producing nuclear and thermonuclear bombs checks `nuclear_production` / `thermonuclear_production` enables respectively, enabled by positive values, retaining 0.5 from data; no production occurs without operating reactors. Current derivation formula: `sum(operating_reactor_levels * building_production_factor) * max(0, 1 + country_output_mod) / NRAID.PRODUCTION_SCALE`. Both scaling constants are read separately; fixed storage tracks 10^12 as one complete weapon, transferring full units to stockpile daily while retaining remainders, and saving the last settlement day to prevent double-counting. Temporary loss of tech, halts, removals, or occupation does not wipe original country progress; occupiers continue from their own progress without inheriting stockpiles. This superposition reflects interpretation of installed data without comparative executable disassembly; full exact formulas are not claimed as accepted.

Reactors also contribute daily nuclear breakthrough points for NPROJECT; building project/specialization speed modifiers, and tech, ideas, advisors, leaders, doctrines, balance of power, and active decisions enter project progress. State construction speed, shared slots, resource outputs, and factory energy demand modifiers for commercial reactors connect to existing models, inheriting existing slot baselines, occupation efficiency, and energy allocation approximations. Building reactors grants a 20% construction factor per level of effective infrastructure; this combination rule awaits original comparison.

Damage accumulates as damaged whole levels and thousandths remainders; damaged whole levels cease providing modifiers; repair queues fix remaining damage, with costs following the engine half-cost rule. Exact damage thresholds, repair modifiers, commercial reactor breakthrough contributions, and production mixes await original validation. GUI/app builds pass; eight production/building fixtures are uncompiled or unexecuted; unified testing schedule in [current status](current-status.md), save gates in [save format](save-compatibility.md).

<a id="nuclear-strikes"></a>

## Nuclear strikes and additional building repair (in development, v147)

`launch_nuke` places nuclear weapons into a persistent delay queue, reading `NMilitary.NUKE_DELAY_HOURS` (currently 2 hours). Actions verify target/stockpile/ID capacity first, consuming once upon success via use_nuke; raids pre-reserve weapons, so `use_nuke=no` in original outcome scripts avoids duplicate deductions. Unit casualties take NRAID conventional/thermonuclear min and max ratios; organization and manpower use independent deterministic sampling; conventional bombs strike target provinces, thermonuclear bombs strike target states, without exempting friendly forces by nationality. Named equipment and shortage ledgers scale down with casualties without returning to national stockpiles; existing hospital and XP loss rules apply.

War support deductions depend on controller at actual detonation, NCountry weapon caps, and VP thresholds, calculated as the product of pre-detonation state peak infrastructure / 5 and target VP / threshold, bounded by deductible amounts. This product and state building damage allocations are data-driven interpretations awaiting live comparison. State civilian/military factories retain hundredths damage remainders; dockyards, airfields, refineries, AA, and radar gain repairable integer damage, with damaged slots and airfield/AA/radar caps occupied. Infrastructure damage is tracked per province; ordinary reconstruction consumes corresponding repair accounts; land/coastal forts, railways, and research facilities in target provinces (whole states for thermonuclear) enter active damage states. Reactor damage enters existing repair accounts. Under v148, conventional bombs destroy airfields and grounded planes only in actual airfield provinces, whereas thermonuclear bombs affect airfields state-wide; launched raids are not counted as grounded plane losses; maps without location data fall back to state capitals. Aircraft are physically destroyed, not returned to stockpiles. v156 connects port/supply hub blast damage, effective capacities, and province controller repairs; full rules and approximations in country rules; other unmodelled buildings and exact formulas remain open.

Additional damage can be queued through all existing GUI/JSON repair operations, completable only by the current controller, following half-cost rules. Results and detonation countdowns are published via core projections; GUI does not access World. Land combat splits into sequential parallel hourly segments by raid arrival and detonation windows; operating buildings, units, and air support are re-read after serial detonations; damage remainders are kept, and daily caps/roundings for XP/mastery/captures aggregate once. Detonations destroy all grounded wings and reserved batches before cancelling preparation actions that lost wings, preventing un-destroyed cargo planes from escaping back to stockpiles. v155 shared hourly cursors for named naval combat, air searches, and return-to-port; anonymous/mixed naval and ordinary air combat/strikes remain incompletely interleaved. v156 refreshes physical ground/sea supply and restores landed air drops post-blast without deducting fuel or intercepting again; carrier wings are not grounded aircraft. v147-155 fixtures belong to earlier baselines; v156 fixtures await unified validation.

<a id="native-truck-buffer-v197"></a>

## Returning trucks from the national buffer (engine rule)

When the shared national buffer holds more physical trucks than `wanted_supply_trucks`, the supply update returns the excess to national equipment by model. Demand follows the controllers of the nodes. A captured hub's reserved trucks follow the [captured-hub rule](#captured-hub-trucks). Every transfer conserves physical lots, models and origins.

<a id="physical-truck-natural-wear"></a>
## Natural wear of actual supply trucks (engine rule, 2026-10-31)

This section consolidates natural wear and repairs; validation progress and results are in [current status](current-status.md). Local `NSupply.TRUCK_ATTRITION = 0.003`, `TRUCK_ATTRITION_FACTOR = 0.65` come from `00_defines.lua` under NSupply (canonical NSUPPLY). This batch does not claim the full original formula. The engine rule daily rate is `max(0, base + domestic_and_local_truck_attrition) * native_scale * max(0, 1 + domestic_and_local_truck_attrition_factor + real_enemy_geo_enemy_truck_attrition_factor) * (1 - clamp(physical_reliability, 0, 1)) * actual_operating_time_share`.

Sources are physical lots deducted from inventory via real `hub_truck_allocations`. Only positive nodes/links used in formal supply allocations, remote deliveries, and winning SOURCE_HUB motorized last-mile paths deploy on duty; potential reach, zero demand, unselected hubs, national reserves, and co-located hubs losing out to capitals/ports suffer no wear. Operating share equals remote delivered flow / node capacity, capped at 1; a single fleet merges once across two delivery stages. Derived predecessors record paths selected by `spread_flow` without altering flow comparisons, tie-breakers, or flow metrics. Segments map to destination province states by distance; path and delivery flows weight state contributions summing to 1; multi-state segments avoid repeated wear calculations.

The actor is the allocation payer. Local factors apply only to the state holder's own trucks; enemy factors apply only to roads still controlled by the payer when the holder and payer are at war (e.g. split-control states); neutrals/allies do not borrow enemy or holder local factors. Country and STATE modifiers apply once each via shared state APIs. Named reliability reads actual design and production property deltas; anonymous models follow catalog contracts without fabricating named variants. Fractional carry is tracked per hub/owner/model/delta; natural losses use `discard_reliability_batch` to accurately deduct matching lots, named counts, origins, and properties. CAS settles up to the impact hour, followed by CAS damage deductions; natural wear windows inspect only survivors, avoiding double-deductions.

Frozen windows settle before sampling new rates; stable geography resamples small batches rather than recalculating the full supply graph hourly. Drops, reroutes, or demand changes rebuild supply, immediately reducing actual motorization bonus and deliverable throughput. Operating fleets segment serial military windows into 1-hour slices, including 24h final windows; modifier callbacks changing values do not retroactively alter past windows. Losses are capped at 1 truck per hour per unit to prevent non-finite arithmetic. Stockpile returns retain carry remainders, preventing clearing remainders by toggling motorization; only survivors return with donor and properties intact. Unoperating vehicles require no fabricated wear sources.

Formal motorization admission verifies prospective positive flow, real path states, native rules, and named delta reliability on clones of real stock/draw/allocation and supply plans, returning Err without deducting inventory. Direct state producers clone-simulate identical NCC books/pools on temporary candidate maps before supply checks, committing and refreshing only upon success. Daily entries inspect active sources; unresolved sources during execution record explicit `source_error`, halting subsequent hours and returning Err to `try_step_day` without treating unknowns as zero or panicking on source expects. Callers discard partial daily worlds under `try_step_day` contracts.

Pending captures are neither diverted, worn, nor guessed. Only newly captured hubs from hourly battle results settle closing windows against frozen work before handling via survivor policies; capture shares and existing logic remain unchanged. Manual/unsettled pending captures keep legacy rules. Dynamic country cleanup clears work/carry simultaneously, preserving original donor handling via existing lots methods.

New `TruckWearState` writes fully to VERSION 220 Header format without migrating old saves; reader validates clock, count, rate <= 1, usage, normalized state weights, road IDs, models (anonymous 0 or real Motorized designs), legal production deltas, and fractions. Identity is validated after full model tables restore; post-return carry and captured pending states remain legal without requiring identical holder/held. Core single-hub reports expose held, expected hourly rates, and remainders only to actual holders/payers. New cases cover formal dispatch -> natural loss -> reduced supply -> origin return, native rates and 24h real carry for native models, rate timing, CAS/zero/off-duty states, split state/enemy actors, real capture results, production properties, full Header and negative payloads, and identical 1/8 thread save-load continuations; tests and repair results are defined by [current status](current-status.md).

### Capture receipts and uncommitted clocks

Real hourly battles clear capture staging lists upon frontline expansion. The tail end of truck sequencing reads existing, retained peace controller-change receipts to recognize newly captured hubs, settling frozen windows for former owners before applying existing survivor capture shares and disposal. This fixes missing settlements without altering capture ratios, original donors, capacity, or manual pending policies, avoiding fabricating capture events from net controller values.

Empty projections without actual work or historical carry retain uninitialized clocks; simple supply refreshes add no persistent state. Clocks instantiate upon real dispatch; commenced work, post-return carry, and legal capture pendings keep original timing without clearing remainders through projection rebuilds.

This fixture explicitly loads all saved templates; native `motorized_equipment_1` reliability takes 0.65 from parent `motorized_equipment_0` rather than borrowing 0.8 from archetype. Named production-property cases distinguish baseline and improved counts within delivered goods, dispatching two batches simultaneously to verify losses, origins, returns, and full Headers. These are source and setup fixes without relaxing conservation, capture shares, or save-load assertions; validation results are defined by [current status](current-status.md).
