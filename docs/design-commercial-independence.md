# Phase 0: Original-Game Dependency List (Release Preparation)

Status: **decisions made, batch A in progress** (2026-11-07, see [decisions](#decisions)).

Goal: turn the engine into a standalone game that contains no original-game content and can be released on a store. This list covers every place where the engine currently depends on the original game, the suggested replacement and a rough effort estimate. Art and audio come last, per user decision.

This document is not legal advice; before release, a lawyer familiar with game intellectual property must still review it.

Effort: S (within one batch), M (one to two batches), L (several batches), XL (large-scale content production).

<a id="一引擎從-game-data-讀取的內容"></a>

## 1. Content the engine reads from `game-data`

Method: search for the `game-data` paths read by production code (excluding tests), then classify them by the reading module.

| Category | Original source | Where the engine reads it (examples) | Replacement | Effort |
| --- | --- | --- | --- | --- |
| Map | 19 items under `map/`: `provinces.bmp`, `definition.csv`, `adjacencies.csv`, `terrain.bmp`, `heightmap.bmp`, `rivers.bmp`, `trees.bmp`, `world_normal.bmp`, `strategicregions`, `supplyareas`, `railways.txt`, `supply_nodes.txt`, `buildings.txt`, `cities` | `map.rs`, `gpu/mod.rs`, `objects.rs` | Generate provinces, terrain, rivers and regions automatically from public-domain geographic data (such as Natural Earth); write our own map-generation tool. Started, and further along than the minimal pack: the open-data pipeline `scripts/map_gen/` (2026-12-05, from NOAA ETOPO 2022, Natural Earth 10m and OpenHistoricalMap 1936 borders and railways; licences in the table below) generates a full-size global map into `target/map-proto/data-global-own` (outside the repository, 580 MB, regenerable): about 14,200 provinces, terrain, height, river, tree and normal maps, 304 strategic regions, 4,421 railway lines, 699 supply nodes, 1,246 own states, 364 own country histories and 609 orders of battle, plus 13 rendering textures. Checked on 2026-12-05: 0 airfield/catalog warnings, 30-day 1/8-thread determinism, a 365-day chronicle. Since 2026-12-10 (map replacement M1, [plan](map-replacement.md)) an independent path builds a standalone pack (`target/map-own/pack`, 48 MB) without reading any file of `game-data`, checked by an audit hook; it loads and runs 365 days deterministically. Since the same day (batches 6 to 8): straits, canals, impassable borders and geographic regions, 1936 victory points, ports, air bases, forts, industry and infrastructure, all by our own rules. Not done: 1936 borders where OHM has no polygon, resources; the output is not committed; the licence confirmations marked "confirm" remain open. The small `content/own` pack (15 provinces, 3 countries) is a separate test fixture | XL |
| Starting history | All 4 kinds under `history/`: states, countries, orders of battle, leaders | `game_data.rs`, `history_oob*.rs` | Our own scenario data; historical facts may be used, numbers and arrangement are our own. Started: the minimal own pack has 3 own states, 3 own country histories and 3 own 1936 orders of battle (11 files); no leaders and no real-world scenario (paused 2026-12-09) | L |
| Country definitions | `common/countries`, `country_tags`, `country_tag_aliases`, `colors.txt` | `game_data.rs`, `tag_aliases.rs` | Our own country list and colors. Started: 3 fictional countries (AAA, BBB, CCC) in the minimal own pack | M |
| Rule data | About 40 kinds under `common/`: units, technologies, doctrines, buildings, resources, terrain, ideologies, ideas, occupation laws, war goals, peace, factions, modifiers, MIO, special projects, intelligence, raids, abilities, leader traits, aces, game rules, balance of power, scoring, technology sharing, autonomy, etc. | `units`, `tech.rs`, `doctrines.rs`, `mio.rs`, `intelligence.rs`, etc. | Most of the engine's reading structures can be reused; all content is our own design. Started: the minimal own pack has one infantry unit and its equipment (`common/units`), 1 land technology file (29 lines), 1 building file (33 lines) and 1 conscription-law idea file (24 lines); the other 70-odd `common/` folders are empty placeholders, so doctrines, navy, air, ideologies, factions and the rest do not exist yet (paused 2026-12-09) | XL |
| AI data (2026-12-10) | Open. The country AI reads these original files, and decides from them rather than from fixed engine rules: `common/ai_strategy/*.txt` (production: `equipment_production_factor`, `equipment_production_min_factories_archetype`; research: `research_tech`, `research_weight_factor`; construction: `build_building`, `building_target`; recruitment: `role_ratio`; plus their `allowed` / `enable` conditions), the `ai_will_do` blocks of `common/technologies` and national focuses, the `NAI` section of `common/defines` (research and AI constants), `history/countries` (starting wars). `common/ai_templates`, `ai_equipment`, `ai_areas` and `ai_focuses` are not read by the engine yet. | `crates/data/src/game_rules.rs`, `crates/sim-ai/src/ai_build_strategy.rs`, `world_technology.rs`, `world_recruitment.rs`, `modifiers_rebalance.rs` | Our own strategy files in the same `ai_strategy` syntax (the reader needs no change), our own `ai_will_do` weights in our technologies and focuses, our own NAI values; the reading code is reusable as is | L |
| Story content | `common/national_focus`, `decisions`, `events/` (128 files), `characters`, `names`, `scripted_*`, `on_actions` | `focus.rs`, `decisions.rs`, `events.rs`, `characters.rs` | Write our own; first build a small scenario to get the gameplay running end to end | XL |
| Parameters | `common/defines` (lua) | `defines*.rs`, 56 reads in total | `defines.rs` already has defaults, but most are copied from original values; switch to our own parameter file and retune. Started: the minimal own pack has its own 43-line `00_defines.lua`; the engine defaults behind it are still the original-derived numbers | M |
| Text | `localisation/english`, `simp_chinese` | `assets/loc.rs`, etc. | Write our own Chinese and English. Started: the minimal own pack has 157 lines in each language (`own_l_english.yml`, `own_l_simp_chinese.yml`), covering only its own content | L |
| UI layout | `.gui` / `.gfx` under `interface/`: 21 GUI modules read 51 original windows and use 77 original icon names | `gui.rs`, `gfx.rs`, `gpu/*` | Our own layout system; start with placeholder graphics | XL |
| Art | `gfx/` (flags, models, map textures, icons), `fonts` | `units.rs`, `objects.rs`, `renderer.rs` | Done last: made in-house, outsourced or bought under a commercial licence | XL (last) |
| Music / sound | `music/`, `sound/` | Original reads removed (2026-11-07): audio is read only from content packs with `source = own` or an explicitly configured `audio_root`; the original directories, the Steam path fallback, DLC and zip are no longer read; currently silent, waiting for our own audio files | Our own audio files: see [asset licensing](asset-licensing.md) | L (last) |
| DLC | Done (2026-11-27): DLC mounting is removed. The original DLC content was merged into the local base data; `builtin_dlc.txt` only names the packages so `has_dlc` holds. No `.dlc` descriptors, ZIP archives, external DLC directories or per-DLC switches are read | `dlc.rs` (base data mount, name list) | The name list goes with the original data; our own content is the base game | — |

<a id="二程式與文件中的原版衍生內容"></a>

## 2. Original-derived content in code and documentation

| Item | Current state | Handling | Effort |
| --- | --- | --- | --- |
| Reverse-engineering data | Done: the modifier table taken from the executable (IDs, categories and applicability masks) has been replaced by `crates/data/src/modifier_keys.txt`; the ID is the line order of the list, and the mask rules were removed. Key names are still the content files' keys | Change the key names together with the content replacement in batch D | M |
| Executable addresses | Done: addresses, struct offsets and executable hashes have been removed from code comments and current documentation, leaving only the rule conclusions. Git history still keeps the old content | Decide before release whether to publish with a clean history | S |
| Rules from the static-verification period | **Done (2026-11-28)**: all 18 rules from the 66 static-evidence passages in [inventory](static-rules-inventory.md) have been rewritten as explainable engine rules (batch E); rewriting original-comparison tests against own content stays in batch D | L |
| Quotations of original text | **Done (2026-12-03)**: the quoted defines comments, script comments and localisation text in documentation and code comments have been rewritten in our own words, and the engine's fallback labels that matched original wording have been reworded (keys unchanged). The generic labels "Naval damage" and "Naval speed" remain because a GUI test checks them; content-file key names change with batch D | Change the two remaining labels together with their test if needed | S |
| Names | Done: the packages and repository have been renamed; the environment variable is now `AOWW_DATA_DIR` (`AOWW_DLC_DIR` was removed with DLC mounting). The actual file names of original data (`hoi4_rev.txt`, `Hoi4_mapfont*`) and two local Steam paths remain, and are removed together with the original reading paths | Batches B, F | M |
| Original tags in the engine (2026-12-12) | **Done for the engine** (user decision: move the figures into a data table). The starting aircraft, fuel, fleets, fallback conscription law, research slots and the light-reconnaissance replay of the original's major powers are read from `start_tables_1936.txt` (embedded default, data) or from a pack's `common/start_tables/*.txt`, which replaces it as a whole; a tag without an entry takes the size-based rules (majors are the seven largest economies, minors scale with factories). The `GER` default country of the front end and the bookmark list are gone (the first bookmark's default, or none). Results are bit-identical: the pack's 30-day checksum `dcf10a943d946bd5` matches at 1 and 8 threads, and 17 affected real-data tests pass. Left: developer tools only (`crates/query-model/src/eval.rs` scorecard and scenarios, `src/entry/dev_tools.rs` chronicle filters, the CLI default `--country GER`), and test code. Earlier: the starting conscription law comes from the history's law idea, and the starting wars from the histories' `declare_war_on` | None for the engine; a pack that wants its own figures ships `common/start_tables` | S |

<a id="三測試"></a>

## 3. Tests

- Original-data tests are marked with `real-data-tests` (about 1,200 marks in the code on 2026-11-07; the older drafts' figures of about 1,430 marks and about 923 items were counted at different times with different methods; progress is tracked by the number of `real-data-tests` marks).
- Exit condition: after each rule is rewritten as an engine rule (batch E) or replaced with our own content (batch D), the corresponding original-comparison test is rewritten against a test scenario; when the expected values change as a result, record the reason rather than just updating the numbers.
- The synthetic test tools (`testkit`'s grid map) can be kept.
- We need our own "test scenario" content pack to gradually replace the original-data tests. The original-data tests stay during the transition as a behavioural reference.

Effort: L.

<a id="對外用語"></a>

## External wording

Store pages, trailers, README, screenshots and community posts must always follow these rules:

- Do not use trademarks such as Hearts of Iron or Paradox, do not write "like HOI4" or "an HOI4 alternative", and do not imply any affiliation or licence.
- Describe the game with genre terms such as "WWII grand strategy" or "historical grand strategy".
- Do not use original-game screens, icons, music or text as promotional material.

Licensing rules and the list of third-party assets (icons, music, sound effects, fonts) are in [asset licensing](asset-licensing.md).

Source links in internal research documents (for example wiki URLs) and the actual file names of original data do not count as external wording; source links are rewritten in batch E, and the file names go away when the original reading paths are removed.

<a id="四可以直接保留的部分"></a>

## 4. Parts that can be kept as is

- Simulation core: land, naval and air combat, supply, economy, diplomacy, occupation, intelligence, AI, saves, multithreaded scheduling.
- Script interpreter: the `key = value` syntax and the trigger / effect system. The syntax itself is usually not protected, and our own content can keep using it.
- GUI drawing framework, CLI, JSON player interface, validation and build tools.
- Engine rules from 2026-10-25 onward.

<a id="五順序"></a>

## 5. Order

| Batch | Content | Prerequisites |
| --- | --- | --- |
| A: legal cleanup | Replace the reverse-engineered modifier table, delete executable addresses and quotations of original text, rename | — |
| B: content-pack format | Decouple the data root from `game-data`; define the content-pack structure and validation tools; CI builds and runs the release build in an environment without `game-data` | Decisions 1, 3 |
| B2: minimal playable version | A self-made scenario of about 3–5 countries and 50–100 provinces with our own content and UI, playable from start to finish; validate the whole content-pack, UI and AI path before investing in C and D | B, front-end steps 1–3 |
| C: map generation | Generate provinces, terrain, rivers and regions. Before starting, confirm data sources and licences: Natural Earth is mainly modern borders without 1936 borders or railways, and some historical-border datasets are non-commercial only | B2, source confirmation |
| D1: units, technology, economy and buildings | Does not depend on the map, can start early | B |
| D2: countries, politics, focuses, events, decisions | Depends on the map and the country list; get a short legal consultation before starting | C, D1 |
| E: review of statically verified rules | **Done (2026-11-28)**: all 18 rules in [static-rules-inventory.md](static-rules-inventory.md) are engine rules | Can run in parallel with D |
| AI: AI content and tuning | Retune the AI after the map and rules are replaced, together with batch E's local long-game comparisons | D2 |
| F: our own UI | Front-end steps 1–3 can run in parallel with B; B is needed only from step 4 on | B (from step 4) |
| G: art and audio | Last | F |
| H: pre-release | Formal lawyer review, store page, platform requirements | All |

After batches A to F and the AI batch are done, there is a version that contains no original-game content and is fully playable with placeholder graphics.

<a id="map-data-sources"></a>

### Map data sources (licence check 2026-12-03)

User decision 2026-12-03: rebuild the map from present-day real-world open data, keep the game content mostly as it is, and replace the art. First licence round (web check of each project's own terms; the rows marked "confirm" still need the licence text read before use):

| Use | Dataset | Licence | Verdict |
| --- | --- | --- | --- |
| Coast, lakes, rivers, admin-1 regions, populated places | Natural Earth 10m | Public domain | Usable. Admin-1 granularity varies widely by country, so provinces are merged and split to an even density. Railways cover North America only |
| Elevation and bathymetry | ETOPO 2022 (NOAA) | CC0 | Usable |
| Elevation (alternative) | Copernicus DEM GLO-90 | Copernicus DEM licence, free | Usable; recipients must be told when redistributing (confirm the commercial clause) |
| Land cover for terrain | ESA WorldCover 10m | CC BY 4.0 | Usable with the credit line; commercial promotion needs the layout approved (confirm) |
| Rivers | HydroRIVERS | Free incl. commercial (v1); CC BY 4.0 (v2) | Usable with credit (confirm the version's licence file) |
| Finer admin regions | geoBoundaries gbOpen | Per boundary (CC0, CC BY, ODbL, CC BY-SA) | Only boundaries marked CC0 or CC BY; never gbAuthoritative or gbHumanitarian |
| 1936 borders | OpenHistoricalMap | CC0 by default; some relations CC BY 4.0 | Usable (user decision 2026-12-10): CC0 and CC BY 4.0, the latter with attribution in the pack's `CREDITS-open-data.txt` and the game's credits; skip features tagged with another `license`, including the ambiguous "CCO 4.0" |
| City populations around 1936, founding dates | Wikidata (statements P1082 with date P585, P571) | CC0 | Usable (2026-12-10, `fetch_cities_1936.py`); read once through the public query service and committed as a snapshot (`scripts/map_gen/data/wikidata_cities_1936.tsv`; the pipeline needs no network). Only the numbers and dates are used, never labels or descriptions as text |
| Spanish railways 1848–2023 | CORA dataset | CC BY 4.0 | Usable with credit |
| Streets, railways | OpenStreetMap | ODbL | Avoid for shipped data: derived province or rail data would be a derivative database under ODbL |
| Historical borders | historical-basemaps | GPL-3.0 (confirm) | Avoid (copyleft) |
| Admin regions | GADM | Non-commercial | Not usable |
| Historical borders 1886–2019 | CShapes 2.0 | CC BY-NC (-SA) | Not usable |

No pan-European historical railway dataset with a clear commercial licence was found; 1936 railways are to be digitised from out-of-copyright maps or drawn by hand. A Western Europe prototype built from Natural Earth is in progress outside the repository (generated files under `target/`).

<a id="decisions"></a>

## Decisions (agreed by the user 2026-11-07)

1. **Product name**: Age of World Wars. The trademark search should be done early, not left to batch H; it is carried out by the user or a lawyer.
2. **Reading original data**: kept during development as a behavioural reference and for tests, and excluded from release builds by a compile switch.
3. **First official scenario**: the 1936–1945 European theatre with about 10 major countries; the batch B2 minimal playable version comes first.
4. **Content syntax**: keep the `key = value` script syntax. Whether the key names and the focus / event structure are too close to the original is checked in the legal consultation before batch D2.
5. **Minor front-end decisions**: element names stay as they are for now and are renamed in the last batch; font Noto Sans TC; base resolution 1920×1080.
6. **Source of the final art**: decided once the number of icons is known.

<a id="文字覆蓋2026-11-07"></a>

## Text overlay (2026-11-07)

Original gameplay and data are untouched; only the brand wording players see is replaced. When the engine reads text, it applies an extra layer of `content/text-overlay/<language>/*.yml` on top of the original (or content-pack) text (it can also be pointed to with the environment variable `AOWW_TEXT_OVERLAY`); the overlay changes only the display and does not change `game-data/`. `python3 scripts/make_text_overlay.py` generates the overlay files from the local original text: it replaces the game name, series name and publisher name (about 139 entries across English and Simplified Chinese, for example menu links, account sign-in, the wiki button and the quit-game prompt) with Age of World Wars. Historical names such as countries, cities and people are not changed. The overlay files contain rewritten original sentences, so they are excluded by `.gitignore` and not committed to the repository. Not yet covered: other languages (only english and simp_chinese are handled), brand wording inside images and music, and the content packs' own text (already self-written).

The main menu additionally removes (`REMOVE_ONLINE_ELEMENTS` in `src/gpu/frontend.rs`): the publisher logo (`pdx_int_logo`), the achievements button, the social toggle icons and the DLC ownership list (all DLC count as the base game); account sign-in, community links, forums, the official site, the wiki, subscriptions and the like were already removed before. Only English and Simplified Chinese are handled.

<a id="inventory-2026-12-12"></a>

## Measured inventory (2026-12-12)

Counts of files and bytes under `game-data/` (read-only; the run was a listing, nothing changed) next to what already
replaces them. "Own" means a file the project wrote or generated; "kept" means the engine still reads the original file.

| Area | Original size | Own replacement today | State |
| --- | --- | --- | --- |
| `map/` | 391 files, 152 MB | `target/map-own/pack` from open data (82 countries, 14,853 provinces, 139 MB; rebuilt by `map-pack build`) | replaced for the pack; not the default, the game still starts from `game-data/map` |
| `history/` | 2,058 files (states 1,081; units 609; countries 364), 10 MB | the pack writes states, countries and armies from open data and the project's tables | replaced for the pack; the numbers are approximate (population from memory, unchecked) |
| `common/` rule data | 2,261 files, 69 MB; largest: `units` 297 files, `characters` 233, `ideas` 213, `decisions` 146, `ai_strategy_plans` 128, `military_industrial_organization` 63, `scripted_localisation` 42 files / 24 MB | `content/own/common`: 109 files for the whole pack, 185 KB, a handful per kind (7 for units, 1 each for technologies, focuses, events, decisions, ideas, characters) | kept; own content is a minimal scenario, not a replacement |
| `national_focus` | 81 files, 14 MB | one own file | kept (story content, XL) |
| `events/` | 128 files, 8 MB | one own file | kept (story content, XL) |
| `localisation/` | 2,084 files, 161 MB | `content/own` 157 lines per language, pack names 276 KB, `content/text-overlay` for brand words | kept |
| `interface/` | 711 files, 16 MB (`.gui` / `.gfx`) | `ui/interface` own layouts, own UI default (`--ui own`) | replaced as layout; original `.gfx` icon names still referenced in places |
| `gfx/` | 38,953 files, 4.4 GB (interface 1.35 GB, models 1.7 GB, fonts 1.2 GB, flags 67 MB) | `ui/gfx`, `ui/icons`, `ui/fonts`, listed in `art/licenses.tsv`; placeholders | art is last by decision; original art is not shipped |
| `music/`, `sound/` | deleted from the local `game-data` on 2026-12-12 (user decision; 48 and 39 files, 3 MB) | none; reading the originals was removed | silent |
| root files | `hoi4_rev.txt`, `run_hoi4`, `clausewitz_*.txt`, `launcher-settings.json`, `checksum_manifest.txt` | none | file names go with the original reading path |
| `wiki/`, `tools/`, `tutorial/`, `documentation/` | 2,295 + 9 + 1 + 22 files, 77 MB | none | not part of the rule data; whether the engine reads any of it has not been checked here |

Tests: 1,188 `real-data-tests` marks remain (1,200 on 2026-11-07), so original-data tests are still the reference for
almost every rule. Production code that branches on original tags: `sim/world/start.rs` (23 tag literals, the starting
aircraft, fuel and fleet tables and fallback conscription laws), `history_oob_carriers.rs` (8); the rest of the literals
counted sit in tests and in the `eval`/`headless_batch` tools.

Already done and not repeated here: the modifier table, executable addresses, quoted original text, the 18 statically
verified rules, DLC mounting, audio reading, the product name and the repository names.

**What blocks a release without original content, largest first**
1. Story content: focuses, events, decisions, characters (about 450 files of script) must be written from scratch
   (XL). The own pack has one file of each as a syntax sample.
2. Rule data: units, equipment, technologies, ideas, doctrines, buildings, MIO, special projects, AI strategy (the
   rest of `common/`, about 1,000 files) need own numbers and arrangement (L to XL). The AI reads the original
   `ai_strategy` files, so it needs its own data as well.
3. Localisation of all of the above in two languages (L).
4. Tests: replace the 1,188 original-data tests with tests on an own scenario (L), and make the release build exclude
   the original reading path with a compile switch (decision 2 of the 2026-11-07 list; not built yet).
5. Original tags in the engine: done 2026-12-12 (start tables); developer tools still name them.
6. Art, sound and the remaining `.gfx` references (XL, last by decision).
7. Open-data map as the default, with 1936 units and population checked against sources (M).
