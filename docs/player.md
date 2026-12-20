<a id="cli-與玩家-json-介面"></a>

# CLI and Player JSON Interface

This batch's native air wing names and per-item grouping passed a bounded, targeted check: the domestic air JSON and CLI, and the GUI for a selected wing, keep the explicit names. Unknown names keep their existing display, and no player rename operation is added. Full desktop acceptance remains for last.

Historical land-based aircraft now use the existing air/model batch interface and are shown in the native state; named models are kept separate from foreign creators. The locations of explicitly foreign bases have been restored. Use permissions still follow the existing rules, and the full original transit conditions are still to be verified. Display of native wing names and groupings is not yet fully wired in. This batch's 361 core tests and 40 interface checks, plus the single-day check, passed. This does not mean full air force or desktop acceptance is complete.

In a new game, historical carrier wings appear in the existing air list, in carrier_base / wing.carrier, and in the model batches. Currently the mounted source covers 369 aircraft across 11 carriers. The actual owner and the model's creator are kept separate; holding foreign aircraft does not grant their production blueprints. The classification, slots and parent chains of native derived airframes are now expanded, while full admission for legacy fixed derivations and for unreferenced historical blueprints is still pending. See historical carrier wings. The 328 core tests, 40 interface checks, build and single-day 1/24-thread consistency check passed; full desktop acceptance remains for last.

The carrier_base / wing.carrier rows of the domestic air JSON for carrier aircraft add sortie_sources.general/fighter, which list the six sortie sources separately, together with the coefficients before mission limits. The GUI shows the general and fighter baselines; weather, range and payment caps limit them separately. See carrier sortie sources. This batch's 40 interface / JSON / localization targeted checks passed; full desktop acceptance remains for last.

The fleet grouping GUI shows the ordinary admiral trait modifier percentages, the number of applied rows and the items pending verification. Native game labels take priority; when a label is missing, Chinese and English fallbacks are used. The domestic JSON's ordinary_admiral_traits lists active_traits, applied_traits, modifiers, unknown_traits and unsupported_normal_modifiers; it is null when nothing is assigned. 39 interface / localization checks passed. See ordinary admiral traits.

In v193, the admiral's attack and defence sub-skills can reach 10, and the corresponding native attack/defence modifier can be shown as +50.0%; the total level still uses the existing cap of 9. Old saves keep the skill values originally computed, so loading a save does not wrongly add a level to an existing difference. 33 GUI / JSON and core / single-day checks passed. See naval sub-skills and compatibility.

The admiral grouping window also shows the ordinary attack and defence skill contributions; `?` means the corresponding native data is missing. The two modifiers in JSON `parent_fleet.ordinary_admiral_skills` keep unknown values as `null`, and state explicitly that they apply only to actually named members. See native admiral skills. All 33 player GUI / JSON targeted checks in this batch passed; the core and single-day evidence is in the links above.

<a id="parent-fleets-v192"></a>

## Fleet Grouping Operations (v192, bounded validation passed)

The "Fleet grouping" window in the naval panel provides name input, tabs, multi-select of task forces, and admiral assignment. It is separate from the window for grouping and transferring physical ships. Grouping IDs, task force IDs and ShipId are distinct identifier spaces. The available JSON actions are `parent_fleet_create {name,taskforces}`, `parent_fleet_rename {parent,name}`, `parent_fleet_reassign {parent,taskforces}`, `parent_fleet_admiral {parent,admiral}` and `parent_fleet_remove {parent}`; admiral=null removes the assignment.

The `parent_fleets` query lists only domestic groupings, their reliable coverage status, unassigned task forces and selectable admirals. `fleets` keeps the original kind=fleet / zone data for compatibility and adds kind=parent_fleet / parent_fleet_coverage. Creating a grouping requires a non-empty name and at least one existing friendly task force. Moving the last child task force deletes the now-empty source grouping, and manual removal accepts only empty groupings. Rejected requests do not advance the revision and do not write a receipt; successful commands follow the existing command_id retry contract.

Native OOB relationships can be preserved. Old saves without relationship data show as unknown; the task force count must not be presented as the parent fleet count. The admiral's combat effects and the full original rules are still to be verified. This batch's 32 player JSON / GUI targeted checks passed; 198 core tests and the single-day 1/24-thread consistency check passed, with evidence at `target/validation/parent-fleets-v192/verification.json`. Hands-on desktop acceptance remains for last, as agreed.


<a id="physical-market-cipher-rail-v190"></a>

## Named Market Trades, Cipher Intelligence Admission and Railway Cooldown (v190, bounded validation passed)

The GUI distinguishes listings of the same category by seller/kind/model, and the actual model selection is sent to the new Core command. JSON market_inventory lists only the observer's inventory, market_offers lists only public listings, and market_contracts lists only the buyer's and seller's contracts; a contract keeps the executed unit price. The CLI sell/buy accepts a trailing MODEL. When an old JSON omits model, serialization still omits it, preserving the saved receipt fingerprint. Model 0 keeps trading by the old category, and the shipment branch that keeps the reserved model is enabled only when an exact commitment exists.

The international market can assign a physical model to existing supported LAND categories, listing, reserving and ordering model by model, priced from the frozen model IC and the existing NMarket coefficients. Daily payments, named batches, source/manufacturing attributes, actual sea routes and losses, arrival capacity and leftover stock, and cargo orphaned by cancelled orders all go through the existing physical flow. Arrived leftover stock is kept with the explicit market_arrived marker and releases the transport ship; it is not paid again, and sea losses are not recalculated. Buying grants no design or manufacturing license and no MIO.

Scope is limited to ordinary stock of existing supported LAND categories. The captured pool, new types, trains, missiles and precise AIR are not extended, and this does not claim the original game forbids these trades. Shipments arriving after a country's defeat or during a war, and country resets, follow the existing disposal policy; payment refunds, full original quote rounding and political eligibility are not guessed. The six categories are not all complete; the full suite, 365/1100-day runs, per-DLC checks, real external legacy saves, and desktop and original-executable comparisons remain for last.


<a id="mio-management"></a>

## Military-Industrial Organization Traits / Policy Management (v169)

The "Military-industrial organization management" entry in the production panel opens the domestic organization list and pauses the simulation. It shows size, funds, trait points, mission count / capacity and the current policy. The trait page shows prerequisites, exclusions, native bonus values and blocking reasons; the policy page shows scope, cost and remaining cooldown days. Buttons are enabled only for currently legal options. Organizations and options are paged; "Details" lists each item's full prerequisites, exclusions and bonuses, and long lists can also be paged. Esc or the close button returns to the production panel. The displayed bonuses are the loaded definition values; this does not claim every modifier is already consumed the way the original game does. For full consumption coverage see MIO inventory.

GUI actions use the existing player JSON revision and successful-receipt path, identifying the organization and the trait/policy by token, and are re-checked when executed. Stale observations, insufficient political points, cooldowns, missing trait points, unmet prerequisites or exclusions, and foreign organizations are all rejected. Resending the same successful request after saving does not charge political points or trait points again. After submission the GUI waits for the actual reply, and rejection reasons are shown as notifications.

New queries:

| topic | Scope and parameters |
| --- | --- |
| `mios` | Domestic organizations that are available or have progress, including stable token, name, size, funds, points, unlocked traits, production lines, current policy and mission capacity |
| `mio_traits` | Required `organization`; lists only visible or unlocked traits, including prerequisites / exclusions, bonuses, `available` and `blocked` |
| `mio_policies` | Required `organization`; lists the policies that are admitted at initialization and currently visible, the current policy, and the explicit removal option; includes `cost_hundredths`, `cooldown_remaining_days`, scope / bonuses and admission reasons |

All three use search, offset, limit and available_only. They do not change the revision and do not expose other countries' organization status. The removal option in `mio_policies` has `token=null`; the cost is one hundredth of a political point, not experience. The cooldown uses the current old policy and the actual country / organization modifiers; unknown or illegal values are not guessed.

New action `mio_policy {organization, policy}`: policy is the native policy token, and null removes it. It follows `mio_unlock_trait {organization, trait_token}`: a new request for an already unlocked trait, or for the policy already in effect, is explicitly rejected, while an exact resend of the original successful command_id still returns the original receipt. The same-policy no-op behaviour of the underlying existing Command is kept. The cooldown after removing a policy uses the existing backend rules; no persistent field was added and the save version was not bumped.

Text CLI: `mio traits ORGANIZATION`, `mio policies ORGANIZATION`, `mio unlock ORGANIZATION TRAIT`, `mio policy ORGANIZATION POLICY|none`. The native terminal forwarder can use `query mio_traits --organization TOKEN` / `query mio_policies --organization TOKEN`, as well as the original JSON command. `blocked` in query output is a stable reason code.

For this batch's validation results see [current status](current-status.md). Screen rendering and targeted operations do not replace final desktop acceptance.

v165 adds `sam_defence_policy {mode,target_types}` and `sam_defence_launcher {launcher,enabled}`. The mode is `native_unresolved` or the explicit `project_aa_factor`; the target list uses the real IDs `guided_missile_equipment`, `ballistic_missile_equipment` and `nuclear_missile_equipment`. The `raids` query shows the mode and the two original unverified flags, and SAM physical stock is kept separate from ordinary offensive missiles.

`faction_doctrine_sharing {folder,enabled}`, `faction_theater_set {theater,commander,members,regions}` and `faction_theater_remove {theater}` use the same admission gates as Command. `theater=0` creates a new real ID; members are country tags, and regions are real strategic region IDs. The `faction_theaters` query returns the FI, the folder switch and the appointed entities. The player selects members and regions manually; ordinary generals are not appointed automatically, and not all branches are switched on.

## v165 Player Actions

`VolunteersSend` takes a target tag and division IDs; `VolunteersRecall` takes a target tag. The `volunteers` query returns only deployments involving the observer, their phase, deadline and IDs. `IntelNetworkQuiet` takes a target tag and a boolean. `intel_visibility` includes nullable foreign supply details under the same semantic gates used by the map.

Army HQ actions are `ArmyHqDeploy` (scope, id, template, province), `ArmyHqWithdraw`, `ArmyHqProximity` and `ArmyHqRoot`. Scope/id identify the existing army-ability scope. The ability query and activation path also expose deploy, withdraw, proximity and legal-root choices with domain preflight checks. These are real commands and remain subject to DLC, commander, template, inventory and location checks.

