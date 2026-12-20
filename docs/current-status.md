<a id="目前状态"></a>
<a id="current-status"></a>

# Current status

This page describes master on 2026-12-19, at the merge of #226 (`c7c66eb0`). Earlier reports and measurements are only in the git history. The shared random source (#142) changed every simulation random draw on 2026-12-15. Checksums, replay files and long runs recorded before it cannot be compared with current builds.

How to choose and run checks on Windows and Linux, and how the original-data comparison works, is in [developer guide](development.md).

## Changes on 2026-12-17 to 2026-12-19

These change simulation results. Saves are now format v234.

- Military factories ask for resources by the factories assigned to each line (#210).
- The AI researches resource technologies when a resource is short (#209).
- AI lend-lease goes only to allies short of equipment and splits one share of the surplus by their shortages (#211).
- The AI stops building an equipment kind once its store is twice the wanted stock (#212).
- Synthetic refining technologies, and focus and character effects, raise each refinery's rubber (#212, #213).
- The AI forms air wings from its reserve aircraft (#214; [rule](ai.md#air-wings)).
- The AI trains wings and exercises divisions in peace, up to the training caps and only on a fuel surplus (#216; [rule](ai.md#peace-training)).
- The `Dynamic` war mode is removed; it had the same start as `Historical`. `--war` takes `historical`, `chaos` or `none`, and `historical` is the default (#217).
- The AI's production planning counts the equipment of the division it will raise next (#218).
- A country short of tanks designs its own with army experience and builds them; only lines scripted with no design or with an `AI ` design are managed (#219; [rule](ai.md#ai-tank-design)). Over the Historical 1,100 days the armor divisions rose from 58 to 97.
- Only a country that has researched the paratrooper technology builds transports (75 aircraft), forms a transport wing and flies airborne operations; idle transport wings airlift supply to the air zone where its divisions are short of it (#220; [rule](ai.md#air-transport)). In the Historical 1,100 days Japan and the Soviet Union have transport wings from about day 730, and one Japanese airdrop landed; before this there were none.
- The AI researches the paratrooper technology first when its `ai_strategy` plans weight it by 100% or more (Germany, from 1937.5.1) and when at war from 1940, and raises one paratrooper division in peace once it has the technology and the transports for one operation (#221; [rule](ai.md#air-transport)). Germany has the technology between day 365 and 730 in the Historical run. The 1940 rule for Britain, the United States, Italy and France had not fired by day 1,600 (140 days into 1940): research takes time and the slots were busy, so it is not confirmed. France was out of the war on land by day 1,461 (no divisions, a government in exile) and had 15 divisions again by day 1,600; no Vichy state was seen.
- An air supply flight also carries fuel, five units per transport sortie, into the fuel buffers of the divisions in the target zone, emptiest first (#222; [rule](ai.md#air-fuel-lift)). It moved under 200 units in the Historical 1,100 days, too little to matter. The empty division buffers (43 of 141 at day 1,100, 103 of 186 at day 1,600) mostly belong to divisions on peacetime exercise or idle ones; the real shortages are the national stocks of Germany, France and Czechoslovakia, which were empty by day 1,600, and Germany's fuel goes mainly to airfields (about 2,584 units a day against 271 for the army). A division short of fuel counts as wholly unsupplied when the AI picks a zone, and a sortie carries five units (#223).
- Air wings (#223 to #225; rules in [air.md](air.md) and [ai.md](ai.md#air-zone-stability)):
  - The AI picks air targets by the fuel they would cut (#223).
  - A wing's coverage has a floor of 0.5, and aircraft losses are ten times larger (#224).
  - A wing stays in an air zone at least 20 days while the plan still wants it, so it no longer pays the region-change recovery every few days (#225).
  - Aircraft attack stats are multiplied by 100 and the ground, bombing and naval attack stats by 10, in the design stats (the bombing cap is scaled to match); the air superiority penalty on land is 1.5 times larger (#225). Saves are format v234 and older saves do not load.
  - The AI serves the land fronts of allies at war with a common enemy at half weight, flying from allied airfields ([rule](ai.md#air-allied-fronts)), and moves a wing with no usable base to the nearest base with room ([rule](ai.md#air-refuge-base)). In the Historical 1,461 days the planes blocked by an invalid base fell from 816 to 200; Italy and the United States are not yet at war by then, so the allied-front rule is not measured for them.
- A country that is not in exile flies from the airfields of an ally (same faction) that is at war with one of its enemies, for the player as well as the AI (#226; [rule](air.md#air-allied-bases)). Before this the allied-front rule above reached only the plan, because a wing could base only at its own country's airfield. In the Historical 1,461 days the planes idle in countries at war fell from 3,865 to 1,481 and sorties rose from 27% to 31% of the flying planes; the two runs diverge (84 against 85 surviving countries), so they are not a pairwise comparison. England (528), France (284) and Hungary (200) still keep planes idle, and the planes blocked by an invalid base rose from 200 to 743 (all blocked planes, out of range included, from 878 to 1,170). The idle planes have no front in reach: the fronts the plan serves are farther than every usable airfield (legacy reach 700 km for fighters and CAS, 1,000 km for bombers; older designs reach 47 to 119 px), and Hungary has no front at all. Of the 743, 643 belong to Czechoslovakia (243), China (200), Communist China (100) and Afghanistan (100), whose airfields a country outside their alliance holds. The other 100 are Burma's, at an airfield its ally Britain holds; the likely cause is the legitimacy rule for governments in exile, which was not checked. The player interface was not checked for allied airfields.
- `aoww.py ci --cargo-jobs N` replaces the `--jobs 4` of ci.yml in a local CI run (#221).

## Changes on 2026-12-16 and 2026-12-17

None of these change simulation results.

### Saves are written off the simulation thread

`src/runner.rs` is now the handle the front ends hold, with the loop, messages, commands, publication and the save writer in `src/runner/` (#201). The simulation thread only copies the world for a save; see [Threads of the game session](architecture.md#threads-of-the-game-session). With the original data at the start of a game (a 6.4 MB save, three saves in one run) the simulation paused 2 to 4 ms instead of about 63 ms. A late-game save is measured in [1,100-day baseline](#long-run-baseline). The desktop save prompts have not been checked.

### World split, continued

The AI's construction, landing, airborne and diplomacy writes moved to owner methods (#186, #187, #191 to #193, #195). sim-ai now has no cross-domain writes; sim-economy has the most, 32.

### Threads

Naval spotting and search run on one thread below 128 fleets, and four small air and naval phases stay serial below larger sizes (#190). The partial supply update splits domestic allocation by groups of countries that cannot affect each other (#198); [World split](world-split.md) records the measurements.

### Local CI

`python scripts/aoww.py ci` runs `ci.yml` on this computer and, with `--report`, posts the results to the pull request (#194, #196, #197). It runs six jobs at once by default (#199, #200). See [local CI](local-ci.md).

### Traditional Chinese

Player-facing strings that were in Simplified Chinese are now Traditional (#189).

## Changes on 2026-12-15 and 2026-12-16

### Command-stream replay

`play`, `player`, `view` and `cli` accept `--record FILE`. The file holds every input the simulation thread applied, with the date, state digest and player revision after it. `aoww replay --script FILE` applies the inputs again on the same data, stops at the first mismatch, prints a JSON report and exits with 1 on a difference (#141, #143). `scripts/replay_corpus.py` records a fixed set of games and checks that each one replays without a difference at the given thread counts. See [command-stream replay](replay.md) and the [replay corpus](world-split.md#重播語料).

### One source of simulation randomness

Every simulation draw goes through `aoww_types::rng`. A draw depends only on its `Stream` and the ids it concerns, so the result does not depend on the worker count, the order of systems or a save and load in between (#142). The architecture check rejects hand-written mixers in simulation crates. Simulation code may not iterate hash tables (`clippy::iter_over_hash_type` is denied), and the hourly step decision is derived from the `SYSTEMS` table (#144). See [Randomness](architecture.md#randomness).

### World split

Each `World` field has an owning domain. A simulation crate changes another domain's state through a borrowed view, an owner method or the national stock ledger, not by writing the field directly (#145 to #185). `python scripts/check_architecture.py --domain-table` prints the remaining cross-domain writes for each crate, and their limits may only fall. At #185 sim-ai had the most, 103, followed by sim-economy with 35; the current counts are in the section above. Ownership, views and the counting rules are in [World split](world-split.md).

Loading a save now clears and rebuilds derived state in one module, `crates/core/src/sim/world/save_state/load_rebuild.rs` (#174). A new field in `World` or one of its nine substructures does not compile until it is classified there. The public contract `save_boundary::a_save_continues_the_same_game_over_a_fresh_or_an_already_played_world` loads saves into a fresh world and into a world that has already played, and checks that both continue the same game.

### Parallel paths in synthetic tests

Size thresholds for parallel work are named gates in `aoww_types::parallel` (#172). `AOWW_FORCE_PARALLEL=1` or the test guard opens every size gate, so the small synthetic world takes the parallel paths. `crates/core/tests/parallel_paths.rs` compares those checksums with a single worker. Default behaviour and results are unchanged.

### Performance work without result changes

Script audit settings are fixed at start-up, so day one already uses the parallel read (#179). Air wing evaluation gives each worker one chunk (#183). The division movement manpower cost table is built once per hourly batch and shared by the chunks (#184). Peace conference war score no longer looks up unit data twice for manpower (#185).

### CI

The public snapshot supports [local CI](local-ci.md). No hosted checks are scheduled.

## Last recorded checks

On 2026-12-18 local CI with `--event push` passed every blocking job on the tree merged as `145d0bd2`; the lint job was rerun after the last commit, which changes only the architecture check. The coverage job was skipped. The 1,100-day run is recorded below.

The Release and Chaos rows were recorded on 2026-12-14, before the shared random source. Their checksums and saves do not apply to current builds. The current real-data reference is `scripts/determinism_baseline.json`.

<a id="checkpoint"></a>

| Check | Last observed result |
| --- | --- |
| Workspace | 4,224 passed, 0 failed, 990 ignored across 74 test executables on 2026-12-15. Core has no library test harness. Its tests run as integration targets. |
| Gameplay | The second gameplay review (2026-12-14) found no unimplemented trigger keys during Dynamic startup and day one. Ten effect keys remain in the audit. One and eight workers matched all six updated checkpoints and produced identical Chaos saves when resuming from day 12. The release and 1,100-day results below predate these changes. |
| Release | 5,181 passed, 0 failed, 35 ignored. Totals include the two isolated tests and exclude nested test output |
| Chaos | Daily cold reload matched all 1,100 day-end saves. Resuming from day 1,080 with one, four or eight workers reproduced the full final file |
| Long run | On 2026-12-18 at `6ba69776`, a 1,100-day Chaos run at eight workers (release profile) took 255 seconds and verified every checkpoint. Resuming the day 1,080 save for 20 days with one and with eight workers reproduced the final file byte for byte. See [1,100-day baseline](#long-run-baseline) |
| Desktop | [Project controls](ui-controls-own.md) and [original layout](ui-controls.md) have separate inventories. Offscreen rendering and automated checks leave real display, input and audio verification open |

Query and Query Model now build without Core, including development and build dependencies. The App supplies the live rule callbacks. The optional Windows `cargo desktop-edit` shortens the last link at the cost of a larger binary.

<a id="long-run-baseline"></a>

### 1,100-day baseline

Commit `6ba69776` (save v233), `--war chaos`, eight workers, release profile with `original-data`, on the 24-thread host. Later commits in #213 do not change the simulation. The checksums apply to this data set and these game rules. The final save has SHA-256 `69A24F86E7990FCA0E7D35A7008823A7BB97D66C032E36062F9D4812B64698B2`.

Chaos puts every country at war with every land neighbour from day one. It is a stress test, and its army sizes and losses do not describe a normal game. The checksums below predate the AI changes of #214, #216, #218 and #219 to #222 and no longer match a current build; a new baseline has not been recorded.

| Day | Checksum | Day | Checksum |
| ---: | --- | ---: | --- |
| 1 | `b9082ed61ed896a7` | 96 | `271670fe85eb1154` |
| 3 | `957564af153d2861` | 150 | `4f10f5ef7ff165b8` |
| 5 | `d51bb07b2732f999` | 180 | `bf0ed79343a771a2` |
| 8 | `a240d2feb4f48e8f` | 365 | `96bf781230d23688` |
| 12 | `59fc8342bd161090` | 730 | `bcad51f4eb6be1d5` |
| 32 | `7596676a2e032539` | 1080 | `90f36ccb8f45b855` |
| 60 | `bd1aa99376a31e45` | 1100 | `0b8d21fa89a4956a` |

At day 1,100 the run has 902 divisions, from 1,261 at day 1 and a low of 515 at day 365.

The save-pause measurement was not repeated: at `0308b71c`, saving a late-game world stopped the simulation thread for about 2 ms per save, while the writer thread took 46 to 49 ms.

<a id="active-line"></a>

## Next work

1. **P0** Restore the ten outstanding map inputs, rebuild the full independent pack, and verify a clean installation.
2. **P1** Extend the day 1 and 3 shortage comparison to later settlements. Review costs and benefits before allowing paid decisions with mixed effects. Check physical audio, input and display scaling.
3. **P1** Air: the fuel shortage is mostly gone (2026-12-19). A country short of fuel now [asks for oil](economy-supply.md#fuel-oil) and the AI [lends fuel](country.md#lend-lease-fuel) to its partners. In one Historical run before and after, airfields received 58% and 91% of the fuel their missions asked for at day 1,600, and 50% and 84% at day 1,800. Planes on a mission in a country with an empty store fell from 4,413 to none and from 4,218 to 200; Germany's store was 0 at day 1,600 before and about 375,000 after. Still open: France's 976 planes had no usable base at day 1,800, because its government in exile was below the legitimacy its host asks for; most idle planes of countries at war were strategic bombers out of reach of every front (1,984 of 2,132 at day 1,800); they now [bomb enemy factories in reach](ai.md#air-strategic-targets), and the AI [intercepts raids on its own industry](ai.md#air-home-defence) (2026-12-19). Bombing damage was left as it is by the user's decision, so raids weigh on the war: from one save 139 days of them left Germany 162 factories instead of 221, most lost in the first 30 days, and in one 1,800-day run it lasted to the end with 34 divisions and 136 factories (without interceptors it capitulated on day 1,535); the sortie rate is still capped by the coverage floor (0.5) and the weather factor (about 0.77). Moving idle wings to the base nearest the front (branch `ai/air-staging`, not merged) only cut England's idle planes from 528 to 476 and Hungary's from 200 to 100. Read flights after stepping a day: a save written at the end of a day shows empty airport fuel buffers and an efficiency near 11%.
4. **P2–P3** Measure rebuilds after shared domain API edits and further test extraction. Exercise repeated cross-country transfers and track simulation costs across hardware.

<a id="priorities"></a>

### Acceptance criteria

These come from the review of 2026-12-14. P0 items must pass before a public release.

| Order | Work | Done when |
| --- | --- | --- |
| P0 | Full-size own pack and clean installation | The locked inputs are complete and traceable, and the tools rebuild the map and content on a machine without external game data. Sources, the release file list, a new game, saving and loading, and starting after an update are checked |
| P0 | Desktop save recovery | On a test machine, a failed backup rename, a failed primary write and a damaged file are each rehearsed. The player sees the right message, a failed primary write never reports success, and a failed load leaves the world unchanged. Met on 2026-12-19 in the real window on the development machine with locked, missing and truncated files ([what the player sees](data.md#save-failures)). A full disk was not rehearsed |
| P1 | Strategy eligibility and script gaps | Own small cases cover true, false, unknown, nested and dynamic scopes, and record the candidates, the choice and the result after a reload. For `add_to_array`, missing implementations and rejected inputs are counted separately |
| P1 | Late shortages and decisions | Unit cost, line efficiency, daily use and control of the sources are checked as causes of the late steel shortage. Countries with a surplus are checked for sellable amounts, budget, transport and completed sales, along with what they can do once political power is full |
| P1 | Desktop input and audio | Scaling of 100%, 125%, 150% and 200%, window changes, keyboard, mouse, playback devices and sample rates are tested on real hardware, with the P95 delay of map updates and input at high speed |
| P2 | Combinations of expansions | The 88 start-up diagnostics seen when an expansion is withdrawn are deduplicated and sorted into load limits, ignorable items and inputs to reject |
| P2 | Repeated transfers and conservation | One game runs civil war, capitulation, territory transfer, broken routes and cancelled trades in a row. Stocks, reservations and ownership add up, also after a reload in between |
| P2 | Other processors | Normal and 20-fold loads are measured on another processor with at most eight workers |
| P3 | Trends and content polish | Paired timings, P95, memory, checksums and build times are kept on fixed data and tools. Own art, sound and help text are added in order of use |

<a id="gaps"></a>

## Feature status and implementation gaps

These notes explain which results depend on a prepared starting state.

| Domain | Tested behavior or implementation | Limits |
| --- | --- | --- |
| Army, air support and navy | General illness, headquarters hospitals, weather, terrain, loss attribution, refueling and night searches | Some scenarios start with resources and missions already in place. Full campaigns with player input need more coverage |
| Officer corps, equipment and military industry | Spirit eligibility, cost and experience, aircraft conversion, industrial organizations and script arrays | The command layer rejects unknown prices and sources. Additional choices need verified definitions |
| Supply, energy and AI | Allied port, rail and sea transport funding, factory energy use under occupation, coordinated dispatch and doctrine progress | Campaign diagnostics (2026-12-14) show eligibility gaps and constrained output. The effect on decisions and production needs further study |
| National policy, intelligence and scripts | Focus selection, local intelligence, ciphers and coordinated raids | The [raid tests](country.md#native-covert-journey) include mid-game saves and prepared port control. A full 1936 start still needs evaluation |
| Manpower and state modifiers | Weekly settlement and use of state modifiers across the economy, logistics, intelligence and combat | See the source requirements for [manpower](country.md#weekly-manpower) and [state modifiers](direct-state-modifiers.md). Unknown selected sources are rejected |
| International market | Stockpiles and orders for several equipment types | Captured aircraft and trains have no stock entries. Purchases grant neither blueprints nor licenses |
| Player interface and events | Radar, allied plans, agency badges, music, settings, events and command feedback | The 27 automated interface scenarios, offscreen rendering and dummy audio still leave physical input, displays and audio devices to test |
| Icons and art | Earlier reviews recorded 90 of 297 image cells, including 21 empty states. See the [requirements](icon-spec.md) | Those records apply to the earlier inventory. Remaining panels need artwork, classification and review with visible content |
| Loading window | Native Windows and wgpu data error prompts, Escape to close | Repainting, cancellation, scaling, minimization, handoff to the game, GPU error recovery and other platforms need verification |
| Menus and release | Credits, the map adjustment tool and playthrough statistics are accessible from the menus | Follow the [independent release checklist](design-commercial-independence.md) for content replacement and desktop checks |

<a id="acceptance-gaps"></a>

## Acceptance gaps

The recorded day-one differences and later replay divergences have identified causes. The tested configurations now agree within each workflow. This evidence covers the recorded campaigns on a single host. Tests use the locally mounted data set with its expansions together.

The minimal independent pack runs headless in isolation. Its GPU check reports eleven missing map textures. An isolated input directory now verifies 11 of 21 world-map inputs. The Beck climate archive and nine historical snapshots are outstanding. Windows file-lock recovery, restart after a truncated primary, and the small pack's separate-process day 12 to 13 continuation passed. Interactive confirmation of recovery prompts, physical display, input and audio are deferred and untested. External frozen saves and a clean Windows installation remain open.

For acceptance policy see [development and acceptance](development.md#validation).
