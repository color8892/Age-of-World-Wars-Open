# Map replacement: from the open-data prototype to a map that stands alone

Status (2026-12-11): M1 and M2 are built and batches 1, 4, 5, 6, 7 and 8 are in; batches 2, 3 and 3.1 are partial (3.1: only where OpenHistoricalMap has 1936 units); batches 9
and 10 and M3 are not started (table below). The open-data pipeline of 2026-12-05
(`scripts/map_gen/`) was a validated prototype that still leaned on the original map; this note says what
separated the two, how M1 closed it, and what is left. It is part of the "Map", "Starting history" and
"Country definitions" rows of the [original-dependency list](design-commercial-independence.md).

## Status at a glance (2026-12-11)

| Batch | What | State | Section |
|---|---|---|---|
| M1, M2 | map layer from open data; pack selected by name, one-command rebuild | done | [M1](#m1-result), [M2](#m2-result-the-pack-is-selected-by-name-and-rebuilt-by-one-command-2026-12-11) |
| 1 | 1936 sovereignty | done | [Batch 1](#batch-1-result-1936-sovereignty-2026-12-10) |
| 2 | 1936 borders | partial: owner overrides and seven enclaves; no owner raster | [overrides](#batch-2-partial-result-owner-overrides-2026-12-11), [enclaves](#batch-2-follow-up-enclaves-2026-12-11) |
| 3 | 1936 names and first-level units | names done; 1936 units where OpenHistoricalMap has them (3.1, partial) | [names](#batch-3-partial-result-1936-names-2026-12-11), [Chinese](#batch-33-result-chinese-state-names-2026-12-11) |
| 4 | 1936 railways | done | [Batch 4](#batch-4-result-1936-railways-2026-12-11) |
| 5 | 1936 population | done; table figures approximate | [Batch 5](#batch-5-result-1936-population-2026-12-11) |
| 6, 7, 8 | connectivity, military geography, industry and infrastructure | done | sections below |
| 9 | density, terrain and rivers (map work) | partial: mass-weighted province sizes with railway boost, river-preferring cuts, density report, 1936 urban rule; climate terrain from Koeppen-Geiger | [Batch 9](#batch-9-partial-result-province-density-and-urban-terrain-2026-12-11) |
| 10 | engine-side follow-ups (weather from climate, map extent, state categories as data); each needs approval | not started | plan in `target/validation/map-own/gap-plan.md` |
| M3 | rules and story layer (events, focuses, text; not map work) | not started | [Milestones](#milestones) |

Every build is rebuilt with `python scripts/aoww.py map-pack build --batch NAME` (a new name each time) and checked with
`map-pack validate`. The latest 30-day checksum (1 and 8 threads identical) is `353a6c4ae2ce82a4`; the receipts per
batch are under `target/validation/`.

## What exists

`scripts/map_gen/` builds, from NOAA ETOPO 2022, Natural Earth 10m and OpenHistoricalMap 1936 (CC0), a
global map of about 14,200 provinces, 1,246 own states, 304 strategic regions, 4,421 railway lines, 699
supply nodes and 13 render textures. The output (`target/map-proto/data-global-own`, 580 MB; the standalone pack is 143 MB since M2) was loaded,
simulated for 30 and 365 days and checked for 1/8-thread determinism on 2026-12-05. It is not committed and
nothing selects it by default; the game and every test still read `game-data/map`.

## What came from the original map

Found by reading the scripts (2026-12-10); these were the reasons the 2026-12-05 output was not independent.
The legacy path (`global_stage1.py` without `--own`, then `global_stage3.py`) still works this way and is kept
for comparison:

1. **Projection.** `global_stage1.py` fits the lon/lat to pixel mapping on the original victory-point cities
   and reads the original `provinces.bmp`, `definition.csv`, `history/states` and victory-point names.
2. **Sea.** `global_stage2.py` reuses the original sea provinces (3,119 of 3,133) and their pixels from the
   original `provinces.bmp`; sea strategic regions come with them. Land counts per continent are calibrated
   on the original definition.
3. **Rivers.** `build_rivers.py` takes the 256-entry palette from the original `rivers.bmp`.
4. **Base data.** `global_stage3.py` (not in the repository until 2026-12-10) copies `game-data` and then
   remaps the original content onto the new ids: 937 script files and about 46,000 id references in
   events, focuses and decisions. The result runs only with the original `common/`, `events/` and text.
5. **Lost pieces.** Several map_gen tools in the repository differ from the copies under
   `target/map-proto/tools`; `fix_global_rails.py` was a one-off and is not kept.

## Milestones

**M1: map layer from open data alone.** A generator that reads no file of `game-data`: its own projection
(the engine's shader mapping), its own sea provinces and strategic regions (from ETOPO bathymetry and
ocean extents), its own rivers palette, its own supply areas, adjacency rules and building positions. The
output is the map layer only: `map/` plus the state, country and orders-of-battle histories. Done when the
generator runs on a machine without `game-data`, and the layer loads and runs 365 days at 1 and 8 threads
with identical checksums.

**M2: the layer as a pack the engine mounts.** Output laid out as a content pack (`pack.txt`, `source =
own`) so the engine selects it by configuration, with a small script that rebuilds it. Decide where the
generated files live (regenerate on demand, or a separate data repository; 580 MB is too large for this
one).

**M3: the rule and story layers on top.** Own rules, events, focuses and text written against the new state
ids; until then a development-only remap of the original content (today's `global_stage3`) lets the new map
be played. This is the part that completes independence for the other rows of the dependency list, and it
is not map work.

<a id="m1-result"></a>

## M1 result (2026-12-10)

`python -I scripts/map_gen/run_own_pipeline.py` runs the independent path end to end in about 2.5 minutes
and writes `target/map-own/pack` (48 MB, regenerable, not committed). Each stage runs under a Python audit
hook that aborts on any open, listing or copy under `game-data/`; the run passed, and a second run gave a
byte-identical pack. Inputs: Natural Earth 10m, NOAA ETOPO 2022, the cached OpenHistoricalMap 1936 CC0
extracts under `target/map-data/`, and the rules of the own pack `content/own`.

What changed against the 2026-12-05 path:

| Item | Before | Now (engine rule or design choice) |
| --- | --- | --- |
| Projection | fitted on the original cities, Americas shifted | the engine's own shader mapping, no shift (`global_stage1.py --own`) |
| Sea | original sea provinces | own: seeds every 40 px within 100 px of land and every 80 px beyond, filled breadth-first; 3,170 provinces |
| Rivers palette | read from the original `rivers.bmp` | the format's index values written as constants |
| Base data | copy of `game-data` with ids remapped | `build_standalone_pack.py` writes map, states, countries and armies over a copy of `content/own` |
| Owners | OHM where CC0, else the original owners | OHM where CC0; else the OHM owner most common in the same present-day country when it covers at least half of it; else the 1936 union (USSR, Yugoslavia, Czechoslovakia); else the present-day code |
| Strategic regions | original | land states and sea provinces grouped on 200 px and 300 px grids; 324 regions |
| Supply and railways | built on the remapped original states | supply node at every country capital and every state with at least 300,000 manpower (1,092); railways rebuilt on the new map (4,585 lines, 0 broken hops) |
| Industry | conserved from the original | placeholder: 1 arms and 2 civilian factories in each capital state, infrastructure 2 everywhere |

Result: 14,263 provinces (10,187 land, 906 lakes, 3,170 sea), 1,247 states, 168 countries (82 since batch 1), 336 starting
divisions. The engine loads it with 0 parser warnings; 30-day and 365-day runs give identical checksums at 1
and 8 threads. Evidence: `target/validation/map-own/receipt.md`.

### M1: what was not finished when it was declared done

M1's test (no read of `game-data/`, loads, 365 days identical at 1 and 8 threads) passed, but the scouting for
M2 (2026-12-11) found that "independent" was only half proven. These are closed in M2, below:

- A clean machine could not rebuild: nothing in the repository produced `ohm-1936-railways.geojson` (stage 9
  read it with no check) and nothing downloaded Natural Earth or ETOPO. Closed by the input lock and
  `fetch_inputs.py` (see M2 result), except that the OHM extracts still have to be archived by the user.
- The render textures came from a script that wrote into the legacy prototype tree and took its terrain palette
  from the original game's file. Closed: the stage writes into the pack with an own palette.
- The audit hook missed `\\?\` paths, links, `shutil.copy2` and subprocesses, and the network could be reached
  by `curl` on a cache miss. Closed: hardened hook, offline mode, a test of the hook.
- Nobody had rendered the pack on a GPU. Done in M2 (below).
- Still open: `global_stage1.py:380` (the legacy path, not `--own`) reads original victory-point names; a
  second-run byte comparison existed only for M1, now it is part of every `map-pack build --twice`.

## Batch 1 result: 1936 sovereignty (2026-12-10)

Decisions of the user (2026-12-10): use the OpenHistoricalMap polygons under CC BY 4.0 with attribution (L1);
colonies, protectorates and mandates fold into their metropole except the administrations that acted
separately (D1). Defaults taken where the user has not yet answered, each one an edit in one file:
Newfoundland and the dominions keep their own tags (D2), the small sovereigns (Monaco, San Marino, the
Vatican, Liechtenstein, Andorra) and Tangier have registry rows (D3), the Chinese regional regimes are folded
into China and Tibet keeps the present-day boundary until Batch 2 (D4), the tag codes stay the placeholder
convention of `sovereignty_1936.py` (D7).

- `sovereignty_1936.py` is the registry: 86 tags with English and Chinese names, adjectives and the 1936
  capital's coordinates; a table from OHM polity names and one from present-day country codes to tags. The
  build stops on an unmapped polity, an unmapped country code or a tag without a row, so no modern country
  can slip in.
- `fetch_ohm_1936.py` accepts CC0 and CC BY 4.0 (any spelling) and rejects everything else, including the
  ambiguous "CCO 4.0" (nine relations, which the country table covers). It writes the credits for the CC BY
  relations; the pack carries them in `CREDITS-open-data.txt` with the Natural Earth and NOAA lines.
- OHM now matches 9,851 of 10,187 land provinces (96.7%, was 50.5%); 310 provinces come from the country
  table and 26 scattered islands take the nearest owner.
- A state never has two owners: 59 mixed states were split (1,309 states); a capital is the owned province
  nearest the registry coordinates and all 82 countries have one within 150 px.
- Result: 82 countries, none of them a present-day successor state (Israel, the UAE, Ghana, Vietnam and the
  like are gone; Iran and Peru no longer share a tag). Poland has 107 provinces with its eastern borderlands
  and Danzig exists; Finland holds Karelia and Petsamo; Ethiopia, Manchukuo, Tuva and the Irish Free State
  are present. The four smallest registry rows (Monaco, San Marino, the Vatican, Tangier) have no province of
  their own at this resolution and so no country.
- Checked: guarded pipeline PASS, `validate-pack` 0 warnings, 30-day bench identical at 1 and 8 threads
  (`1e11b1c3e15422bf`).

## Batch 6 result: connectivity and strategic regions (2026-12-10)

The map now has links and barriers, not only provinces and borders. Everything below is geography fact or an
engine rule of our own; no row, count or name is taken from the original.

- **Topology** (`topology_1936.py`, data in `data/straits_1936.json`), applied to the province raster before the
  pack is written. Stage 1 also writes which Natural Earth polygon covers each pixel. Where two islands touch
  after rasterising, directly or through islets, the contact becomes sea (2,220 pixels in 250 places), except the
  fixed links of 1936 (the Johor causeway, the Little Belt bridge). The Bosporus, the Dardanelles and the Kerch
  Strait, narrower than a pixel, are opened by a one-pixel channel through the least land between two sea
  points (6, 5 and 1 pixels), so the Black Sea, the Sea of Marmara and the Sea of Azov join the oceans. A
  province in several pieces keeps its largest piece; every other piece of 8 pixels or more becomes a province of
  the same state (589 new ones, 14,852 provinces in all), smaller pieces join their neighbour.
- **Sea crossings** (`build_adjacencies.py`): two land provinces on different landmasses whose coasts are at
  most 25 km apart (distance between pixel centres) get a `sea` row, at most two per pair of landmasses, 12 px
  apart. 683 rows join 886 landmasses into 369. Dover (about 29 km), Taiwan, Cyprus, Crete and the Bering
  Strait stay naval; Sicily, Sardinia and Corsica, the Danish islands, Hokkaido, Sumatra and Java, Sri Lanka and
  Hainan are linked.
- **Canals and strait rules**: Suez, Panama and Kiel are rows between their two sea provinces with a named
  rule; the Turkish Straits and the Kerch Strait carry a rule on the edge of their carved channel. A rule is
  open to everyone in peace and closed to a country at war with the controller of its `required_provinces`
  (the provinces the canal runs through or the strait borders), written to `map/adjacency_rules.txt`. Gibraltar,
  the Danish straits, Hormuz, Bab-el-Mandeb and Malacca have no rule yet: they are several edges wide and need a
  cut-set, not one row.
- **Impassable borders**: two land provinces whose shared border has a 10th-percentile ETOPO height of at least
  3,000 m and lies at least 1,500 m above the lower province's median are impassable, unless a 1936 railway crosses
  the border or a named pass lies on it (Khyber, Bolan, Nathu La, Karakoram, Shipki La, Uspallata). 72 borders:
  Tian Shan, Pamir, Karakoram, Kunlun, the Himalaya and the Andes.
- **Strategic regions** (`regions_1936.py`, seas in `data/seas_1936.json`): 447 regions, 309 land and 138 sea.
  A named sea or ocean basin seeds each sea region and sea provinces join the seed that reaches them first over
  the sea graph, so a sea region is always water-connected; regions over 45 provinces split into compass parts.
  Land regions are components of one owner: small ones merge into the nearest component within 300 px, large
  ones split into parts of about 60 provinces; the name is the state of the central province. Lakes and
  enclosed sea pockets join the nearest land region. Every province is in exactly one region, no name repeats and
  none is of the form "Region n".
- Checked: guarded pipeline PASS (no access to `game-data`), `validate-pack` 0 warnings, 30-day bench
  `f9d64329f79b314b` and 365-day dynamic-war bench `ee489d441dc82e60`, each identical at 1 and 8 threads.

## Batch 7 result: military geography (2026-12-10)

Victory points, ports, air bases, forts, demilitarised zones and supply nodes now exist, and every rule is our own.
The places are history and geography; every level and every count below is our own tier, tuned only to the order
of magnitude of the original's totals, never to its per-province or per-country values.

- **1936 city table** (`fetch_cities_1936.py`, Natural Earth populated places plus Wikidata, both public
  domain or CC0, cached under `target/map-data`). Wikidata holds few figures for 1936 itself (723 cities), so the
  rest is estimated: from a figure of 1950 to 1989 times the median 1936/later ratio of the same UN subregion
  (797), from the Natural Earth 1950 figure times the regional ratio (393), or from the present-day city-proper
  figure times the regional ratio, never above 300,000 (4,077). 5,999 cities, 271 founded after 1936 left out.
  Tokyo 6.6 million, Paris 4.7, Shanghai 3.6, Stuttgart 0.48 and Lagos 0.13 are the kind of figures it gives; they
  are estimates for ranking cities, not statistics.
- **Victory points** (`military_1936.py`): a province whose cities hold 100,000 or more gets
  round(3 * sqrt(population / 100,000)) points, at most 30; every state also gets 1 at its largest town; a
  capital province gets the larger of its own value + 5 and the highest other value of its country + 1, which is
  how the engine picks a capital (the highest-value province). 5,171 points in 1,660 provinces, 1,302 of them
  worth 1 to 4; all 82 capitals are the unique maximum of their country.
- **Ports**: a coastal province (or the nearest coastal province of the same state within 60 px for a river
  port) with a city of 40,000 or more gets a naval base of level 1 to 6 by size; 99 historic fleet bases
  (`data/military_1936.json`, level 3 to 8, 97 placed) raise it; every landmass of one owner with two provinces or more has at
  least one. 663 bases (levels 1 to 8: 273, 173, 81, 65, 35, 18, 13, 5). A base whose province belongs to
  another country than the data names is skipped and reported (Ryojun and Gdynia, where the border geometry of
  Batch 2 is still approximate).
- **Air bases**: a state with a city of 500,000 or more gets level 1 to 3, a capital state at least 2, plus 17
  airfields of the data file; one per state, placed at the city or airfield in `map/buildings.txt`. 171 states.
- **Forts**: land forts by polyline (the Maginot Line and its Rhine front and Alpine line, Liège and Eben-Emael,
  Namur and Antwerp, light Czechoslovak border works, the Stalin Line and the Soviet Far East regions, the early
  Vallo Alpino, the Wufu and Xicheng lines): 80 provinces, levels 1 to 4. Not yet built in 1936 and so absent: the
  Siegfried Line, the Metaxas Line, the Yugoslav Rupnik Line. 41 coastal forts at the fortified ports and straits.
- **Demilitarised zones**: the Rhineland (3 states), Åland (1) and the Turkish Straits (1), by the share of a
  state's provinces inside a polygon. The state is the unit, so the zone is coarser than the history.
- **Supply nodes**: capitals, then provinces worth 3 or more points while no node of the same owner is within
  55 px, then one for each state with no node within 90 px and one for each landmass of two provinces or more.
  666 nodes, one per 16.2 land provinces (was 1,105 by state manpower); the rail builder connects 580 of them to
  the railways and builds spurs to the rest.
- **War at the start**: Italy at war with Ethiopia (`declare_war_on` in the Italian history). The engine's state
  history has no start-date controller, so Italian-held Tigray cannot be represented; the war is declared and the
  fighting begins from the borders.
- **Building definitions**: the pack's own `common/buildings/01_military.txt` defines `naval_base`, `air_base`,
  `bunker`, `coastal_bunker`, `dockyard` and `supply_node` (our own costs and caps); `content/own` is untouched.
- Checked: guarded pipeline PASS (no access to `game-data`), `validate-pack` 0 warnings, 30-day bench
  `37a74aaae48fbeca` at 1 and 8 threads, and 365-day dynamic-war bench `39434d35b5e42fe2`, each identical at 1 and 8 threads.

## Batch 8 result: starting industry and infrastructure (2026-12-10)

Factories, dockyards, state categories and infrastructure now follow the 1936 world instead of a capital
placeholder. Again every number is our own rule, tuned only to the order of magnitude of a plausible world
(about 1,100 factories), never to any game's per-country or per-state values.

- **Country totals** (`economy_1936.py`, table `data/industry_1936.csv`): a country gets
  1,100 * sqrt(share) / sum(sqrt(share)) factories, at least 3. The share is its part of world manufacturing output
  around 1938. The seven largest follow rounded published estimates (Bairoch 1982); every other row is marked
  "own estimate" in the file and is to be replaced by the League of Nations tables when they are digitised. The
  square root is our own choice to keep the United States from taking a third of the world. A military fraction per
  country (0.10 to 0.45, higher for the rearming powers) splits civilian from military factories.
- **Inside a country**: to home states only (the present-day countries listed in `HOME_A3` are home; the folded
  colonies of the British, French, Portuguese, Italian, Spanish, Danish, Dutch, Belgian, American, Australian,
  South African and New Zealand empires get none, 238 states in all; Korea and Taiwan count as home for Japan), in
  proportion to urban population plus a tenth of the manpower, at most 14 per state, by largest remainder.
  Result: 783 civilian and 303 military factories; largest USA 107, Germany 72, United Kingdom 65, Soviet Union 60,
  France 42, Japan 39, China 35, Italy 33.
- **Dockyards**: a fifth of a country's factories, if it holds a naval base of level 4 or more (one if level 3 and
  at least 6 factories), in the states with the most port levels, at most 6 per state: 171.
- **State categories**: the engine's fixed names, chosen by the largest city (2.5 million and up: megalopolis,
  1.2 million: metropolis, 600,000: large city, 250,000: city, 100,000: large town, 30,000: town, 5,000: rural,
  otherwise pastoral) and never fewer slots than the state's buildings need plus one. 415 pastoral, 235 rural,
  267 towns and 195 large towns, 103 cities and 94 larger. The engine's slot table stays the original's until
  Batch 10 (state categories are still blocked by it).
- **Infrastructure** (`build_economy_1936.py`, after the railways): a province on a railway of level 1, 2 or 3 and
  up counts 1/3, 2/3 or 1 of cover; the state's level is 1 + round(6 * cover), at most 5. 428 states at level 1,
  256, 205, 176 and 245 at level 5.
- **Not done**: resources (the sources are the Minerals Yearbook and USGS deposits; the own content has no
  consumers of resources yet, so they would have no effect) and per-state industry from census tables.
- Checked: guarded pipeline PASS, `validate-pack` 0 warnings, 30-day bench `17f9300e9e820da6` at 1 and 8 threads,
  and 365-day dynamic-war bench `5d7c704a1f301e2c`, each identical at 1 and 8 threads.

Known gaps, next to close (the user's direction of 2026-12-10: close to 1936 history first, then to the
original game's scale, without copying its creative choices):

- Geometry still follows present-day admin units, so a few borders are only approximately 1936: Tibet's
  east, the Polish Corridor and Gdynia, Spanish Morocco and Tangier, Hatay, the Saar, Kwantung (Batch 2).
- Many one-pixel islets inside archipelagos stay fused because no sea pixel is next to them; they are not
  strategic. Italian-held Tigray at the start needs a start-date controller, which the state history lacks.
- Resources are still placeholders, the industry shares outside the seven largest economies are our own
  estimates, and state names are present-day admin-1 names (Batches 3, 5, 8). State categories keep the engine's
  fixed slot table until Batch 10.
- The full plan, with sources, licences and validation per batch, is kept in `target/validation/map-own/gap-plan.md`.

Not covered here: art for the map (the 13 render textures are generated; the unit and building models
are separate art work), country names and flags, 1936 railways beyond the sourced data, and the licence
confirmations still marked "confirm" in the dependency list.

## M2 result: the pack is selected by name and rebuilt by one command (2026-12-11)

**Decision (where the files live).** The pack is regenerated on demand and never committed; there is no data
repository. The old "580 MB" figure was the 2026-12-05 prototype. Today the pack is 2,123 files, 142.7 MB raw
(of which 107 MB are render textures, about 25 MB compressed). The inputs are the real size driver (907 MB under
`target/map-data`), so they are pinned by hash in `scripts/map_gen/inputs.lock.tsv`. A built pack is installed to
`%LOCALAPPDATA%\AgeOfWorldWars\packs\open_map_1936` (or `AOWW_PACKS_DIR`). Publishing a zip as a release asset
is possible later and is the user's decision.

**Selecting a pack.** `--pack NAME`, `AOWW_PACK` or the settings key `pack` (play only); `--game DIR` and
`AOWW_DATA_DIR` still take a directory. Order, lookup roots, the start-up line and `aoww packs` are in
[data](data.md#packaging). The own-pack fingerprint now classifies `map/heightmap.bmp`, `terrain.bmp`,
`world_normal.bmp`, `trees.bmp`, `cities.bmp`, `cities.txt`, `unitstacks.txt` and `map/terrain/**` as cosmetic, so
a texture change does not invalidate saves. `validate-pack --gpu` requires the render files and checks the
scalar maps against the province raster. `shot-batch` ignored `--ui` before (it chose the original layout, which
an own pack lacks); fixed. The validation scripts also remove `AOWW_PACK` and `AOWW_PACKS_DIR` for runs without
data, like `AOWW_DATA_DIR`.

**Rebuilding.** `python scripts/aoww.py map-pack build|status|validate|install|check`:

| Step | What it does |
| --- | --- |
| `build` | verifies the inputs against the lock first (fails early with the missing list), runs the guarded pipeline offline into a staging tree named from the generator hash, writes `target/map-own/pack.manifest.json` (outside the pack, so the pack stays byte-identical), and promotes by rename only on success; `--twice` builds again and requires byte-identical trees |
| `status` | MISSING, CURRENT, STALE_GENERATOR, STALE_INPUTS, PACK_MODIFIED or NO_MANIFEST |
| `validate` | engine `validate-pack` plus the 30-day bench at 1 and 8 threads, compared with `scripts/map_pack_baseline.json` keyed by pack hash |
| `install` | copies to the packs directory through `NAME.tmp` and a rename; refuses a stale or modified pack |

The pipeline runner now refuses process spawning and sockets in offline mode and checks `\\?\` prefixes, links,
`shutil.copy2` and more (the hook still cannot see `os.stat` or existence probes: CPython raises no event).
Inputs: `inputs.lock.tsv` lists 16 raw inputs with size, SHA-256, URL, licence and date; `fetch_inputs.py verify`
(no network, 3 s), `download` (Natural Earth and ETOPO), `refresh-ohm`, `refresh-wikidata`. The Wikidata snapshot
(CC0, populations and dates only) is committed as `scripts/map_gen/data/wikidata_cities_1936.tsv`, so the city
table needs no network; its output is byte-identical to the live-built one. `fetch_ohm_railways.py` is the missing
railway producer; it was **not** run against the live service, and the pinned railway file (96 MB) came from a
one-off script that was not kept. The five OHM extracts (275 MB) cannot be recreated byte for byte from the
network (they come from two database epochs), so a clean machine passes `verify` only if they are archived by the
user, for example as a release asset.

**The pack itself.** `pack.txt` gained static `description`, `licence`, `credits_file` and `generator` keys (no
volatile data: it is in the simulation digest). `CREDITS-open-data.txt` covers every dataset read. Localisation
now has victory-point names (Natural Earth names, public domain, not Wikidata labels), party, terrain, building
and bookmark keys; there is a 1936 bookmark so `play` without `--country` can start. Render textures are written
by the pipeline (`build_render_textures.py --pack`, 16 s, derived from the final province raster so carved
straits are water), with our own terrain palette (`terrain_palette.py`) and `common/terrain/00_terrain.txt`;
`build_unitstacks.py` puts counters on the terrain height. `trees.bmp` and `cities.bmp` are not generated (no
models). The fonts gained the 42 missing glyphs (38 CJK, 4 Latin).

**Evidence** (`target/validation/m2*`, `m2-build`): `map-pack build --twice` PASS in 463.8 s, second build
byte-identical, pack sha256 `324c39dccaaee314fdb838284fe99a36cc83d51130e7fcbe2e7b6f06c5ab01bf`; `validate-pack
--gpu`: 1,646 scripts, 0 warnings, render files complete; `--pack open_map_1936` from a scratch packs directory
resolves and prints its origin, an unknown name fails with the searched directories; 30-day bench
`17f9300e9e820da6` at 1 and 8 threads (unchanged from batch 8: the sim does not read the new files); `aoww shot`
on the pack opens a window on the RTX 3050 and draws the map with relief, rivers, borders and country names
(2 ms a frame at 1920x1080, `target/validation/m2/shot-ger.png`). Rust: 12 selection tests, 3 mount tests, 5 app
tests; Python: 91 wrapper tests, `check` PASS.

**Not done or not proven.**
- Five Latin letters still have no glyph (Ł Ş ş ə ṇ: Polish, Azerbaijani and Sri Lankan names), and the
  Traditional-character names sit in the `simp_chinese` folder while the UI strings are Simplified (fixed 2026-12-11, see below).
- Cross-machine reproducibility is unproven (Pillow 13.0.0 here against a 12.3.0 pin; `.gitattributes` has no
  `*.tsv` rule). `content/own` is copied verbatim, so CRLF checkouts change pack bytes unless normalised.
- Natural Earth's LICENSE lists a few third-party "Releases" notices limiting use to world base maps; a lawyer
  review of the licence set is still open (dependency list, batch H). The in-game credits screen does not show
  `CREDITS-open-data.txt` yet.
- No gameplay terrain modifiers exist (an empty categories block): a game-design decision.
- `src/gpu/app_overlay_hud.rs:49` builds the unit-anchor nudge tool from (x, height) instead of (x, z); it shows
  only in a developer overlay now that unit stacks have real heights.
- Not run: the 1100-day run, desktop acceptance, `play` interactively (the screenshot used `shot`).

## Batch 2 (partial) result: owner overrides (2026-12-11)

Probing the 1936 owners at 50 border spots showed that OpenHistoricalMap already gives the right owner at most
(Danzig, Vilnius, Brest, Vyborg, Petsamo, Memel, Hatay under France, Chamdo under Tibet). The wrong ones were
leased or protectorate land. `scripts/map_gen/data/owner_overrides_1936.csv` now holds own boxes applied after
the OHM and country-table steps: Kwantung Leased Territory goes to Japan (1 province) and Macau to Portugal
(1 province). Pack sha256 `bc85192d...77d6be`, 30-day bench `1c0426fb423e7879` at 1 and 8 threads (new baseline;
the owner change moves it).

Not done, because a province centre test cannot express them and the geometry would have to follow the owner
line (plan items 2.1-2.2): Spanish Morocco and Tangier (one province, Tanger-Tetouan, spans the French and
Spanish zones), Ifni and Cape Juby, Goa, Daman, Diu and Pondicherry (inside Indian provinces), the Panama Canal
Zone, the Polish-Soviet 1936 line where it cuts through a province, and the Saar. Those need an owner raster
before province splitting.

## Batch 3 (partial) result: 1936 names (2026-12-11)

`scripts/map_gen/data/names_1936.csv` (own table of facts: renamings and foundation dates) now turns the Natural
Earth names into their 1 January 1936 form before they are shown: 45 region renames (Indian presidencies, Polish
voivodeships, Soviet oblasts, Brazilian and Chinese units created later), 85 city renames with Simplified Chinese
forms (Leningrad, Peiping, Bombay, Lwów, Danzig, Königsberg and so on) and 30 towns that did not exist yet,
which are dropped from state and victory-point names. The build stops if a state or place name contains one of
17 listed anachronisms (Nunavut, Telangana, Kaliningrad, Iqaluit, Prudhoe Bay and the rest of the plan's
blacklist). Pack sha256 `0f5b0ac2...4ff0c`; the simulation checksum of the 30-day bench is unchanged by names
(`1c0426fb423e7879` at 1 and 8 threads).

Not done: the states are still built from present-day first-level units (plan 3.1), so state borders inside India,
Africa and the Balkans are not 1936 units, only renamed; Simplified Chinese state names are still English (3.3);
the table covers the names that appear, not every Natural Earth city in the world, and was chosen by reading the
generated list, so a name outside it can still be present-day. One known oddity: the Polish `Wilno` state is
suffixed `Šiauliai`, because Natural Earth's Vilnius county reaches that city.

## Batch 3.3 result: Chinese state names (2026-12-11)

State, strategic-region and island names now have a Simplified Chinese form: the unit comes from Natural Earth's
`name_zh` (admin-1, public domain), the city from the populated-places `NAME_ZH` or the 1936 table
(`names_1936.csv`), the qualifier from a Simplified compass or the country's Chinese name (`chinese_state_name`
in `build_standalone_pack.py`, tested), and eight names Natural Earth lacks from our own `ZH_EXTRA`. Coverage:
all 1,310 state names have a Chinese form (the build reports any that fall back to English; 174 did before
the populated-places lookup, 7 before `ZH_EXTRA`). The compass words of sea and land regions were Traditional
forms and are now Simplified. The Traditional atlases gained the new characters (3,485 glyphs); the pack text
still contains 88 ideographs that exist only in Traditional form (Natural Earth city names), so that file name
`simp_chinese` is still a misnomer. Eleven characters have no glyph in any atlas (nine Latin letters and the
Simplified 枣 and 潍, which need Noto Sans SC, not installed here). Pack sha256 `3d4398b5...43349`, simulation
checksum unchanged (`1c0426fb423e7879`).

## Batch 4 result: 1936 railways (2026-12-11)

`build_open_railways.py` no longer lets present-day data or invented links stand in for 1936 track:
- **Dated mask.** `data/rail_not_before_1936.json` lists 13 corridors that opened after 1 January 1936 (Qinghai-Tibet,
  Lanzhou-Urumqi-Kashgar, Tianshui-Lanzhou, Chengdu-Chongqing, Trans-Mongolian, BAM, Pechora, Dammam-Riyadh,
  TAZARA, Trans-Gabon, Mauritania, Pilbara, Quebec North Shore) as our own lon/lat boxes with the opening year.
  Natural Earth vertices inside a box are not traced (about 30,000 vertices); OpenHistoricalMap and the
  curated trunks are not masked.
- **Trunks.** Tabriz-Tehran, the Aswan-Wadi Halfa link, Aleppo-Mosul, the Transandine to Santiago and the Zhegan line
  beyond Hangzhou are gone; the Hejaz line ends at Ma'an; Benghazi and Tripoli local lines are added (one
  waypoint, Benghazi, was not found in Natural Earth and is reported as missed).
- **No invented track.** The spur, island-link and component-bridging step is removed, so supply nodes and ports may
  stand off the rail (400 required nodes are off rail; 338 of 669 supply nodes and 500 of 663 coastal naval
  bases are on it). Natural Earth alone now supports only level 1; levels 2-4 come from OHM attributes and the trunks.
- **Checks that stop the build:** no rail in Lhasa, Urumqi, Ulaanbaatar, Vorkuta, Riyadh or Kabul; Moscow-Vladivostok,
  Berlin-Moscow, Cape Town-Bulawayo, Shenyang-Busan and Philadelphia-San Francisco are in one rail component.

Pack sha256 `250ae0b4...74337`; the second build was byte-identical; the 30-day checksum is `cfe909503d164bef` at
1 and 8 threads (railways change supply, so it moved from `1c0426fb423e7879`).

Limits: New York City is off rail, because its province is an island piece that only the adjacency file (written
after this stage, and itself reading the railways) joins to the mainland; the plan's New York-San Francisco check
uses Philadelphia for that reason. The masks are rough boxes, so a few 1936 lines inside a box (and short
post-1936 branches outside one) are misjudged; the OHM extract remains the only dated source, and Natural Earth's
own lines have no opening dates. Rail coverage is 42% of land provinces; the original game's figures were not used.

## Batch 5 result: 1936 population (2026-12-11)

State `manpower` is the state's population. It comes from `scripts/map_gen/data/population_1936.csv` (211 rows keyed by
owner tag and present-day country code, `*` = the owner's other groups) and is split over the group's states by largest
remainder, so every row's total is exact (world 2,114,854,000).

Engine rule for the split inside a group (revised after the first build): the 1936 city estimates count as absolute
numbers, scaled down only when they would exceed 60% of the group's people; the remainder is spread over the land by
habitability (terrain, true area by cos latitude, a latitude step table, Europe shifted 8 degrees south for the Atlantic's
warmth). At least 1,000 people per state, except where the remainder is smaller. Pack sha256 `cfe201fc...b3173`; the
30-day checksum is `43d3c202118ec478` (identical at 1 and 8 threads).

**The table is approximate.** The figures were written from memory of the 1930-41 censuses and the League of Nations
yearbook, not looked up row by row. Maddison and UN 1950 were not read, so no CC BY attribution was added.

**Plan checks, current state.** Alaska 0.31 million (real about 60,000), Northwest Territories plus Yukon 90,000 (real
about 14,000), Siberia and the Far East 14.5% of the Soviet Union (real about 8-10%); first build was 2.0 million, 417,000
and 26%. The remaining excess comes from the 1936 city table: fast-growing places are scaled back from later censuses
(Anchorage 83,000 against about 3,500 in 1936). A boom-town cap for places founded after 1880 was tried and rejected: it
cut 316 cities, including Kobe and Kawasaki by 80%, because the inception data is unreliable. Fixing it needs a curated
override list of 1936 city figures. Six states fall under 1,000 people (Greenland, remainder too small); Greenland itself
was not checked against the plan.

### City overrides (2026-12-11)

`scripts/map_gen/data/city_overrides_1936.csv` holds 40 approximate 1936 figures (Alaska, Yukon, northern and Siberian
towns, Greenland) that replace the generic estimate; `how` reads `override`. They are rounded from memory, not looked
up one by one. Result: Alaska 227,000, Northwest Territories plus Yukon 76,000, Siberia and Far East 14.3% of the Soviet
Union; pack sha256 `3307685b...bc9b0`, 30-day checksum `61827cfd3adfa0b9` (identical at 1 and 8 threads). What is left
is the land-spread term (a country-wide pool gives Alaska a share by area); fixing it needs separate rows for
Alaska, Siberia and the Canadian north in `population_1936.csv`. The other 4,000 generic "ratio" estimates are unchanged.

### Sub-group rows (2026-12-11)

A population row may name a part of a country (`USA-AK`, `RUS-E`, `CAN-N`): the states of that owner and country whose
mean province position lies in a fixed box (`SUBGROUPS` in `build_standalone_pack.py`) get the row's total, the country
row the rest. Results: Alaska 74,000 (65,000 in the row), Northwest Territories plus Yukon 18,000, Siberia and the Far
East 6.9% of the Soviet Union by state-name count (row 11.5 million of 106 million). Pack sha256 `5b78dc6a...ba55`, 30-day
checksum `722d27c2e3058fe0` (identical at 1 and 8 threads). The three new rows are approximate like the rest.

## Batch 2 follow-up: enclaves (2026-12-11)

`scripts/map_gen/enclaves_1936.py` and `data/enclaves_1936.json` carve provinces out of present-day units
before the pieces are split: land pixels of the listed present-day country inside an own polygon become a new
province with its own owner. Seven enclaves: Tangier (TNG, 9 px), Spanish Morocco (ESP, 650 px), Ifni (ESP, 46 px),
Cape Juby (ESP, 184 px), Goa (POR, 111 px), Pondicherry (FRA, 12 px) and the Panama Canal Zone (USA, 13 px); each
becomes a state of its own (Ifni and Cape Juby join the Spanish states of their present-day region). Population
rows were added for each (Spanish Morocco and Ifni share the existing `ESP,MAR` row). Pack sha256 `414e88b1...869c5`,
30-day checksum `353a6c4ae2ce82a4` (identical at 1 and 8 threads).

The polygons are rough own outlines from memory of treaty geography, about one pixel (6 km) accurate at best. Left
out: Daman, Diu and Karikal (under one pixel), the Saar (German again in 1935, so no entry), the Polish-Soviet line
where it cuts through a province, and everything that needs the 1936 first-level units (plan 3.1).

## Batch 3.1 (partial) result: 1936 first-level units (2026-12-11)

`scripts/map_gen/fetch_ohm_units_1936.py` (a new pipeline stage before `build_own_states.py`) reads the
OpenHistoricalMap admin_level=4 relations that were valid on 1936-01-01 (5,170 relations, 755 active, 728 with an
open licence, 724 usable geometries; the four Overpass answers are pinned in `inputs.lock.tsv` and refreshed by
`refresh-ohm`). A stage-2 province whose centre lies in one takes its English name as its `unit`, so the state builder
groups provinces by 1936 unit instead of Natural Earth's present-day one: 5,759 of 10,187 provinces (Soviet krais and
oblasts in part, British Indian provinces and princely states, Prussian provinces and Länder, Polish voivodeships in
part, Kazakh and Ukrainian oblasts, Manchukuo provinces, Turkish provinces, Latin American and Australian states, ...).
Swedish hundreds, disputes and neutral zones are skipped. 177 new rows of `names_1936.csv` give the Simplified Chinese
form (and a short English one) of the unit names; the build reports 0 states without a Chinese name.

Result: 1,302 states (was 1,303 before the change; the count barely moves, the borders and names do). Pack sha256
`ae786efa...304c7`, 30-day checksum `6be25a9f1a5552cd` (identical at 1 and 8 threads). Credits for CC BY relations are
written to `ohm-1936-units-credits.txt` next to the other OpenHistoricalMap credits.

Not done, and known: OpenHistoricalMap has no 1936 first-level units for China (except Manchukuo), Indochina,
Yugoslavia, most of Africa and the Middle East, so those states are still present-day units; where a unit has a hit
for some provinces and not for others the two kinds sit side by side (Germany still has a `Kraków - Oppeln` and a
`Pomeranian Voivodeship` state from present-day Polish units); the polygons are OpenHistoricalMap's, a province is
assigned by its centre only, and the Chinese names of the units are written by hand and not checked against a
source.

### Hand-written 1936 units for China, Yugoslavia and Indochina (2026-12-11)

`scripts/map_gen/data/units_1936_manual.csv` (51 rows) gives a 1936 first-level unit to the provinces that
OpenHistoricalMap has none for: a province's present-day country, present-day unit (or `*`) and an optional centre box
select the row, the first match wins (`fetch_ohm_units_1936.py`, 204 provinces). China: Chongqing into Sichuan,
Hainan into Guangdong, Peiping and Tientsin into Hebei, western Sichuan as Xikang, Inner Mongolia split into Ningxia
(Alxa), Suiyuan, Chahar and Rehe by longitude, Liaoning as Fengtian. Yugoslavia: the nine banovinas and Belgrade (Drava,
Sava, Danube, Littoral, Vrbas, Drina, Zeta, Vardar, Morava) assigned by present-day unit. Indochina: Tonkin, Annam and
Cochinchina by latitude, Cambodia, Laos. 20 new rows of `names_1936.csv` give the Simplified Chinese forms.

The Chinese table exposed a population problem (Xinjiang 70 million, Suiyuan 18 million), so `SUBGROUPS` got four
Chinese boxes (Xinjiang, Qinghai-west Gansu-Xikang, Suiyuan-Chahar, Ningxia) with rows of 4.4, 5.0, 4.3 and 1.0
million; Xinjiang now 3.9 million, Suiyuan 2.8, Chahar 1.3, Ningxia 2.7 (the rest of China is still spread by area and
towns, so Sichuan, 29 million, is low against about 50 million). Result: 1,235 states, pack sha256 `67ca3a05...07c2b`,
30-day checksum `df14ea244a0310f5` (identical at 1 and 8 threads).

Limits: the banovina and Indochina assignments are by present-day unit or latitude, so a border inside a unit is
approximate (Syrmia, Baranja, the Annam-Cochinchina line at 107.6E, the Kosovo split between Zeta and Vardar); Chongqing
and the Xikang-Sichuan line are rough; the 1936 Chinese provincial boundaries and the Chinese names were written from
memory and have not been checked against a source. Africa, the Middle East and the rest of the world still use
present-day units.

### Simplified country names and the date (2026-12-11)

The 86 country names of `sovereignty_1936.REGISTRY` were Traditional (Taiwan forms: 義大利, 葉門, 沙烏地阿拉伯, 瓜地馬拉, ...)
and are now written by hand in mainland Simplified forms (意大利, 也门, 沙特阿拉伯, 危地马拉, 埃塞俄比亚, ...).
`build_standalone_pack.simplified()` also converts the 88 Big5-only ideographs of the remaining text (Natural Earth
city and unit names) when the `simp_chinese` files are written; the pack now has 2 left (潟 and 菈, used as they are in
Simplified text). Words that differ in vocabulary, not only in characters, were fixed only for the country names. The
top bar date read "1936年January1日" because the own pack had no month keys: `content/own/localisation` gained
`January` ... `December` (`1月` ... `12月`, and the English names), so the bar reads `1936年1月1日`. Checked with
`aoww shot` (`target/validation/b31-shots/zh-fixed.png`). Pack sha256 `71ee1cd3...91782`; the simulation checksum
is unchanged (`df14ea244a0310f5`).

### Batch 9 partial result: province density and urban terrain (2026-12-11)

**Province size follows relevance** (`global_stage2.py`). Every land pixel carries a mass: its km2 (the projection
stretches pixels, so a row's area is `cos(lat) x dlat/dy`, americas rows with their own mapping) times a relevance.
Relevance is the larger of `RELEVANCE_FLOOR` (0.08) and latitude relevance (1.0 up to 50 degrees, 0.6 at 60, 0.35 at
66, 0.15 at 72, 0.05 at 78, piecewise linear) times a populated-place density factor (Natural Earth places add
sqrt(population)/1000, population capped at 5 million, blurred twice over 7 cells of 16 px, mapped to 0.12 .. 6.0 with
the 98.5th percentile of land cells as the top). A province holds about 1/`TARGET_PROVINCES` (10,500, our own design
number; the per-continent counts copied from the original, `ORIG_CONT_COUNTS`, are gone) of the world's land mass:
the number of seeds of a group is its mass over that, city seeds keep a distance scaled by the local mass, and the
farthest-point seeds use distance times mass, so the cells shrink where the mass is high. A group of one province
still splits off islands of at least 18 px (Leros and the rest of the Dodecanese stayed Italian that way).
Result: 10,628 land provinces (10,187 before); Europe 1,569 (3,224), Russia 623 (3,104), China 1,269 (598), USA 1,066
(406), India 608 (163), Germany 104, France 137, Canada 259 (596), Australia 136 (325); largest province 32,642 px
(arctic Canada), median 177 px (326). Stage 2 now takes 40 s.

**Urban terrain** (`terrain_classifier.py`): a province is urban only if it holds a 1936 city of 250,000 or more
(`BIG_CITY_POP`, from the city table) and is built up around it (footprint share 0.08, or at most 300 px); 214
urban provinces (736 before). Forest, plains, hills, marsh, mountain, desert and jungle counts are 1,379, 2,242, 2,785,
313, 1,654, 906 and 1,135.

**Rivers**: the width classes from Natural Earth `scalerank` were already in place. 7,816 province borders carry a
river now (2,031 large; 6,697 and 1,773 before).

Side effects fixed on the way: `population_1936.csv` got rows for slivers the new cut creates (IDC/THA, SAU/JOR,
GER/AUT) and lost four that no longer match a state (BOL/BRA, MAN/MNG, MON/CHN, SAU/YEM); 49 more state names have a
Simplified Chinese form; the Pechora corridor box of `rail_not_before_1936.json` reaches 67.5E and the Vorkuta probe
asks the line data (any accepted vertex within 0.6 degrees), because a coarse province can hold an unrelated line.

Not done: Koeppen climate terrain and the 1936 cropland correction (no climate raster is installed under
`target/map-data/koppen-geiger`), a rail-proximity term (the rail mask would have to exist before stage 2), major
rivers as province cut lines, the confluence-only merge index, and the regional report of the plan. Known
regressions: Rhodes has no coastal Italian province for its fleet base and the Hel peninsula is unowned (also before);
China (1,269) and the USA (1,066) are denser than Europe's core wants because the populated-place density saturates
over large parts of both. Pack sha256 `df5ffc28...81959`, 30-day checksum `6b4bae59762beaaf` (1 and 8 threads identical).

### Batch 9 follow-up: railways, river cuts, density report (2026-12-11)

- **Railway boost** (`global_stage2.py`): the Natural Earth railroads and the OpenHistoricalMap 1936 lines are drawn
  straight from the line data (the post-1936 corridor boxes of `rail_not_before_1936.json` skipped), so no province is
  needed; a density cell (16 px) with a line in it or next to it is worth 1.5 times as much (`RAIL_BOOST`). 10,951 cells.
- **River-preferring cuts**: Natural Earth rivers of scalerank 4 or lower (the large classes) are drawn 3 px wide; when
  a province is cut, entering such a pixel adds `RIVER_PENALTY` (8,000, squared pixels) to the distance from the seed,
  so a border moves to the river when both sides have a seed. The share of major-river pixels that lie on a province
  border went from 25.8 % to 29 % (penalty 1,500 and 30,000 gave 28 % and 29.6 %: most rivers stay inside provinces
  because a province is wider than the river is long between two seeds). This is a nudge, not a rule.
- **Density report** (`report_density.py`, a pipeline stage after stage 2, writes `province-density-report.txt`):
  median province area in km2 is 2,900 in core Europe, 3,500 in eastern China, 3,050 in Korea, 4,300 in the US East,
  4,700 in Japan and 4,900 in India, about 45,000 in the Sahara and the Amazon, 97,000 in the Australian interior and
  160,000 in northern Siberia; Canada north of 60N has 59 provinces (median 1,300, p90 227,000), Greenland 10, the
  Maldives 19 and Iceland 1 (110,000 km2: its group rounds to one province).
- `RELEVANCE_FLOOR` is 0.15 now (0.08 before). Result: 10,632 land provinces, 1,351 states, every state name has a
  Chinese form. Pack sha256 `89311bfa...15387`, 30-day checksum `95d66377f4c7133c` (1 and 8 threads identical).
  `population_1936.csv` gained POR/CHN (Macau) and lost SAU/JOR, which no longer matches a state.

Still not done in Batch 9: Koeppen climate terrain and the 1936 cropland correction (no climate raster installed),
the confluence-only merge index for rivers.

### Hand-written 1936 units for the Soviet Union (2026-12-11)

`units_1936_manual.csv` grew by 42 rows for the 299 Soviet-area provinces that still carried present-day units
(655 provinces now take a unit from the table, 6,005 of 10,632 have a 1936 unit). Russia: the Northern Krai (Arkhangelsk,
Nenets, Vologda), Gorky Krai, Kirov Krai, Mari AO, the Ivanovo Industrial Oblast (with Kostroma and Yaroslavl), Tula,
Kaluga and Ryazan in the Moscow Oblast, Penza in the Kuybyshev Oblast, the Crimean ASSR, Kabardino-Balkaria, the West
Siberian Krai (Altai, Kemerovo, Novosibirsk, Tomsk), the East Siberian Krai (Irkutsk, Chita), the Far Eastern Krai
(Amur, northern Sakhalin; Sakhalin south of 50N is the Japanese Karafuto), the Tuvan People's Republic, the
Yamalo-Nenets and Yakut units. Ukraine: Chernihiv, Kharkiv (Sumy), Odesa (Kirovohrad, Odessa). Byelorussian SSR for
all of Belarus; Bessarabia and the Moldavian ASSR (Camenca); Kazakh ASSR for Mangghystau and Qyzylorda; the Kirghiz
ASSR; the Uzbek SSR and the Kara-Kalpak ASSR. 18 names got a Simplified Chinese form. The Baltic states keep their
present-day counties (they were independent with their own divisions). Pack sha256 `ea25ecab...ac312`, 30-day checksum
`a47e7d2fca4b351c` (1 and 8 threads identical); 1,347 states.

Limits: the list was written from memory and is unchecked against a source; the OHM unit called "Chernivtsi Oblast"
covers 21 provinces in the south-east of Ukraine (states named "Chernivtsi - Dnipropetrovsk" and the like), which is an
OHM naming oddity that the table does not fix; the Kirov Krai gets only 0.3 million people from the area-and-towns
spread (about 4 million in 1936); Africa, the Middle East and the Americas still use present-day units.

### Soviet unit populations (2026-12-11)

`population_1936.csv` accepts a row `owner,U:<unit>,persons` (`UNIT_ROW_PREFIX` in `build_standalone_pack.py`): the
states whose name before ` - ` is that unit form a group of their own, ahead of the country and sub-group rows, and the
country row covers the rest. 17 Soviet unit rows (Moscow Oblast 12.0 million with Tula, Kaluga and Ryazan; West Siberian
Krai 8.5; Ivanovo Industrial 4.3; Western 4.2; Kuybyshev 3.8; Gorky 3.4; Kirov 3.3; Sverdlovsk 3.0; East Siberian 2.8;
Northern 2.6; Chelyabinsk 2.5; Stalingrad 2.5; Far Eastern 2.3; Dagestan 1.0; Mari 0.6; Kalmyk 0.2; Jewish AO 0.1) now
carve their populations out; `SOV,RUS` fell to 44.0 million and `SOV,RUS-E` to 4.9, so the RSFSR is about 106 million
(1936 estimate about 105). Kirov Krai has 3.3 million instead of 0.3, Kalmykia 0.2 instead of 3.3, Sverdlovsk 3.0 instead
of 1.2. The figures are from memory of the 1939 census scaled back to 1936 and are unchecked; units without a row (Kursk
6.8, Voronezh 5.9, Azov-Black Sea 9.5, the "Chernivtsi" unit 8.0, Leningrad 5.6) still come from the area-and-towns spread.
Pack sha256 `d8fcb63a...a6128`, 30-day checksum `7bd9a2a1272bc295` (1 and 8 threads identical).

### Ukrainian and Caucasian unit populations (2026-12-11)

Seven Ukrainian unit rows (Kyiv 6.0 million with Zhytomyr, Kharkiv 6.0 with Poltava and Sumy, Vinnytsia 4.6, the
OHM unit named "Chernivtsi Oblast", which covers Dnipropetrovsk and Zaporizhia, 4.5, Stalino 4.4, Odesa 4.2 with
Mykolaiv and Kirovohrad, Chernihiv 1.4) replace the `SOV,UKR` row (30.5 million, now 30.1 in the units), and four
Russian Caucasus rows (North Caucasus Krai 5.0, Azov-Black Sea Krai 8.6, Karachay AO 0.15) came with `SOV,RUS` falling to
29.5 million. Georgia, Armenia and Azerbaijan keep their country rows (one unit each). The sum of all Soviet rows is
about 166 million (1936: about 168). A table row that matches no state is now a warning on stderr, not a stop: a
country row whose states all have unit rows has nobody left, and cuts of slivers come and go (the earlier rule made
every change of the province cut a hunt for rows). A misspelt row therefore goes unnoticed except for that warning.
Pack sha256 `5ec1eead...d67a1`, 30-day checksum `596362ed8d20deba` (1 and 8 threads identical).

### OHM relation 2960363 is the Dnipropetrovsk Oblast (2026-12-11)

The relation OpenHistoricalMap names "Chernivtsi Oblast" (Russian name Черновицкая область) has the outline of the
Dnipropetrovsk Oblast (31-37E, 46-49N; Dnipropetrovsk, Zaporizhzhya, Kherson, Mykolayiv, Kirovohrad), the wikidata item
Q170672 and the start event "Donetsk separated from Dniprepetrovsk" (1932); it ends in 1937 when districts went to
Mykolaiv. `NAME_FIXES` in `fetch_ohm_units_1936.py` renames it, so the states read "Dnipropetrovsk" and "Dnipropetrovsk -
Kryvyy Rih" (第聂伯罗彼得罗夫斯克), the unit population row is `U:Dnipropetrovsk Oblast` (4.5 million), and
"Chernivtsi Oblast" is again only the Romanian Bukovina of the manual table. Other OHM relations were not checked for
the same kind of mislabel. Pack sha256 `c63993c8...d0a9`, checksum unchanged (`596362ed8d20deba`).

### Check of the OHM unit names (2026-12-11)

`check_ohm_unit_names.py` (needs a network, not part of the build; writes `target/validation/ohm-name-check/`) asks
wikidata for the labels of the 653 units that carry a `wikidata` tag (of 728) and lists the 33 whose name shares no word with
any of them. Reading the list with each unit's extent: the "Chernivtsi Oblast" was the only mislabelled unit (fixed by
`NAME_FIXES`). The other hits are historical names of the right place (Parahyba, Piauhy, Goyaz, the Paraguayan
departments named after their towns, the Korean McCune-Reischauer names, Karaköse, Mamuret-ül Aziz, Çoruh, Seyhan,
Maraş, Cuscatlán), or a wrong wikidata tag on a correct name and extent (Denizli carries the item of Çorum, Kars that of
İzmir, Sabaragamuwa that of the Western Province, Makran that of Las Bela). The 75 units without a wikidata tag were read
by name and extent (Guatemala, Honduras, Belize, Malaya, Manchukuo provinces, Chile, Uruguay and the others): none stood
out. Open: "Karachay AO" carries the item of the Cherkess AO and its extent (40.7 to 42.7E, 43.2 to 44.2N) could be
either, three provinces. The check cannot find a mislabel whose wikidata tag is wrong in the same way.

### Koeppen climate terrain (2026-12-11)

Input: Beck et al. (2018), "Present and future Koeppen-Geiger climate classification maps at 1-km resolution",
Scientific Data 5:180214, licence CC BY 4.0 (credit required wherever the pack's sources are listed). The
0.083 degree present-day map (30 classes, 4320 x 2160) is read straight out of `koppen-geiger/Beck_KG_V1.zip` (71 MB,
md5 `69594689d3cdd8323a0f74ce658125a1`; `inputs.lock.tsv`, row `koppen-kg`). The host refuses scripted downloads (403), so the zip
is downloaded by hand and `fetch_inputs.py download` does not fetch it; `verify` checks it.

`terrain_classifier.py` keeps the order urban, mountain, hills, marsh, then decides by the commonest class among a
province's elevation samples (the nearest class within 8 cells if it has none): BWh/BWk desert; Af/Am jungle; Aw, BS*,
ET and EF plains; Cs* plains; other C and D classes forest, or plains where the land is low (under 500 m, relief
under 60 m) and the summer is hot or warm (a, b). The hand-drawn region boxes for desert, jungle, steppe and forest are
gone; the named marsh regions stay. Counts: forest 1,609, hills 2,807, plains 2,755, marsh 306, mountain 1,645,
urban 215, desert 840, jungle 455 (before, in the same order: 1,379, 2,785, 2,242, 313, 1,654, 214, 906 and 1,135). Jungle fell most:
savannah (Aw) is plains now, where the boxes made all of the equatorial belt jungle. These are today's climate zones, not those of 1936.
The 1936 cropland correction is still not done. Pack sha256 `d067779c...0c0dd`, 30-day checksum `9af4a66422538c54`
(1 and 8 threads identical; the terrain changes the result, so there is no old baseline to match).

After looking at the terrain view (summer date) the lowland limit went from 250 m to 400 m: the US Midwest and the Russian plain
lie at 250 to 400 m and were all forest. Forest 1,503, plains 2,861 (other classes unchanged). Pack sha256 `9ec08370...72e23f`,
30-day checksum `69e92109bd911092` (1 and 8 threads identical).

The limit went on from 400 m to 500 m (user decision): forest 1,478, plains 2,886, other classes unchanged. Pack sha256
`301bccc8...af6a7`, 30-day checksum `c9363e764f9c3538` (1 and 8 threads identical).

The relief limit of that lowland went from 35 m to 60 m (user decision), since relief and not height kept the US Midwest and the
Russian plain forest: forest 959, plains 3,405, other classes unchanged. Pack sha256 `007e1d32...b783`, 30-day checksum
`dcf10a943d946bd5` (1 and 8 threads identical).