<a id="parallel-projects-player-v161"></a>

## Ship Designer, Intelligence and Supply Entry Points (v161)

Both the production and naval panels provide an entry to the ship designer. You can select an unlocked hull, modules / legacy upgrades, a historical or custom parent model, and applicable MIO, then review the stats, resources, IC and actual naval experience cost before saving. A derivation keeps the existing modules and team snapshot; changing the team explicitly recalculates the cost. See [ship designer interface](navy.md#naval-designer-gui-20261008) for the rules and combinations.

The intelligence panel provides candidate recruitment, empty-slot recruitment, operative details / retirement, operation details / preparation / cancellation, and a separate mission menu. Operation details show the frozen phases, equipment requirements / holding amounts, civilian labour hours and the current allocation; the execution timer advances only after resources are fully paid. Cancelling or retiring releases the equipment actually held, and completed civilian labour hours are not refunded. Each execution attempt consumes supplies and returns equipment marked `return_on_complete`. Operations already present in old saves are treated as paid. See operative missions for details.

JSON follows the same `command_id`, `player_revision`, rejection-atomicity and cross-save idempotent receipt rules. The operative `slot` and candidate `candidate` use the domestic query results. Operations and missions use stable original IDs, targets use country tags, and `state` uses the public state ID from the game data. Replace the numbers below with current query results:

```json
{"kind":"operative_hire","candidate":1}
{"kind":"operative_recruit","slot":0}
{"kind":"operative_retire","slot":0}
{"kind":"intel_operation_prepare","operation":"operation_infiltrate_civilian","target":"POL","operatives":[0]}
{"kind":"intel_operation_cancel","operation":"operation_infiltrate_civilian","target":"POL"}
{"kind":"operative_mission_assign","slot":0,"mission":"counter_intelligence"}
{"kind":"operative_mission_assign","slot":0,"mission":"control_trade","target":"POL","state":86}
{"kind":"operative_mission_recall","slot":0}
{"kind":"agency_cancel_creation"}
{"kind":"agency_cancel_upgrade"}
```

Mission IDs are `counter_intelligence`, `control_trade`, `diplomatic_pressure` and `boost_ideology`. For foreign missions, if `state` is omitted, the first available region controlled by the target is selected. To change a mission, recall it first; boosting an ideology also requires effective network coverage. New queries: `operative_candidates`, `operatives`, `intel_operations`, `intel_visibility`, `operative_missions` and `operative_mission_choices`. They support search, paging and `available_only`, and operation / intel / mission choices can be filtered by country query ID with `target`. Enemy quantities keep their unknown / range / exact values and do not reveal hidden true values. The `research` field of `intel_visibility` returns, for the four categories (civilian / land / naval / air), the number of researched items, the researched IDs and the IDs currently being researched. Fields that have not reached their respective thresholds are `null`; known-empty lists are `[]`, and no progress is output. Original-game special hidden technologies are not listed in the four trees, and if any other unknown technology folder is present, the whole `research` field is `null`.

The supply query `logistics_buildings` shows the built ports / hubs controlled by the domestic country and their operational levels, plus dynamically added levels. `unit_fuel` shows domestic land and naval buffers, national distribution, transfers in and out between units, returns, consumption, losses and hours. The JSON quantity suffix `_micro` means millionths of a fuel unit; distribution must not be recorded again as consumption. Railways, ports and hubs still use the existing construction commands, and hub motorization uses `supply_hub_motorization`. Validation results for this batch are collected in [current status](current-status.md).

<a id="army-abilities-player"></a>

## General Active Abilities (in development, v160)

The "Active abilities" button in the army overview opens a separate menu. It lets you select a real domestic army or army group, and shows the real generals, battalion count, command point cost, duration / remaining hours, effect strength and rejection reasons, before launching `glider_planes` or `faster_naval_invasion_planning`. The request is sent directly as a formal command; while waiting for the publication receipt, the ability cannot be launched again. Navigation and closing remain available, and closing keeps the pending receipt. The menu covers the underlying army buttons, and no confirmation step is added.

The CLI uses `abilities` and `ability army|group COMMAND_ID ABILITY`. The JSON query `army_abilities` provides stock rows (owner, hour, command_power_cp), scope rows (scope, id, name, commander, battalions) and ability rows (scope / scope_id, id, cost_cp, duration_hours, active_hours_left, cooldown_hours_left, strength_per_mille, blocked, unsupported_modifiers). All `*_cp` values are whole-number percentages of command points. The operation is `{"kind":"army_ability_activate","scope":"army","id":1,"ability":"glider_planes"}`, and follows the revision, atomic preflight and persistent idempotent receipt rules.

Unlocking a trait does not mean the ability is in effect. Abilities that do not yet have a complete consumer can show their blocking reasons but cannot be launched. For actual costs, scopes, expiry, saving and the explicit derivations see the active ability rules. This batch's 23 new core / JSON / CLI / GUI fixtures are all **NOT_RUN**; the production checks are handled at the root, and unified behaviour acceptance and desktop layout verification are still pending.

<a id="intel-network-player-v160"></a>

## Intelligence Networks and Targeted Operation Permits (v160, pending unified validation)

First use `intel anchors TAG` to query the selectable anchors in the target country and the domestic networks that already exist. `state` uses the public state ID from the game data, and `SLOTS` is the domestic operative slots from the query result, separated by commas when there are several. Replace the target and numbers with current query results.

```text
intel anchors TAG
intel network TAG STATE_ID 0,1
intel recall TAG
intel show
```

Dispatch must explicitly select an eligible state that the target still controls: either the state's actually controlled provinces reach the original 15-victory-point threshold, or an existing local network reaches the original strength threshold of 101. The latter threshold is above the current strength cap, so old whole-country strength does not open new anchors. The command checks the intelligence agency, the operatives' ready / busy / captured status, and duplicate slots; the old dispatch syntax without a state cannot create coverage. After dispatch, the network grows daily; recalling releases the actually deployed operatives, and remaining per-state networks decay according to the rules. `intel show` displays the actual state networks and the tokens bound to the target; legacy records whose network is not located or whose tokens are not bound are marked separately as archived.

JSON follows the existing `player.command` `command_id`, the latest `player_revision` and `action`. The new actions are:

```json
{"kind":"intel_network_assign","target":"TAG","state":123,"operatives":[0,1]}
{"kind":"intel_network_recall","target":"TAG"}
```

`target` is the target country tag, `state` is the public state ID, and `operatives` is an array of domestic operative slots; example numbers must be taken from the current query. Both preflight and actual execution re-check the domain eligibility. A successful receipt means the dispatch / recall command was executed; network strength must still wait for the daily settlement. A GUI click only shows that the command was submitted, and the actual published state is then read. The existing receipt-resend and rejection-atomicity rules apply.

`player.query` adds two topics, `intel_networks` and `intel_tokens`, which support paging and search. Network rows include `target`, `strength`, `coverage`, `legacy_unlocated` and `legacy_tokens_unbound`. `anchors` includes the public state `state`, `name`, `eligible`, the actual local `strength`, and the domestic `operative_slots`; `states` includes the public state `state`, `name`, `strength` and `target_controlled`. `coverage` is 0 to 1, and network strength uses a percentage scale. Only anchors with `eligible=true` can be used for dispatch; residual network nodes may be for viewing only. Token rows include the target `target`, the original `id`, `name`, an optional `category`, `intel_gain`, and the not-yet-applied `targeted_modifiers` metadata, and publish only the bilateral tokens that this player actually holds. Neither topic exposes other countries' operative slots or private networks.

When an old save has no target binding, archived tokens do not grant operation permits; the interface explicitly states that the binding is unknown, and their zero contribution must not be taken as proof that no token exists. Preparing or completing an operation only checks, consumes and grants tokens for the same actual target; a same-named token for a different target grants no permit. For the original data, the propagation approximations and the unfinished combinations see geographic networks and operation permits, and for GUI operations see the [network panel](gui.md#intel-network-gui-v160). This batch adds **23 NOT_RUN** fixtures in total, 2 of which cover JSON creation / recall, public state IDs and private projection. As requested, they are deferred to the final unified test; they have not been executed or compiled, and desktop acceptance has not been completed.

<a id="航空侦察开发中v155"></a>

## Air Reconnaissance (in development, v155)

The air force fleet selection menu adds reconnaissance aircraft deployment; the mission menu adds reconnaissance and naval patrol; reconnaissance aircraft training is forbidden. Legacy named naval aircraft also unlock patrol, as declared by the original mission rules. Actual sorties continue to check the airfield, physical model, range, resource reservation and fuel. The intelligence panel adds an air reconnaissance page. It does not require an intelligence agency, and it shows, by page, the four categories of reconnaissance intelligence on enemy countries and the still-valid province / fleet / ship detection counts. What is displayed is the contribution of this source, not the total intelligence from all sources.

In JSON, `air_deploy.wing_type` supports `scout`, and `air_mission.mission` supports `recon` / `naval_patrol`; the `air` reserve rows gain `scout`. The `air_recon` query returns `target`, `civilian`, `army`, `navy`, `air`, the actual `observed_provinces` / `observed_fleets` IDs, and `observed_ships` (ship, zone, fleet, observed_hour, quality; fleet is the identity at the time of observation, and null for independently sailing ships). It publishes only the per-ship records that remain valid for the player. The native GUI's automatic query also includes this source. The CLI supports `scout` equipment / deployment and the `recon` / `naval_patrol` missions. For the save and rule boundaries see air reconnaissance. Unified testing and desktop acceptance have not been run.

<a id="carrier-aircraft-player"></a>

## Carrier Air Base and Deck Entry (in development, v156)

The air force fleet mission menu adds "Embark / change carrier". Each page lists the names of the four named domestic carriers, their deck aircraft count / capacity, their location province and blocking reasons. Options that pass the core's read-only preflight can be embarked directly; the interface sends `EmbarkAirWing`, and execution re-checks ownership, ship status, the physical aircraft model, deck capacity and transfer range. Anonymous aircraft and named models without carrier capability cannot embark. A fleet that is already embarked shows its current carrier and deck; "Return to land airfield" selects a valid domestic airfield on the map, and follows `RebaseAirWing`.

The player JSON adds `air_embark { wing_id, ship }`, where `ship` is a named ship ID. The `air` query adds `kind=carrier_base` rows. Fleet rows gain `carrier` and `carrier_choices`; each base object includes `ship`, `name`, `deck_capacity`, `deck_planes`, `province`, `available` and, for that wing, `embark_blocked`. For land-based wings `carrier` is null, and for carrier wings `state` is null, so that a retained old land state number is not shown as the current base. Generic base rows have no blocking evaluation for any particular fleet. The query does not modify the original world, and formal requests keep the revision, rejection-atomicity and successful-receipt rules.

The native CLI supports `air embark WING SHIP`; `air` lists the current carrier bases and the domestic carriers' deck data, and `air rebase WING STATE` returns the wing to land. Carrier aircraft check coverage and sorties from the current carrier position along the existing ordinary missions; the current sea position still uses the fixed anchors in the fleet's sea zone. This batch only connects mobile bases, physical aircraft / deck admission and the ordinary mission entry. Complete air combat inside a carrier, deck turnaround and all sea-air waves are not yet done. The entry fixtures have been written and, as arranged, are deferred to the final unified compile / test; desktop operation has not been accepted.

## Reactors, Nuclear Weapon Production and Detonation (in development, v147)

The raids "In progress" page additionally shows your own nuclear weapons awaiting detonation and their remaining hours. The "Results" page adds nuclear detonation results visible to the acting country and the country actually struck. The `raids` query adds kind=nuclear_strike (id, actor, target, weapon, launched_hour, due_hour, remaining_hours) and kind=nuclear_result (id, actor, target, weapon, hour, victim, strength_damage, aircraft_lost, war_support_lost). strength_damage is the cumulative internal strength scale of all damaged divisions, 1000 per full division; it is not a count of casualties. war_support_lost is the actual deduction, from 0 to 1. Additional building damage is queued through the existing full repair operations. Targets awaiting detonation are not published to the attacked side; only landed results are published, to the identity actually attacked. The comparison with the original rules and desktop acceptance have not been run.

The construction panel adds standard / heavy-water / commercial reactors; icons are read from the original data through Snapshot. The JSON construction operations support `nuclear_reactor`, `nuclear_reactor_heavy_water` and `commercial_nuclear_reactor`, and the available_levels in the existing state query use the same technology, DLC, capacity and queue checks.

The raids panel shows the current production progress and daily growth of atomic / hydrogen bombs. The stock rows of the `raids` query add `nuclear_progress` (two decimals, 0 to 1), `nuclear_daily_rate` (daily counts for the two classes) and `reactors` (controlled state ID, building, levels, damaged, damage_fraction). The query publishes only the reactors currently controlled by the player and the player's own production; the GUI does not read internal World fields. Stock excludes nuclear weapons reserved for raids, and cancelling an operation returns them through the existing reservation ledger. The development build has passed; button operation, layout and behaviour tests are run together as requested.

The v152 air wing view and the `air` JSON query add `experience`, `experience_level`, `training_max`, `training_fuel_estimate`, `training_fuel_used` and `training_settled_day`, and, for non-transport missions, `mission_fuel_estimate`, `mission_fuel_used`, `flight_settled_day`, `flight_settled_mission` and `fuel_shortfall`. The training fields correspond only to the most recent training record, and the mission fuel consumption to the most recent sortie record. The date may not be the day of the query; the fuel-shortage flag reads only the current day's record. The GUI shows experience, level, mission fuel use and the fuel-shortage efficiency penalty; the new data is published by the core query. Training may omit the target airspace. Switching missions after the day's settlement takes effect the next day. For the daily settlement convention, the original coefficients and the explicit derivations see air training. The necessary build has passed; unified testing and desktop acceptance are not yet done.

The v153 wing menu filters missions by the models the actual type allows, and does not hide missions merely because no airspace has been selected yet. A mixed batch in the current wing only needs one batch that can actually execute, and each batch is still checked individually when the sortie is actually flown. Old anonymous wings follow the existing aircraft-type rules. Naval and air training fills in, along with port / naval strike entries. `air` JSON and the GUI add `completion_day` and `completed_sorties`; JSON also has `allowed_missions`. Completed sorties are the largest participation share for the day, not the cumulative flight count, and the most recent completion day may not be the day of the query. Includes save-time duplicate protection and the explicit daily-settlement derivation; see mission completion experience. Unified testing and desktop acceptance have not been done.

## Special Projects and Scientists (in development, v151)

The facility page of the research panel provides breakthrough points, the facility list, scientist selection / withdrawal / recruitment, and project selection / start / pause. The construction panel adds army, air, naval and nuclear facilities; naval facilities require a coastline, and facilities in the same state share one cap.

The JSON query `special_projects` returns breakthrough points, the facilities actually controlled by the domestic country, the current progress, and the blocking reason for each project. `scientists` returns the scientist code, name, specialization level, traits, injuries and facility. The operations are `special_project_start { facility, project }`, `special_project_cancel { facility }`, `scientist_assign { facility, scientist }` and `scientist_recruit { specialization }`. `facility` is a province number, and `scientist` is a character code or null. They follow the revision, preflight and persistent receipt rules. Facility construction uses `construction_build`; building can be one of four `*_facility` values and must specify a province.

Only the compile check has been completed so far. As requested, operations, save-and-resend, and desktop interaction tests will be run together after all functions are connected.

The facility page of the research panel adds "Faction scientist assistance", which can be opened even when the domestic country has no facilities. The list shows the projects that allies are researching, the slots, the domestic scientists available for dispatch, and those already dispatched; dispatch and recall are provided. For domestic facilities, the panel shows the effective number of assisting scientists and their speed contribution. The JSON operation `scientist_support { scientist, facility }` uses the scientist's character code and the ally's facility province; facility=null recalls. The command re-checks ownership, busy / injury status, specialization, faction and free slots. The `special_projects` query adds support_target (host, project, specialization, filled / limit, and candidates with stable character codes), along with the supporting and support_sharing rows; facility rows add supporters / support_speed. `scientists` adds support_facility. The query projection is generated by the core, and the GUI does not read World. Layout, command resend and desktop evidence await unified testing.

The v151 research facility page adds an "Equipment bonuses" list, which can be viewed even without facilities. It shows the name / project, equipment scope, stats, and whether the bonus takes effect immediately or only on new models. The `special_projects` JSON query appends equipment_bonus rows, containing id, name, prefix, project, equipment, instant and stats. The tank and aircraft design previews show existing MIO and the bonuses that apply at creation; tank resources show per-unit values rounded up, while actual production is computed from full-line decimal requests. Operation and layout have not yet been accepted on desktop; for the rules and remaining combinations see equipment bonuses.

## Raids (in development, v149)

The original raid button on the right side of the map opens the New / In progress / Results pages. Create the raid by choosing, in order, the type, a visible target (from the list or the map), the unit and its starting point, and then the risk. The In progress page shows preparation days, hours in transit, the probabilities of success / conditional major victory / disaster, and blocking reasons; a raid that has not yet departed can be launched or cancelled. The interface reads the core's semantic projection, the command is re-preflighted, and the execution result is shown through the published state afterwards. No desktop acceptance has been done yet.

Unit and in-progress rows show the distance in kilometres, effective speed, estimated hours and limited range. The wing starting point is the actual airfield province, and allied airfields allowed for the type are also supported. When launched, range is re-checked against the current physical batch, so the attributes of another aircraft type cannot be borrowed. `raid_candidates` appends an optional travel; the active rows of `raids` append launched_hour, arrival_hour and travel (distance_km, range_km, speed_kmh, hours), and result rows append hour. Legacy in-transit records have no frozen evaluation, so travel is null; a preview may also be unavailable while reserved transport aircraft have not been fully assembled. The GUI results show the exact hour; interface, save and receipt tests are postponed to the unified test schedule.

The JSON `raids` query returns the nuclear weapon stock, the allocated command points, the visible types, the player's own raids and their results. `raid_targets` requires `raid_type` and returns the `province` of each visible target. `raid_candidates` additionally requires the target province `target` and returns `unit_kind`, `unit`, name, `source` and `blocked`, and can be filtered with `available_only`; both use paging. The operations are `raid_create { raid_type, target, source, unit_kind, unit, risk }` (the unit kind is currently division / wing, and risk is 0 / 1 / 2), `raid_launch { id }` and `raid_cancel { id }`. Preflight, revision and receipt rules are the same as for the existing player operations.

Candidate and active rows in v149 gain an optional `route { mode, provinces, current_province, leg, remaining_km, blocked }`, where leg is the current segment counted from zero. The return trip in v158 also uses this projection, with mode land / sea / air; legacy in-transit records may still be null. When a strait or border is blocked, movement pauses and arrival_hour is temporarily empty; once it reopens, the ETA is re-estimated from the current hour and the remaining distance. A route preview that is not frozen may be shown during preparation, and launch still re-runs preflight. Transport ships are reserved from the existing national ship pool, and cancelling releases the occupancy; losses at sea are handled according to the actual reserved quantity. For the carrier starting point and the actual return trip see [raids from named ships](#ship-origin-raids); the complete original rules and desktop acceptance still need to be compared.

Facility damage is returned by the facility rows of `special_projects` as `damage` (0 to 1). The research page shows the reason for any pause, and repairs are scheduled from the construction page or through `construction_repairs`. Raids and facility damage are both still in development; for the remaining scope see [current status](current-status.md).

For the current version and validation scope see [current status](current-status.md). Each chapter explains the rules, operations and explicit limitations. The format version indicates the migration starting point; historical test results are not treated as current acceptance.

- [Native CLI player interface and GUI observation](#player-semantic-cli)
- [Player JSON: army organization and war targets](#player-army-diplomacy)
- [Player JSON: construction, trade, diplomacy and naval / air operations](#player-operations)
- [Player JSON: recruitment, training and organization](#player-recruitment-templates)
- [Text CLI (line shell over player JSON)](#cli-windows)

The v140 worktree connects automatic ship naming for `navy_build`: when `name` is omitted or left empty, the actual construction path selects an available name group and reserves a number, and the design rows of the navy query provide a read-only `next_ship_name`. A same-command_id resend after saving reuses the original successful receipt and does not reserve another name. Later routine test records are in [current status](current-status.md); this run was not repeated. Explicit names keep the original operation; for the rules and the remaining original-game comparison see [automatic ship names](navy.md#naval-name-groups-20261007).

v140 also connects `fleet_repair_policy { fleet_id, priority, split }`, where priority is 0 for no automatic return to port, 1 low, 2 medium, 3 high, and it can only be set on the domestic named fleets. The `navy` query adds policy rows and `repair_return` rows, containing the original fleet, route position / destination, millimetres already travelled on the leg, and hours waiting at port. The ship row `repair_supplier` indicates the repair-supplying country of the current physical port; actual assignment still depends on `repair_dockyards` and repair status. There is no supply port while in transit. Commands follow the core preflight, revision and persistent-receipt resend rules. Later routine historical test records for the new JSON permission / read-only query / save-and-resend cases are in [current status](current-status.md); this run was not repeated. For the rules and approximations see return-to-port voyage.

<a id="player-recruitment-templates"></a>

## Player JSON: Recruitment, Training and Organization

The v140 worktree connects the existing core recruitment, organization, allocation and conversion rules. This section's code and 7 regression fixtures have later routine test records for v140 to v141, see [current status](current-status.md). This run was not repeated, and it is not an acceptance conclusion for the current v143 or for full player operations. No new GUI was added, and the AI's troop-selection strategy was not changed.

The `templates` query topic lists the domestic organizations, the counts for the 32 supported line battalions, the 13 supported support options, the full battalion slots, priorities, foreign equipment licenses, equipment policies, manpower and training days. An existing layout has `layout_source` set to `saved`; temporary edits to a legacy count-based organization are arranged as `aggregate_preview`, and the query does not write positions back. When no arrangement is possible, the value is `unavailable`, the count is kept, and `layout_error` is given. `template_units` provides, for each type, the data availability, group, technology eligibility, and manpower / training / equipment requirements. `recruitment` provides the remaining queue capacity, the available colonial organizations and their manpower shares, and the controlled deployment states. `template_models` provides named army equipment IDs, categories, stock / captured counts, and the domestic template indices that can be used. Foreign models are shown only when they are known from domestic stock, units, training or current policy, and follow the core archetype and foreign equipment license rules. The remaining original-game unit-specific units still need to be completed by the core rules.

`training` forms a continuous queue by template index, priority, deployment state and colonial manpower source. It returns the starting `index`, the full `count`, `expected_day`, the stable `template_id`, and per-division progress. Training progress may differ, but sources cannot be mixed. Indices change with cancellation or deployment, so each operation must use the latest query and `player_revision`; training operations also check the query date and template ID.

| Action `kind` | Parameters and rules |
| --- | --- |
| `recruit` | `template` is the local index in the source country, `expected_template_id` is the stable source ID, and `count` is 1 to 100. If `subject` is omitted, the domestic organization is used; specifying a subject tag follows that subject's colonial manpower rules. The whole request must fit in the queue; over-capacity requests are explicitly rejected |
| `training_priority` | `index`, `count`, `expected_day`, `expected_template_id`, `priority` (0 / 1 / 2); the selected items must belong to the same organization and manpower source |
| `training_location` | The same selection parameters, plus the public state ID `state`; the state must be controlled by the domestic country |
| `training_resize` | The same selection parameters, plus `increase`; must select the start of a continuous queue and its full count. Each call adds or removes one division, keeps at least one division, and is bounded by the special-forces cap and the total queue capacity |
| `training_cancel` | `index`, `expected_day`, `expected_template_id`; returns the already issued named equipment and the personal / colonial manpower. If refund capacity is insufficient, the whole request is rejected |
| `template_create` | `draft`: `name`, `battalions` (each `column` / `row` is 0 to 4, and `unit` is the original unit name), optional `support`, `priority`, `foreign_equipment`; replaces the complete layout, with at most five support options |
| `template_copy` | `index`, `expected_template_id`, `name`; fully copies the layout, support, policy and equipment-model priority order, and uses a new ID |
| `template_update` | `index`, `expected_template_id`, full `draft`; keeps the stable ID and follows the core settlement for experience, technology, specialization, and active divisions / training equipment |
| `template_delete` | `index`, `expected_template_id`; rejected while still used by divisions, training or an actual garrison. After a swap-delete, the wrong ID at the old index is rejected |
| `template_equipment` | `index`, `expected_template_id`, army `equipment` category, named model `order` / `blocked`, `automatic` / `strict`; verified with the existing full-issue validation |
| `template_equipment_design` | `index`, `expected_template_id`, army `equipment` category, a single preferred model `design` (0 clears), `automatic` / `strict`; verified with `set_equipment_policy_mode` |
| `template_garrison` | `index`, `expected_template_id`; the existing mixed-armour restriction is kept |
| `divisions_convert` | Distinct `divisions` IDs that are alive and not at sea, the target `template` index, and `expected_template_id`; all are rejected if equipment or manpower is insufficient |

The core rejection paths also check the recruitment count, the special-forces cap and the new organization ID first, before creating a colonial copy or switching to manual recruitment. Training increase/decrease and the CLI likewise include colonial-source grouping. Cancelling training first checks both sides' manpower and the full equipment refund capacity, to avoid losses from refund overflow. These changes reuse the existing save fields and the v137 successful-receipt mechanism, and add no separate save state. Tests cover the actual core commands, unchanged state after full rejection, public state IDs, copy and swap-delete, technology and XP, insufficient conversion, colonial refund overflow, save-and-load and resend with the current writer; real-data fixtures additionally cover the original layouts, named-model policies, actual daily training and refunds. The execution results still await the final unified TEST and must not be recorded as passed.

<a id="player-semantic-cli"></a>

## Native CLI Player Interface and GUI Observation

The first version is implemented. An AI can issue orders directly with player queries and game IDs, and GUI mode displays the same simulation result in sync. Pure CLI mode creates no window, renderer or GPU. Both share the eligibility checks in `src/player.rs` and the `SimRunner` execution queue. For the current save version see [current status](current-status.md); the first-version historical acceptance below used v110.

```text
Agent with terminal execution tools → aoww player / JSON stdio → SimRunner → World
Native terminal controller → JSON stdio → the same set of player.* methods → GUI displays result
```

On 2026-10-05, following the user's instruction, this project's MCP service and its dedicated dependencies were removed. The CLI, player JSON and native GUI forwarder remain available. The CLI uses JSON for stable parsing, not for simulating mouse clicks. No model sign-in, vendor API calls or public network ports were added.

<a id="player-semantic-cli-直接啟動-cli"></a>

### Launching the CLI Directly

```bash
cargo build --release
./target/release/aoww player --game "$PWD/game-data" \
  --country GER --war dynamic --threads 8 --lang simp_chinese
```

Stdin takes one JSON request per line, and stdout returns one reply per line; loading and diagnostics are written to stderr. The process stays paused while waiting for commands, and ends on EOF or `app.quit`. Each CLI request must include `id`, `method` and `params`; `id` is the reply-matching number, and `command_id` is the action de-duplication ID.

All DLC content is part of the base data and every DLC name is enabled; there is no per-DLC switch. `aoww dlcs` lists the built-in names; the in-game text `dlcs` lists the names enabled for the current game. The current save checks the fingerprint of the resolved data and its enabled names. If the rule content is incompatible, loading is rejected; if only the appearance differs, a warning is shown. For the full merge and eligibility rules see [DLC names](data.md#dlc-loading-合并规则与边界).

Send first:

```json
{"id":1,"method":"player.observe","params":{}}
```

A reply contains `protocol:1`, the same `id`, `ok` and `result`; a failure carries `error` instead. Read `result.player_revision` and use that value to submit actions. In the lines below, `N` stands for the number just obtained; replace it with the actual number in the JSON:

```text
{"id":2,"method":"player.query","params":{"topic":"research","search":"support_weapons","available_only":true,"limit":10}}
{"id":3,"method":"player.command","params":{"command_id":"research-001","player_revision":N,"action":{"kind":"research_start","slot":0,"technology":"support_weapons"}}}
```

Query replies are `{query, observation}`; action and save replies are `{receipt, observation}`. Use the version from the most recent observation to make the next decision. After a rejected action, query again and issue the command with a new command_id; an exact resend of the same action keeps the original ID and all original parameters.

The new army and diplomacy queries and the 13 commands are described in [interface and validation scope](player.md#player-army-diplomacy).

<a id="player-semantic-cli-玩家查詢"></a>

### Player Queries

| Method / topic | Returned scope |
| --- | --- |
| `player.observe` | Domestic date, alive status, political points, manpower, research slots, current national focus, a summary of military-industrial assignments, and the earliest delivered events. Political points are expressed in hundredths. |
| `player.query` / `research` | Stable ID, name, folder, eligibility, rejection reasons and research-day preview for loaded technologies. The preview does not spend research bonuses. |
| `focus` | ID, name, completion status, days, start eligibility and three-valued conditions for the domestic national focus tree. |
| `production` | line_id, equipment category, factory count, efficiency, and named model ID / name for each domestic production line. |
| `events` | The earliest delivered player events and the options currently available; future or not-yet-delivered events are not included. |

The `player` query also returns `command_power_hundredths`, `population` (population of owned states), `party_popularity` (support for the four ideologies), `preferred_tactic`, `faction_influence` (score / ratio / rank), grantable `medals`, and lent `air_volunteers`.

Queries accept `search`, `offset`, `limit` and `available_only`. The default is 40 records, with a maximum of 100; `next_offset` indicates the next page. `available_only` applies to technologies and national focuses. Research queries cover all technology data loaded by the engine, so they may be broader than the technology tabs currently connected in the GUI. Unknown eligibility is not allowed through; while a national focus is in progress, it must be explicitly cancelled before another can be started.

Queries do not return national flags, all countries' armies, pending events, World snapshots or checksums, and no arbitrary scripts or player country-switch commands are provided. The GUI's `world.snapshot` is still a development-acceptance diagnostic and is not part of the player semantic interface.

<a id="player-semantic-cli-第一版动作"></a>

### First-Version Actions

| `kind` | Fields |
| --- | --- |
| `research_start` | `slot` (starting from 0), `technology` |
| `research_cancel` | `slot` |
| `focus_start` | `focus` |
| `focus_cancel` | None |
| `production_set` | `line_id`, `factories` (final factory count) |
| `production_add` | `equipment` (engine equipment category ID), `factories` |
| `production_remove` | `line_id` |
| `event_choose` | `event` (delivered event ID), `option` (option number returned by the query) |
| `advance` | `days` (1 to 7) |
| `preferred_tactic_set` | `tactic` (tactic ID; costs command points, see [land](land.md)) |
| `army_leader_recruit` | None (recruits an army commander for political points) |
| `army_leader_promote` | `character` (character number of the army commander, promoted to field marshal) |
| `navy_leader_recruit` | None (recruits a naval leader for political points) |
| `medal_award` | `division`, `medal` (`medals[].index` from the `player` query; costs command points) |
| `subject_annex` | `subject` (country tag of a subject whose autonomy has reached zero) |
| `factory_convert` | `state`, `to_military` (true: civilian to military), `count` |
| `air_volunteers_send` | `target` (country tag of the borrowing country), `wing` (see [air volunteers](air.md#air-volunteers)) |
| `air_volunteers_recall` | `wing` |

The engine re-checks the player, version, eligibility, events and resources when the action runs from the queue. The research slots must be empty, and a duplicate technology cannot occupy more than one slot. Factory assignments that are new or increased are rejected as a whole if they exceed capacity. Existing legacy saves that are over capacity can reduce assignments gradually; they are not rewritten automatically on load. Ongoing research and national focuses must be cancelled before they can be replaced. The normal Command handler executes accepted actions; `advance` runs the normal `step_day`, stops when an event is awaiting a choice, and cannot skip automatically.

A successful receipt contains `accepted:true`, action, command_id, player_revision, day, advanced and blocked_on_event. It means the action passed the checks and was executed, which differs from a GUI click that only confirms the input was completed.

`player_revision` tracks only simulation changes, save loads, and ordinary GUI / CLI modification commands; queries, barriers, rendering and hint animations do not update it. If an ordinary GUI modification is queued before a player command, the original observation becomes stale and the command is rejected. This is a state check, not a time window that permits reuse of stale data.

The native action keeps the `command_id`, full request, original receipt and submitted revision of the most recent 2,000 successful commands, with no overall per-game command limit. In v211, the earliest successful receipts are evicted by submitted revision, and `replay_floor` is stored. Within the window, an exact resend (including after a save and restart) returns the original receipt without executing or increasing the revision; the same ID with a different country, parameters or original revision is still rejected. A request that has expired receives an expired / stale error for its old revision and is not executed again. A client that encounters an expired receipt should first query the current state, and must not automatically resend an unknown result with a new revision. Each new intent should use a new unique ID; evicted IDs no longer have a permanent duplicate-check guarantee.

Failures are cached only in a bounded cache for the current process (at most 2,000 entries), which does not use successful-receipt capacity and does not change the game or save; a large number of rejections does not prevent later legal actions. `production_add` / `production_set` return the core's actual rejection reasons, including: missiles requiring a dedicated design, unresearched models, unavailable native designs, and exhausted IDs. Rejections do not increase the revision or leave a successful receipt.

Like JSON `advance`, the text CLI's `step N` is a multi-day transaction in which a failure on any day means nothing is committed; the GUI uses the core's day-by-day transaction entry point.

<a id="player-semantic-cli-存檔"></a>

### Saving

The CLI's `player.save` / `player.load` accept `{player_revision, path}`; the path is managed by the caller. A load first validates the entire save and the selected country, then sets the same country back to a human player with manual national focus. A corrupt or stale load does not replace the current world. These two native file methods do not use command_id; the caller should wait for the reply.

<a id="player-semantic-cli-驗收及剩餘範圍"></a>

### Acceptance and Remaining Scope

The current player JSON covers research, national focus, production, events and time; army organization, movement and the front; war targets; and peace and naval engineering. v137 adds army groups, battle plans and save-time de-duplication of successful commands. v138 adds the construction, trade and bilateral requests below, along with the existing naval and air mission operations. The complete interfaces for recruitment, all diplomacy, and naval aviation are still to be finished. Full external-agent campaigns and acceptance of each desktop model are still pending. The visible terminal controller uses a private socket and must not be taken to mean that all game semantics are complete.

<a id="player-army-diplomacy"></a>

## Player JSON: Army Organization and War Targets

Baseline `845b8ff76856aec48d2103e9fdfec1b6e11878c5`. This slice shares the CLI / GUI `player.*` interface, the `Runtime` version and the resend protection, and the existing `Command` execution path. This interface adds no World state. The original acceptance was v116, and after the target-resolution integration it shares v117. This page describes the interface scope; validation results are reported separately in exact-source reports.

<a id="player-army-diplomacy-查詢"></a>

### Queries

`player.query` adds the following topics, using limit 1–100, offset and search. Queries return `player_revision`; commands must carry the latest value. Division, army and general IDs are taken from queries and are not guessed by the caller.

| topic | Returns and limits |
|---|---|
| `divisions` | IDs, provinces, armies, template indices, strength, organization, player orders and sea status of the domestic living divisions; `available_only` excludes divisions at sea. Search matches division IDs. |
| `armies` | Domestic army IDs and names, division lists, commander, command limit loaded from the original defines, and exercise status. Search matches IDs or names. |
| `commanders` | Domestic characters who have been recruited and have the army-leader role, with their command limits and current army / army group posts; this is not all character data. |
| `owned_provinces` | Land province IDs controlled by the domestic country, plus adjacent domestic land provinces `adjacent_owned`, which provide movement targets for the player's forces; this is not full map intelligence. |
| `diplomacy` | Wars, alliances, truces, non-aggression expiry, the domestic war goals / justification expiry, and `can_justify` / `can_declare_war` for each living country. `available_only` restricts results to targets for which at least one action is currently possible. |

`armies`, `commanders` and `owned_provinces` are rosters that the player may inspect, and they have no single-action available gate, so `available_only` does not narrow them. The general `player.observe` stays concise; division data is obtained through paged queries. Queries do not return foreign forces, war goals, AI weights, internal flags or the world checksum.

<a id="player-army-diplomacy-動作"></a>

### Actions

Each table row is a `player.command.params.action`; the outer object still needs `command_id` and `player_revision`. Unknown fields or kinds are rejected.

| kind | Fields | Meaning |
|---|---|---|
| `army_create` | `name`, `divisions` | Creates an army and assigns the selected divisions; if any division is invalid, no empty army is created. |
| `army_rename` | `army_id`, `name` | Renames a domestic army; 1–128 printable characters. |
| `army_delete` | `army_id` | Disbands a domestic army and clears its group references; the divisions return to existing automatic command. |
| `army_assign` | `army_id`, `divisions` | Moves divisions from their original army into the specified army; uses the backend command limit. |
| `army_unassign` | `divisions` | Removes grouped divisions from their army and keeps them under player control. |
| `army_general` | `army_id`, `general` | Assigns a domestic general; `null` removes the assignment. Follows the one-person-one-post rule and the command limit. |
| `army_exercise` | `army_id`, `exercising` | Starts or stops an exercise; follows the backend's mutual exclusion with operational plans. |
| `divisions_move` | `divisions`, `target` | Issues a land movement order and verifies that each division can reach the target through currently legal passage or contested territory. This is not a sea transport or landing order. |
| `divisions_front` | `divisions`, `enemy` | Existing automatic front order against a current enemy country; if there is no shared border, the backend keeps the divisions waiting in place. |
| `divisions_release` | `divisions` | Returns the selected divisions to automatic command. |
| `diplomacy_justify` | `target` | Follows the eligibility, political points, days and tension rules of `diplo_status` and `player_justify`. |
| `diplomacy_cancel_justification` | None | Cancels the domestic justification in progress; the existing backend does not refund it. |
| `diplomacy_declare_war` | `target` | Follows the domestic valid war-goal and treaty gates; consumes the target and declares war. |

The division list must contain 1–1000 distinct living domestic divisions; if the selection includes a non-existent, foreign, dead or at-sea division, the whole batch is rejected. Starting an exercise, or deleting an army that contains divisions at sea, is also rejected. Movement cannot be used to query enemy strength; the path gate depends only on geography and domestic passage rights. Success means the command was applied; it does not mean the forces have arrived or the operation has ended.

Resending with the same `command_id` returns the original receipt; the same ID with changed parameters is rejected. Loading selects the successful command records saved in that save, clears the program cache of the other timeline, and increments the current revision so that observations taken before the load become invalid. A save made before a command was executed does not fabricate its receipt; a v137 save made after a command was executed can return the receipt across program runs. Other new commands use a new ID and the latest revision. A rejection does not increase the revision and does not first remove old armies, fronts or plans.

```json
{"id":1,"method":"player.query","params":{"topic":"divisions","available_only":true,"limit":20}}
{"id":2,"method":"player.command","params":{"command_id":"army-1","player_revision":0,"action":{"kind":"army_create","name":"First Army","divisions":[10,11]}}}
{"id":3,"method":"player.query","params":{"topic":"armies","search":"First Army"}}
```

The IDs and revisions above are format examples; actual values must be queried first. The native controller also accepts these topics.

<a id="player-army-diplomacy-驗證與尚未接入範圍"></a>

### Validation and Unconnected Scope

Armies, war goals, army groups and battle plans share the whole-batch rejection, ownership, revision and resend constraints. The later JSON actions for peace and the navy are described on their respective domain pages. Templates / recruitment, broader diplomacy and subject autonomy still need to be completed. Existing Command / GUI support does not equal a complete semantic interface or original-game acceptance.

v137 adds the queries `army_groups` and `battle_plans`, using the existing paging and search. Army groups return their member armies, field marshal and capacity; plans return their path, parent plan, divisions and execution status. The new actions are:

| kind | Parameters |
|---|---|
| `army_group_create` / `army_group_rename` / `army_group_delete` | `name` / `group_id,name` / `group_id` |
| `army_group_marshal` | `group_id,marshal`; null removes the field marshal |
| `army_group_assign` / `army_group_unassign` | `group_id,armies` / `army_id` |
| `battle_plan_create` | `line_kind,points,divisions,parent`; line_kind is front/fallback/offensive/spearhead/area_defense |
| `battle_plans_execute` / `battle_plan_delete` | `execute` / `plan_id` |

Front, retreat-line and area-defence lines must name the player's own living divisions that are not at sea. Offensive lines inherit the divisions of their parent plan, so `divisions` must be empty. Retreat lines and area defence require control of the land currently held, and an offensive line must find its own front or offensive parent plan. Unknown IDs, foreign armies or divisions mixed in, duplicate members, over-capacity, illegal paths and ID overflow are all rejected for the whole batch before execution. The current plan drawing uses the existing shortest land-route rule; this does not mean that all of the original game's planning algorithms have been reproduced.

<a id="player-licenses-lend-lease"></a>

## Player JSON: Production Licenses and Named Lend-Lease

v139 adds the `licenses` / `lend_lease` queries, which return only admissions, requests, imported design / active status, and contract entries / shortfalls relevant to the domestic country. A license first needs `license_access_request` (seller). The seller answers with `license_access_reply` (request, accept); then `license_request` (seller, source, optional cost_factor) is submitted, and the seller answers with `license_reply`. `source.kind` can be `base_equipment` (equipment), `equipment` (design) or `naval` (hull, optional version). After the answer, a query returns the buyer's own `local_design`, and `production_design_add` (design, factories) creates a production line. `license_cancel` (license) keeps the minimum valid days; `license_access_revoke` (buyer) withdraws admission. A third country's answer, missing admission, a changed source, an illegal fee or insufficient factories are all rejected, and successful receipts follow the existing save-deduplication mechanism.

The two actual JSON targeted checks for named licenses and named lend-lease in v139 have passed. They cover requests / answers, import and production lines, queries, rejections with no side effects, exact resend after a save reload, and cancellation using a new command number. The 10 existing player targeted checks also passed. The full results are in current status.

`lend_lease` (target, lines): each line requires `equipment` and `frequency` (once / monthly / daily); exactly one of `quantity` and `production_share_per_mille` is given; `model` is optional and is a named design ID; fuel does not accept named models. `lend_lease_cancel` (target) stops the contract, and goods already in transit still settle under the original rules. For the actual scope of named models, shortfalls and re-forwarding of sources see [lend-lease](country.md#lend-lease). These entry points add no new GUI or AI selection strategy.

<a id="player-operations"></a>
<a id="玩家-json建造贸易外交与海空操作"></a>

## Player JSON: Construction, Trade, Diplomacy and Naval / Air Operations

On 2026-10-08, supply and administrative operations were connected. They follow the `player_revision`, permission preflight, successful-receipt and save-resend rules:

| kind | Parameters and behaviour |
| --- | --- |
| `supply_hub_motorization` | `province,level`; must be a supply hub controlled by the domestic country. level is 0 / 1 / 2, and trucks are actually deducted or returned; rejected if stock is insufficient. |
| `agency_create` | No parameters; checks existing agencies and idle civilian factories. Time must still advance after construction starts. |
| `agency_upgrade` | `upgrade`; uses the original upgrade ID returned by the query, and checks agency completion, factories, conditions, level and projects under construction. |
| `cipher` | `target,action`; target is a country tag, and action is start / stop / activate; follows the cipher department, decryption progress and activation conditions. |
| `advisor_set` | `character,advisor,seat`; uses the character ID, advisor token and seat returned by the query, and follows recruitment, visibility, conditions, seat and political-point costs. |

The `supply_hubs` query returns the province / level of the hubs controlled by the domestic country. `intelligence` returns the agencies, upgrade IDs / levels / construction status, and for each foreign target the cipher operations, progress, required points, and work and activation days. `advisors` returns the advisor identity, slot, seat, cost and appointment status for domestic recruited characters. All three support search / offset / limit / available_only; the last two give available and reason, so unavailable items can still be queried. Setting the current state again does not generate a successful receipt.

The aircraft design interface now supports switching between "New design / derivation": a parent model can be chosen from the domestic non-retired modular aircraft, and after editing modules the new model ID is saved; the original model is kept. The military-industrial organization list shows only domestic teams that are available and applicable to the current payload, and can be selected by page. Derivations inherit the parent team by default, and choosing a different team is charged according to the core rules. "Reset" restores the parent model's modules and default inheritance; preview and saving use the same derivation, technology, experience and bonus rules. Rendering fixtures in both Chinese and English sizes, and the command flow, are local validation; real desktop clicks still await acceptance.

v138 extends the existing `player.query` and `player.command`, still using the same human country, the latest revision and the persistent successful receipt. State parameters use the public state IDs from the game files, and provinces and wings / fleets / named ships / models use the IDs returned by the queries. A construction batch's full quantity must fit in the queue; over-capacity is not silently truncated. Other operations first check the actual domain eligibility, and a rejection does not change the world, save a receipt or change the revision.

New queries follow search, offset and limit: `construction` returns the queue, the states that can be built in, and capacity; `trade` returns domestic imports; `air` returns stock, available bases, wings and zones; `fleets` returns domestic fleets and sea zones; `diplomacy_requests` returns pending requests involving the domestic country and their results. `aircraft_designs`, `naval_designs` and `doctrine_banks` return domestic designs and mastery reserves; aircraft are classified by the actual catalogue, not by guessing the type from names. `navy` also returns the domestic port repair policy. The queries do not provide foreign covert forces or diagnostic checksums.

| kind | Parameters and behaviour |
|---|---|
| `construction_build` | `state,province?,building,count`; a provincial building must be given a province; a state building must not be. building uses the original ID. |
| `construction_railway` | `start,target,levels`; verifies a real connectable route and the capacity along it. |
| `construction_repairs` | Adds existing repairable buildings to the queue. |
| `construction_cancel` / `construction_move` | `index` / `index,up`; index is the queue position returned by the query. |
| `trade_add` / `trade_cancel` | `seller,resource`; each adds one civilian-factory contract, following the export, route, fleet and diplomatic eligibility. |
| `trade_cancel_resource` | `resource`; resource is oil/aluminium/rubber/tungsten/steel/chromium/coal. |
| `air_deploy` | `state,wing_type,count`; wing_type is fighter/cas/strategic_bomber/transport, deducted from real reserves. |
| `air_mission` | `wing_id,mission,zone?`; mission is none/air_superiority/interception/close_air_support/strategic_bombing/logistics_strike/air_supply. |
| `air_rebase` / `air_disband` | `wing_id,state` / `wing_id`; disbanding returns the actual model stock. |
| `air_models` | `wing_id,batches`; each batch is `{model,count}`, and a null model denotes anonymous stock. |
| `fleet_create` / `fleet_transfer` | `port,ships` / `ships,fleet_id?`; named ships are checked as a whole batch; a null fleet returns them to reserve. |
| `fleet_mission` | `fleet_id,mission,zone?`; mission is hold/patrol/strike_force/convoy_escort/convoy_raiding/naval_invasion_support/training/naval_mines_planting/naval_mines_sweeping. hold corresponds to the ordinary return to the nearest port, and zone must be null or omitted; other missions specify a sea zone as usual. |
| `fleet_hold` | `fleet_id,stay`; false returns to the nearest reachable port, and true corresponds to Ctrl hold-in-place. Requires the named fleet's actual position to be known and no conflicting work; unknown position or busy is rejected atomically. `fleets.hold={stay,port,blocked}` shows the intent; port does not mean the fleet has entered port; history or internal records without a clear intent are null. See Hold. |
| `fleet_rebase` / `fleet_disband` | `fleet_id,port` / `fleet_id`; unfinished works and repair eligibility are still subject to domain limits. |
| `diplomacy_request` / `diplomacy_respond` | `target,request` / `from,request,accept`; request is military_access/non_aggression/faction_invite/faction_join/white_peace/attache/lend_lease. |
| `diplomacy_guarantee` / `diplomacy_leave_faction` / `diplomacy_call_ally` | `target,enabled` / none / `ally,enemy`; applies the actual costs and relationship conditions. |
| `aircraft_design` | A new design takes `airframe,name,modules,mio?`; a derivation takes `parent,name,modules,mio?`, and cannot also override airframe. An omitted mio inherits the parent team. |
| `naval_design` / `naval_design_obsolete` | `hull,name,source?,modules,upgrades,mio?` / `design,obsolete`; source copies an existing named design and submits a new name, with the cost paid from actual naval experience. |
| `doctrine_use_bank` | `track,amount`; amount uses ordinary mastery units; rejected if the reserve or track does not meet the conditions. |
| `navy_port_repair` | `port,priority,enabled`; priority is 0 low / 1 normal / 2 high, and the port must be controlled by the domestic country. |
| `fleet_repair_policy` | `fleet_id,priority,split`; return-to-port priority for the domestic named fleet is 0 no return / 1 low / 2 medium / 3 high, with optional split of damaged ships. |
| `navy_refit_scuttle` | `id`; explicitly scuttles a ship in refit and deletes the project, for refits that can no longer be cancelled normally at a late stage. |

The `missions` field of the aircraft design query uses the actual `air_mission` command names. `declared_missions` keeps the original catalogue declarations, which may include missions whose execution flow is not yet connected. The wing's assessment returns the rejection reason, efficiency, sortie count and coverage ratio, to help choose missions and bases.

These commands connect to the existing simulation, and the mission list is still bounded by the engine's current scope: aerial reconnaissance, sea and port attacks, carrier sorties, naval mining / minesweeping and actual training are not yet complete player operations. For v138 targeted evidence see current status; broader interfaces and a full comparison with the original game are still incomplete.

<a id="cli-windows"></a>

## Text CLI (Line Shell over Player JSON)

Open PowerShell in the `aoww` directory:

```powershell
cargo run --release --no-default-features -- cli --country GER --war none
```

The text CLI no longer has its own command set or validation. Each line is converted into the same queries and actions as the [player JSON](#player-semantic-cli) above, which are checked, executed and recorded with receipts by the same `player::Runtime`; output is single-line JSON. Since 2026-11-07 it has replaced the old per-domain text commands (`recruit 0 2`, `front all POL`, etc.). Old command syntax that still appears in the domain documents is historical only; the action kinds and query topics listed by `help` are authoritative.

| Input | Action |
| --- | --- |
| `observe` (or `status`) | Same as `player.observe`. |
| `query TOPIC [field=value]...` | Same as `player.query`, e.g. `query research search=artillery available_only=true limit=10`. |
| `KIND [field=value]...` | One action, e.g. `research_start slot=0 technology=interwar_artillery`; `-` in KIND is treated as `_`. |
| `{"kind":...}` | A JSON object for the same action. |
| `step [DAYS]` | Advances the date as one transaction; stops when a pending event awaits an answer or a new domestic peace negotiation starts. |
| `auto-events on|off` | `step` automatically picks the first available option for each event. |
| `player TAG`, `save FILE`, `load FILE`, `help`, `quit` | Switch country, save / load, list all action kinds and query topics, quit. |

With `--record FILE.aowwrpl`, the actions, `step`, `player` and `load` of a session are written to a new recording that `aoww replay` checks digest by digest; see [command-stream recording and replay](replay.md).

When a value parses as JSON it is read as JSON (numbers, `true`, `null`, `[1,2]`, objects); otherwise it is treated as text. Field names and types are in the action tables of this document. Actions that need an ID (for example `expected_template_id` for `recruit`, or `divisions` for `army_create`) should first obtain it with `query`. The CLI generates `command_id` automatically and uses the current `player_revision`.

```text
auto-events on
focus_start focus=GER_prioritize_economic_growth
research_start slot=0 technology=interwar_artillery
production_add equipment=infantry_equipment factories=3
query templates
step 20
save "target\My Save.aoww"
load "target\My Save.aoww"
```

These commands can also be saved in a text file and run with `... cli --country GER --war none --script "scripts\my route.txt"`. Script and piped input stop immediately on the first error, with exit code 1; each error names its source and line number. An interactive terminal shows the error and then keeps accepting commands. `quit` or `exit` ends normally. Names or paths containing spaces use single or double quotes; backslashes are kept as written, without escaping. `#` starts a comment at an argument boundary.

Five operations that were specific to the old CLI and absent from player JSON are now actions: `conscription_set` (`law`, e.g. `LimitedConscription`), `divisions_directive` (`divisions`, `directive`: `ForceAttack` / `LastStand`), `army_plan` (`army_id`, one of `enemy` or `province`), `army_plan_execute` (`army_id`, `executing`), and `targeted_mission_complete` (same fields as `targeted_decision_take`). Views in the old CLI's read-only text output that have no corresponding player query topic (foreign state and country intelligence summaries, foreign research intelligence, provinces, division attributes, design module lists, etc.) are no longer provided by the CLI; the GUI still shows them.

<a id="captured-leader-rescue"></a>

### Rescuing a Specified Captured General (v157, pending unified validation)

In the GUI's raids panel, first choose the rescue type, then pick the general and the prison location from the named targets, then choose the real unit and the risk, and start preparation. Merely clicking a map province does not guess which general should be rescued; launch is allowed only after preparation completes. If the character's visibility, owning country or capture record changes, the earlier selection becomes invalid and must be made again.

The JSON query `raid_leader_targets`, given `raid_type`, returns `character`, `capture_id`, name, the prison province and the capturing country. `raid_candidates`, given `raid_type`, `target_leader` and `target_capture`, returns the real units for that target and the reasons they are blocked. The create action is `raid_create_captured_leader`, with fields `raid_type`, `leader`, `capture_id`, `source`, `unit_kind`, `unit` and `risk`. The active and result rows of `raids` keep `target_leader` / `target_capture`; the old province-based create action cannot substitute for the captive's identity.

The CLI uses `raid targets rescue_captured_general` to view the visible identities, then `raid leader-candidates TYPE LEADER CAPTURE` to view the units. `raid rescue TYPE LEADER CAPTURE SOURCE division UNIT [RISK]` creates a preparation, `raids` shows progress, `raid launch ID` launches, and `raid cancel ID` cancels preparation. Risk is 0 / 1 / 2, default 0. Province-type raids also have `raid candidates TYPE TARGET` and `raid new TYPE TARGET SOURCE division|wing UNIT [RISK]`.

A rescue is bound to a specific capture number, so if the same person is freed and captured again, an old raid cannot be reused. Success returns only the specified real general and does not restore the old command post. For the original-game basis, the approximations for prison transfers, and the not-yet-implemented automatic HQ captures, see captured generals. New fixtures are deferred to the final unified test.

<a id="ship-origin-raids"></a>
## Raids from Named Ships and Return Trips (v158, pending unified test)

The raid unit list can select eligible wings on real carriers. The candidate name and `source_ship` give the named ship's identity, and the starting point is taken from that ship's current position. Ordinary land starting points continue to exclude wings already embarked. Creation and launch re-check the ship's owner, availability, position, model, preparation and physical occupancy; if the ship moves or becomes unavailable during preparation, the old starting point becomes invalid.

JSON uses `raid_create_ship { raid_type, target, ship, unit_kind, unit, risk }`, where `ship` is a real ship ID. For ordinary province targets, `raid_candidates` merges land and ship candidates; each row's `source_ship` is null or a real ID. Active and result rows also return `source_ship`. The CLI uses `raid ship-candidates TYPE TARGET` and `raid ship TYPE TARGET SHIP wing UNIT [RISK]`, followed by `raid launch ID` after preparation. The submarine missile units that were not modelled in v158 are now connected through the [v159 missile operations](#missile-player-v159); aircraft or infantry are not treated as submarine missiles.

An action's result is recorded once and its effects applied; surviving units and cargo stay occupied until they return. `active` adds `returning`, `return_destination`, `return_blocked` and `result`; the GUI and CLI show the return hours and any blockage. If the origin becomes invalid, the system looks for an actually reachable friendly base; a blockade en route keeps the route progress, and restoring a save during the return does not replay the result. Named aircraft in transit after a carrier sinks can return to an actual friendly airfield. For the return destination choice, the sea-zone anchor and the approximation of the mixed-aircraft speed range, see national rules.

The `airport_fuel` query returns `national_available_micro` on stock rows, and the capacity, storage, transfers in, consumption, losses and planned amounts on each base row. All `*_micro` values are integers in millionths of a fuel unit. It also has `last_refill_day`, `refill_pending`, `base_available`, `route_available` and `supply_per_mille`. The wing rows of `air` add `carrier_airborne_planes` and `carrier_recover_hour`. The latter is the arrival hour from an existing carrier naval-battle recovery record; a raid's return trip should read its own route and times from `raids`.

<a id="missile-player-v159"></a>

## Missile Model Production, Loading and Launch (v159, pending unified test)

The raids panel adds a "Missiles" page showing actual model stock and range, production line numbers and MIL, loaded missiles and launch units. The production button for a real base model allocates one existing military factory. Unresearched technology, unmet original production conditions, or insufficient MIL give a rejection reason. Rocket bases must already have an actual working level; submarines must have a real named identity and a compatible launch module. You first create the matching empty-slot unit, then load the specific produced design into it. The GUI loads or unloads one missile at a time, and all values are published by read-only queries. Creating a model or production line does not immediately grant any munitions.

On this page, conventional missiles are fired by selecting an enemy land target and clicking "Fire 1" on loaded Guided / Ballistic missiles. The "Missile flight / receipt" page shows the actual quantity, target, remaining hours, or the fort / MIL / CIV / rail damage levels caused. Nuclear missiles use the original nuclear-raid type and follow the existing flow of "New raid -> target -> real launch unit -> prepare -> launch". Submarine candidates are bound to the named ship and unit ID; land candidates are bound to the actual rocket base province, and ordinary divisions or aircraft cannot be substituted. The GUI confirms the receipt through the new actual production-line and flight numbers, so an old result cannot pass for the success of this operation. The desktop buttons and layout have not been accepted yet.

The CLI operations are as follows. Look up the numbers in `raids` first. STATE is the original state ID, SHIP is the named ship ID, DESIGN is the delivered model ID, and SLOT defaults to zero:

```text
raid produce-missiles guided_missile_equipment_1 1
raids
raid launcher-site STATE [SLOT]
raid launcher-ship SHIP [SLOT]
raid load-missiles LAUNCHER DESIGN AMOUNT
raid unload-missiles LAUNCHER AMOUNT
raid fire-missiles LAUNCHER TARGET AMOUNT
raid candidates nuclear_missile_strike TARGET
raid new nuclear_missile_strike TARGET SOURCE missile_launcher LAUNCHER
raid ship-candidates nuclear_missile_strike_submarine TARGET
raid ship nuclear_missile_strike_submarine TARGET SHIP missile_launcher LAUNCHER
raid launch RAID_ID
```

These are syntax examples with placeholder numbers. The model must already be researched, and the original nuclear raid also requires the DLC, plan, nuclear weapons, command points and preparation time. Delivery proceeds through normal date advancement after production starts, and submarines must reload at a real domestic port. During nuclear-raid preparation, `raid cancel RAID_ID` returns nuclear weapons not yet used; missiles that have been launched, nuclear weapons, and loads on a platform that has been lost are not refunded.

The JSON actions use the actual fields:

| kind | Fields |
| --- | --- |
| `missile_production` | `equipment,factories`; the actual native variant ID and MIL quantity. |
| `missile_launcher_create` | `state,ship,slot`; exactly one of state / ship is non-null, and state is the original state ID. |
| `missile_launcher_load` | `launcher,design,amount`; transferred from the domestic country's actual model stock. |
| `missile_launcher_unload` | `launcher,amount`; returns the original model to stock. |
| `missile_launch` | `launcher,target,amount`; a current enemy land target, accepting only ordinary missions the original game allows. |
| `raid_create` / `raid_create_ship` | Keep the original fields, with `unit_kind="missile_launcher"` and `unit=LAUNCHER`; select a base or the actual ship as the starting point respectively. |

The `raids` query adds `missile_model` (design, equipment, stock, range_km, speed_kmh, production_ready), `missile_production` (id, design, equipment, factories) and `missile_launcher` (id, state / ship, slot, province, design, equipment, count, capacity, available, busy). `missile_flight` / `missile_result` keep id, launcher, target, the real design / equipment, amount, mission, launched_hour, due_hour, remaining_hours and payload; after completion they also have `effective_payload` and a `damage` array giving, in order, the actual damage levels for fort / MIL / CIV / rail. The `missile` entry of an in-transit nuclear raid keeps that raid's actual model and quantity. The query does not reserve, produce, load or consume materiel; ownership, stock and conditions are re-verified at execution.

The save version is v159. Earlier saves do not spontaneously generate missiles. Physical items, in-transit records and used IDs reject lossy downgrade writes. For the real sources, the one-time munitions conservation, and the explicit approximations for ordinary salvo damage, see national rules. The targeted fixtures for this batch have not yet been compiled or run, and are deferred to the final unified test.

<a id="cli-windows-自动验收"></a>

### Automated Acceptance

Routine use: `python scripts/aoww.py dev` for the necessary compile. For a local critical change, select only the relevant `python scripts/aoww.py targeted --package aoww --filter <name>`, and stop when it passes. `python scripts/aoww.py accept` is only for the agreed candidate-complete build, including the Release tests on real data and a smoke test of the CLI line shell (save paths containing spaces, and a rejected line stopping the script). The former text-CLI route (the German industry-to-war-declaration path, peace negotiations, intelligence / sea and air forces, advisors, and expected rejections) has been turned into real-data tests `cli::tests::real_data_*`, which run with the Release real-data tests. The full German invasion-of-Poland route, about 800 game days, belongs to `slow-tests`, and runs only under final-accept or with an explicit `--features real-data-tests,slow-tests`. Results are written to `target/verification/<run-id>/summary.json`; for the full scope see the [T13 checklist](development.md#acceptance-t13).

<a id="player-statecraft"></a>

## Player JSON: Diplomacy, Markets, Landings and Politics (v141)

`src/player/statecraft.rs`: adds 28 actions. Each action first runs on a copy of the world:
- When a game rule rejects the action, the copy has no changes (compared by the hash of the save contents), the action is rejected, and the real world is not modified.
- Conditions that can be checked in advance give a specific reason first: treaty-breaking conditions, relationship improvement, autonomy, exile, and purchases.

| Category | Actions (`kind`) |
| --- | --- |
| Diplomacy | `diplomacy_break_non_aggression`, `diplomacy_improve_relations` (enabled), `diplomacy_embargo` (enabled), `diplomacy_recall_attache`, `diplomacy_release_country` (puppet), `subject_autonomy` (increase), `exile_reinstate`, `exile_equip` |
| Market | `market_offer` (equipment, amount, price=low/normal/high), `market_buy` (seller, equipment, amount, factories), `market_cancel` (contract) |
| Naval and air | `naval_invasion_create` / `_execute` / `_cancel`, `air_invasion_create` / `_execute` / `_cancel`, `paradrop` (division, target province); air missions add `port_strike` |
| Domestic | `scorched_earth` (state), `law_set` (idea), `decision_take` (decision id), `mission_complete` (mission id), `targeted_decision_take` (category, decision, country or state), `doctrine_grand`, `doctrine_sub` (track, doctrine), `mio_assign` (line_id, organization), `mio_unlock_trait`, `occupation_law` (target, law) |

Not yet connected: building or upgrading intelligence agencies, operative recruitment and other missions, ciphers, advisor appointments (`SetAdvisor` needs a character and a seat index), game rules, supply-hub motorization, and save commands. For now these are still handled through the GUI or CLI. v160 has connected targeted network dispatch / recall and private queries; see [intelligence networks and targeted operation permits](#intel-network-player-v160).

Validation: the App has compiled; final unified testing is deferred as requested.

<a id="missile-lend-lease-player-v160"></a>

### v165 actual airborne flights

The player query topic `airborne` publishes only the player's plans, active physical flights and saved outcomes. Flight rows expose actual batch departures and survivors, delivery status, each wing's phase and its return base. `{"kind":"airborne_flight_cancel","flight":0}` cancels an owned active flight by its u64 ID, even after its original invasion plan has been consumed. The airborne GUI shows active flights with the same cancellation gate; an accepted execution reports a committed transport flight rather than an immediate landing. Landing and losses follow the actual flight events. The native ground boarding location rule remains unresolved; this interface adds no same-state or same-province restriction. The new regression is written but NOT_RUN.

<a id="玩家导弹租借v160待统一测试"></a>

## Player Missile Lend-Lease (v160, pending unified test)

The diplomacy target page shows, for each actual model, the domestic stock, the shortfall and the quantity already dispatched in transit. "1 (once)" adds one obligation, and "10% of daily output" adds a daily ratio where an actual model production line exists. An addition keeps the other models / frequencies and the shortfall already accumulated. When the request is submitted and when the actual command executes, the country, war, game rules and native model conditions are all re-checked again, so a stale button cannot bypass the restrictions. In-transit quantities are cargo that has left port; transport losses are settled on arrival, and they must not be treated as delivered stock.

The CLI `lend-lease FRA guided_missile_equipment@MODEL=5,once` or `ballistic_missile_equipment@MODEL=25%,daily` specifies a real model; the nuclear missile category is `nuclear_missile_equipment`. `MODEL` is the existing actual design number; the three missile classes do not accept anonymous categories or aircraft designs. This CLI command and JSON `lend_lease` follow the existing semantics of replacing the whole entry list for both parties; the per-model buttons in diplomacy use a separate append command. `lend-leases` shows the model, pending amounts, and actual in-transit munitions / transport ship counts. Cancelling does not refund, nor recall goods already dispatched.

JSON still uses `{"kind":"lend_lease","target":"FRA","lines":[{"equipment":"guided_missile_equipment","model":31,"quantity":5,"frequency":"once"}]}`. For a ratio, use `production_share_per_mille` with `daily` / `monthly`; quantity and ratio cannot both be given. The `lend_lease` query keeps the contract entries and marks them with `kind=contract`. It also gives the `missile_shipment` rows visible to both parties and the domestic `missile_stock` / `missile_loaded` rows. Source rows record the actual quantity and the country tag chain, and goods notes explain the original quantity that left port and the losses that are settled only on arrival. Third-country stock is not revealed. All command IDs still go through the existing idempotent receipts; a repeated request cannot rebuild munitions that have already been consumed. Seventeen core / real-data fixtures, one App JSON fixture and two button fixtures (20 in total) have been written and are **NOT_RUN**. For the rules, the original-game basis and the limits of the derivations, see missile lend-lease.


<a id="player-interface-completion-20261011"></a>

## Player Operation Entry Completion (2026-10-11, targeted pass, pending unified acceptance)

This batch completes the player interface for simulation commands that already existed. New entry points use read-only semantic projections. Transactional entries for licenses, markets, conversions, lend-lease, renaming and plans submit player commands, check identity, version and legality, and return idempotent receipts; rejections keep the draft and the reason. The existing designers keep using their preflight and command-submission paths.

- Production: named land-equipment conversion sources, actual conversion costs and resources, cancelling a conversion to restore ordinary production, and assigning / removing MIO on production lines; the tank design can choose MIO or explicitly none, and naval ship models can be disabled / re-enabled.
- Diplomacy: requests, approvals, withdrawals, minimum terms and cancellation for named production licenses; display and cancellation of the legacy license ledger; equipment market sell / delist / purchase, and cancellation by a participant; embargo and relationship-improvement toggles; editing of lend-lease equipment by actual model, quantity or production share, and by the existing frequency.
- Military: drawing defence-area and retreat lines, designating a parent plan for offensive plans, renaming armies and army groups, recruiting subject templates, and extracting doctrine branches and accumulated experience.
- Air and sea: allocating mixed named / anonymous aircraft batches, deploying the real reserve quantities of five aircraft classes, selecting any real ship to create and transfer fleets, port and fleet repair policies, and a second confirmation before scuttling.
- Settings: native game rules and native options; unknown rules or options are rejected atomically.

This list covers the existing backend operation gaps found in this batch. It does not count original-game mechanisms or parameters that have not been modelled, nor full visual consistency with the original UI, as complete. The full regression, long tests, desktop sizes, real mouse and keyboard operation, genuine legacy saves and comparison with the original game remain for the final unified acceptance, as agreed.

Evidence directory: `target/validation/player-interface-completion/`. This batch had **31 targeted passes / 0 failures / 0 ignored** (7 core, 24 App), including three native-data designer and production cases: restoring a disabled ship model, removing a conversion after the equipment was actually converted and restoring ordinary production, and tank MIO assignment / inheritance / removal. The rest are bounded synthetic cases and do not replace desktop operation or full original-game acceptance. Repeated conversion binding also pins the saved cost, resources and partial progress, and keeps preflight and submission consistent. Two failures in the first round, a temporary-directory permission problem and an invalid hand-made aircraft model fixture, were corrected by using the project's TMP/TEMP and an actually created synthetic aircraft design, and the reruns passed; the original logs are kept. Core and GUI compilation, the final source check, and the architecture and documentation checks are recorded in the same evidence directory. This batch is not committed or pushed.

<a id="occupation-diplomacy-flow"></a>

## Player Queries for Occupation and Diplomacy

`player.query` with `topic: "occupation"` provides a national default row (`kind: "defaults"`) and one row for each occupied resistance country (`kind: "country"`). It includes the laws, each state's compliance / resistance / target (hundredths of a percentage point), garrison coverage (per mille), and the selected status, availability and rejection reasons of `options.laws` and `options.templates`. Template options return `index` and `expected_template_id`, which can be used directly by `template_garrison`; law options return a `law` index for `occupation_law`. An occupied country may already have been annexed, so this query does not filter out countries that are no longer alive. Paging and search follow the general query rules.

`diplomacy` also provides `justify_reason`, `declare_reason`, `truce_until_day`, and a `call_to_arms` option for each existing enemy. Declaring war and calling to arms use the same core admission; an ally must be able to afford the political points for breaking its own truce before it can accept a call to arms. A rejection does not change the world, the player revision or the successful receipt; a successful resend does not charge again. Whether a diplomatic proposal was sent successfully is a different outcome from whether the other side accepts it; the latter is shown in the `outcome` of `diplomacy_requests`.

When a white peace ends the war with a country, that war's contributions, bombing and occupation-war points are cleared; other wars are kept. Military control returns to its legal owner, and the garrison is released at the next daily refresh. For current rules and test limits see gap verification.

<a id="four-gameplay-controls"></a>

## Air Conversion and Naval Engagement Controls (2026-10-26)

The `production_conversions` query and the GUI production-line conversion menu include the available air materiel sources. They use `production_conversion` (`line_id`, `source`; null cancels). Price and rejection reasons are decided by core admission; conversion does not consume deployed wings or the anonymous total. For the source, reliability, cross-role and cost rules see [air conversion](equipment.md#aircraft-conversion).

Adds `fleet_aggression` (`fleet_id`, `level`), where level 0–4 stands for no engagement, low, medium, high and maximum aggressiveness respectively. The `fleet_engagement_policy` rows of the `navy` query and the existing naval policy panel show the current level, whether it can be set, and the rejection reasons. The CLI uses `navy aggression FLEET 0..4`. It is limited to task forces held by the player that have actual ship identities; it explicitly rejects anonymous legacy fleets and fleets that are locked in refit or transfer. A successful receipt can be replayed across saves, and a rejection is not recorded as a success. For the maintenance admission of new encounters and the submarine escape rules see [naval engagement policy](navy.md#naval-player-engagement).
