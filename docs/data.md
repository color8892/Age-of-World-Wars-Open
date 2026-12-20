# Game Data, DLC and Packaging

The current version and validation scope are in [current status](current-status.md); each section describes rules, operations and explicit limitations. The format version marks the starting point of the corresponding migration; historical test results do not count as current acceptance.

The v148 map loader additionally reads the state airport positions from `map/buildings.txt`, keeps the model coordinates and samples provinces; the current local original data has 1081 unique state airports. A file that exists but cannot be read, airport records with an invalid format, non-finite coordinates or invalid bounds, or duplicate airports within the same state all raise errors; a map without the file uses the existing state-capital fallback. The derivation of ownership for models that cross state boundaries, and the scope of its use, are described in airports and raid travel. The static positions are not yet included in full data-fingerprint acceptance.

- [Packaging and data-source contract (T13)](#packaging)
- [DLC as part of the base data](#dlc-loading)
- [Original-data inventory and document diagnostic tools](#data-audit-tools)
- [No-data CI and real-data validation](#ci-data-policy)
- [Static inventory tools and evidence use](#historical-inventory)
- [Defines fields and loading tables](#defines-tables)

<a id="defines-tables"></a>

## Defines fields and loading tables

`crates/core/src/defines/schema.rs` uses one table of 661 fields, types and default values to generate `Defines`, the field documentation and `Default`, and it separately lists the original initialisation order. The 50 ordered tables in `crates/core/src/defines/sections.rs` cover 436 key names, fields, parsers and conversion mappings. When adding a parameter, update the relevant tables rather than hand-writing the same information in the struct, the defaults and the loading code.

Conversion keeps each key's original filtering, type conversion, range, rounding and alias-override order; the tables do not apply one new numeric policy uniformly. Dependent bounds, composite arrays, strict raw-value checks and similar logic are still handled explicitly in their original places. `defines.rs` keeps lexical parsing and the public entry points; the domain-specific rule modules keep their existing responsibilities.

<a id="packaging"></a>

## Packaging and data-source contract (T13)

This document answers one question: **which data the engine reads at runtime, and what must never go into the repository.**
The bottom line first: the engine reads only one game-data directory, specified by a startup argument or an environment variable. `game-data/` is a locally trimmed copy of the original data, ignored by git, and **no distribution package contains it**. On 2026-10-03, at the user's request, the original program, launcher, CEF and crash-report components and the audio files were removed; the built-in wiki, map, rules, scenarios, localisation, interface art, DLC definitions and the original documentation were kept. Audio playback is not yet implemented; when it is connected later, the audio must be restored from an original installation. This data copy no longer supports launching the original game directly.

<a id="packaging-1-数据目录怎么解析"></a>

### 0. Content packs and `validate-pack`

The data directory may also be a content pack. It uses the same directory configuration, with an optional `pack.txt` defining `name`, `pack_format`, `start_date`, `languages` and `source = own|original`. A directory without a manifest is treated as the original format. `aoww validate-pack --game DIR` checks the manifest, required files and localisation directories, parses the scripts under `common/`, `history/` and `events/`, and validates the starting tables. Errors yield exit code 1. The minimal own pack lives in `content/own/`. A pack with `source = own` is loaded in place, with a fingerprint of its contents.

Files under `common/start_tables/` replace the embedded table as a group. Each country block can set starting estimates, a fallback research-slot count and flags for replaying its starting designs. Aircraft, fuel and fleet values must be supplied in complete groups. Files are read by filename, with rows processed in declaration order. A later file can replace a row for the same tag and retains its first position. Explicit country history takes precedence over the table for research slots and conscription. Invalid field values report their file, country and field.

**Minimal own pack (batch B2, 2026-12-09).** `python scripts/make_min_pack.py` writes `content/own/` (168 KB, 101 files, `source = own`, no original content): a 5x3 pixel-grid map (5 sea and 10 land provinces), three countries (`AAA`, `BBB`, `CCC`) with one state each, own peace-cost modifiers, own values for the parameters the loaders will not default, and one placeholder script `00_empty.txt` in each `common/` directory the loaders expect (git and the data mount keep files only). `aoww validate-pack` passes (93 scripts, 0 warnings), and `aoww bench --war chaos` on it runs 40 days at about 5 ms per day with the same checksum on 1 and 8 threads (`5db0ae99ecacc583`). Everything else comes from the engine's built-in defaults, so the pack has no balance tuning yet. How it was found: the loader reports one failure at a time, so each requirement was added by running the pack until it stopped. Requirements that were not defaults: `common/defines/00_defines.lua` must exist; the peace rules need 30 numeric keys plus `PEACE_SCORE_DISTRIBUTION` and `PEACE_CONTEST_REFUND_FACTOR` (the engine hard-codes the 14 modifier names such as `fascism_take_state`, so they need a `cost_modifiers` file); `NCountry.BASE_MOBILIZATION_SPEED`, `NCountry.LOCAL_MANPOWER_ACCESSIBLE_NON_CORE_FACTOR`, `NCountry.MAX_NON_CORE_MANPOWER_FACTOR`, `NSupply.TRUCK_ATTRITION` and `NSupply.TRUCK_ATTRITION_FACTOR` fail on the day they are first used (day 0 to day 9), not at load. A missing `common/combat_tactics.txt` or `common/unit_leader` is an empty catalog. A 365-day chaos run on 1 and 8 threads also completes with no further requirement (checksum `4164901475ce98c2`). `crates/core/tests/sim_contracts/own_pack_tests.rs` keeps this from regressing: the pack validates as `source = own` with 0 parse warnings, and 40 days give the same checksum on 1 and 8 threads; it needs no original data and runs in the default suite (about 1 s). **Army content (2026-12-09).** `scripts/pack_army.py` adds one own infantry battalion (`common/units/infantry.txt`: 850 men, the size of a 1930s rifle battalion; the other numbers are game design), its equipment (`infantry_equipment` and `infantry_equipment_1`), three buildings (`infrastructure`, `arms_factory`, `industrial_complex`), an opening order of battle of two six-battalion divisions per country, and 2 to 4 factories of each kind per state. Measured: each country opens with 2 divisions and starts its production lines by itself (InfantryWeapons, SupportEquipment, and Artillery and Tanks for the larger economies); the army size is capped by population and law, which is the engine's rule and not a defect: a country may mobilize its state populations times the recruitable share of its conscription law (`LimitedConscription` 2.5%, and the engine gives every country that law at the start), plus a 50,000-man new-game floor. With the first draft's 100,000 people per state the cap fell below the floor, so all three countries sat at 9 divisions (6 x 850 men each) from day 10 on, and raising `manpower` to 400,000 changed nothing visible for the same reason. The pack now gives the three states 6, 4 and 2 million people: the opening pools are 130,000, 80,000 and 50,000 men and the countries settle at 21, 13 and 9 divisions by day 30 and stay there; a larger army needs a higher law, which in a game comes from ideas or decisions. The cause of the earlier `add_ideas` failure was in the engine: a country's starting law came only from a table keyed by the original game's tags (`USA`, `ENG`, everything else `LimitedConscription`), and the ideas of the history were never read for it. The start now uses a law idea found in the country history (`add_ideas = extensive_conscription`, with the pack's own `common/ideas/00_laws.txt`), and the tag table is only the fallback. With laws extensive, limited and volunteer the armies after 120 days are 43, 13 and 9 divisions; a test checks the laws and the order. Wars do work on this map: in `--war chaos` the three countries fight, provinces change hands and divisions are destroyed (in one 200-day run one country holds all 10 land provinces by day 60). The engine builds production lines from its built-in equipment categories, so `common/units/equipment` is loaded but does not yet drive production. `own_pack_tests` checks that the loaded infantry manpower is the pack's 850, that each country opens with 2 divisions and raises more in 60 days, and that it runs a production line, and that an 80-day chaos war moves province control and destroys divisions. Technologies (`common/technologies/00_land.txt`): three own ones, `infantry_weapons` and `construction1` known at the start (`set_technology` in each country history, with `set_research_slots = 2`) and `infantry_weapons1` (a 1937 rifle model, `infantry_equipment_2`) which the countries research by themselves within 500 days; the AI does not start a technology whose `start_year` is more than a year ahead, which is why it was not researched when the tree said 1939. A test checks this. Supply works on this map without any pack content: after 30 days the land provinces give supply, the divisions ask for it, and the larger armies are short (coverage 60% to 97% in the big countries' provinces, 100% in the small one's); a test checks this. Not covered: a technology tree beyond the infantry line, AI war. Railways and hubs: `map/railways.txt` (five lines along the land rows, levels 1 and 2) and `map/supply_nodes.txt` (one hub in each country) load, a test checks that a hub receives supply flow, and 365 chaos days keep the same checksum on 1 and 8 threads (`e31bde9326e529aa`); how much the rails change the coverage was not measured. The values are a first design, untuned.

<a id="1-数据目录怎么解析"></a>

### 1. How the data directory is resolved

The program entry point chooses the data with `pack_select::select` (`crates/assets/src/pack_select.rs`). A pack is chosen by a path or by a name; the first rule that applies wins, in this order:

1. `--game DIR` (a directory) or `--pack NAME` (a content pack looked up by name, below); giving both is an error;
2. The environment variable `AOWW_DATA_DIR` (a directory; set but empty is an error, not "unset");
3. The environment variable `AOWW_PACK` (a name);
4. The `pack` key of `aoww-settings.txt`, read by `play` only, so a settings file can never change what a headless run (bench, eval, validation) mounts;
5. `content/own/` (with `pack.txt`) in the executable's own directory and in each of its parent directories (this repository has the three-province test pack there);
6. Fall back to `default_game_dir()`: `game-data/` in the executable's directory and its parents (the condition is that `game-data/map/definition.csv` exists), and finally `game-data/` under the current working directory. Item 6 is the original-data comparison used during development. Release builds exclude it through the `original-data` switch (see batch B2a): when that feature is not enabled, `data_mount::mount` accepts only content packs with `source = own` and reports an error for `game-data`. For development, use `--features original-data`; `real-data-tests` builds likewise read the original data.

**Looking a name up.** A pack name is one path component of at most 64 characters (letters, digits, `_`, `-`, `.`; no leading or trailing dot; not a Windows device name such as `CON`). It is searched, nearest first, in `content/NAME` beside the executable and in each parent directory, then in the per-user pack directory `%LOCALAPPDATA%\AgeOfWorldWars\packs\NAME`. When `AOWW_PACKS_DIR` is set it replaces every other root (`AOWW_PACKS_DIR\NAME` only), which is how tests and scripted runs keep the lookup hermetic. A directory counts only if it holds a `pack.txt`; the manifest must parse and declare `source = own` (an original install is chosen with `--game`). A name that is not found is an error listing every directory searched: it never falls through to another pack. If the same name exists in several roots the nearest wins and the others are named in the start-up line as "also found (not used)". `aoww packs` lists every pack the lookup can see, marks shadowed ones and prints the per-user directory. `aoww validate-pack --pack NAME` and every other command take the same flags.

**Every run prints which data it uses**, to stderr before anything is mounted: `data pack: <absolute directory> (<rule>; manifest name=.. source=..; also found (not used): ..)`. The directory is canonicalised (no `\\?\` prefix), so a junction or a different letter case shows its real place. Acceptance records this line instead of assuming a path.

Places in the tests that need the original data (`testkit`, `special_projects`) still call `default_game_dir()` directly and are not affected by the pack selection.

When `cargo run --release -- play` is run from the project root, the program built by Cargo lands in `target/release/`, so item 3 hits **the project root's `game-data/`**. If a `content/own/` containing `pack.txt` is placed there, item 2 takes precedence over `game-data/`. Saves are written to the working directory where the startup command runs; settings are written beside the build output.

**Three switches that can quietly read the wrong directory**, which must be explicitly excluded during acceptance:

- An explicit `--game DIR` or `--pack NAME` overrides everything else; without one, `AOWW_DATA_DIR` and then `AOWW_PACK` take precedence over automatic lookup (a harness that must not inherit either removes both, as `scripts/validation.py` does for `AOWW_DATA_DIR`);
- A `game-data/` next to the executable or under `target/` shadows the project copy;
- When there is no data, the lookup falls back to the working directory.

An older Windows environment had a separate Steam-path copy. After switching to Debian and trimming the data, the old path, size or DLC directory count can no longer be used to prove which data was read. The correct approach is to **print and assert the resolved absolute path explicitly** (the acceptance scripts already do this), and to record the `hoi4_rev.txt` revision value of the data directory.

<a id="packaging-2-路径相关的行为"></a>

### 2. Path-related behaviour

| Item | Location | Description |
|---|---|---|
| Settings | `aoww-settings.txt` beside the executable | Written there when running from `target/release/`; a save failure only shows a prompt and does not interrupt |
| Named save (Esc) | `saves/<name>.aoww` in the working directory | The save dialog in the game menu; when started from the project root, it is the project's `saves/` |
| Quick save | `save.aoww` in the working directory | Ctrl+S; when Cargo commands are run from the project root, it is written to the project root |
| Autosave | `autosave.aoww` in the working directory | The interval is on the Game page of the settings window. The one before it is kept as `autosave.previous.aoww` |
| Log | working directory (e.g. `full-t13.log`) | Covered by `.gitignore`'s `full-*.log` |

If the directory containing the executable is read-only, the settings save fails (with a prompt), while saves still go to the working directory. Acceptance must check these two files separately by path.

<a id="save-failures"></a>

A save goes to a temporary file first, so a failed one leaves the earlier file as it was. A failed load leaves the running game as it was. The player sees a message at the top of the screen that names the file and the cause, in the game's language. It stays until it is clicked or a later save or load puts it right:

| Failure | What the message adds |
|---|---|
| Save or autosave not written | The earlier save is unchanged. Only a later autosave clears a failed autosave |
| `autosave.previous.aoww` not updated | The autosave itself was written |
| Save damaged, from another version or made with other data | The current game is unchanged. For `autosave.aoww`, it names `autosave.previous.aoww` if that file exists |

Quitting waits for the saves already asked for. If one fails, or a failed save is still on screen, the game stays open and says so; quitting again leaves without that save. Only an autosave keeps an older copy: a quick or named save replaces its file.

<a id="packaging-3-绝不能进版本库的东西"></a>

### 3. Things that must never enter the repository

- `game-data/` (rule: `/game-data/` in `.gitignore`, anchored to the root). Currently `git ls-files game-data` returns **0**, and the acceptance script re-asserts this every time;
- Saves and logs: `*.aoww`, `full-*.log`;
- No standalone runtime package is currently maintained. Windows and Debian both start from the project source using the Cargo CLI. If a distribution package is made in future, the platform build and the asset licences must be checked separately, and `game-data/` must not be added to the repository or to the default distribution package.

Whether the directory has been trimmed should be determined from the local files and this cleanup list. Retained original tools, data and content likewise must not be added to the source repository or to the default distribution package. DLC names, the mounted data tree and gameplay mechanics are separately verifiable scopes; see [DLC boundary](data.md#dlc-loading). Derived resource caches also contain original assets and must not be added to the source or to the default distribution package.

<a id="packaging-4-验收怎么证明读的是我们这份"></a>

### 4. How acceptance proves that it reads our copy

When a candidate final build explicitly runs `python scripts/aoww.py accept`, it asserts the following items. They are not required for full acceptance of daily compilation or of every batch commit:

1. `git ls-files game-data` is empty, and `.gitignore` does contain that rule;
2. The `game data: <path>` output of `aoww chronicle` is byte-for-byte equal to the project copy path;
3. With `AOWW_REQUIRE_DATA=1` all tests are green, and the log does **not** contain `skipped: no game data at`. Otherwise, tests that depend on original files could return silently while `cargo test` still prints `ok`;
4. When data is missing (pointing at an empty directory), it exits with error code 1 and does not panic.

The acceptance report also records the `hoi4_rev.txt` revision value; if `launcher-settings.json` exists, its original-game version number is recorded as well.

<a id="dlc-loading"></a>

## DLC as part of the base data

DLC content is part of the base data; the engine has no DLC mounting (user decision 2026-11-27). `scripts/merge_dlc_into_base.py` merged every package from `integrated_dlc/` and `dlc/` into the base directory on 2026-11-08 (where paths match case-insensitively the DLC overrides the base game; `archive` packages are extracted from their ZIP), writing to a new directory without rewriting the sources. The local `game-data` is the merged version. There are no `.dlc` descriptors, ZIP archives, external DLC directories (`--dlc-dir`, `AOWW_DLC_DIR`) or per-DLC switches (`--disable-dlc`, `--enable-dlc`) any more; those arguments are rejected as unknown.

<a id="dlc-loading-合并规则与边界"></a>

### Name list and boundaries

- `builtin_dlc.txt` in the data root (one name per line, `#` starts a comment) names the merged packages. Every name is enabled, has no content of its own, and keeps `has_dlc`, start-date history branches and design eligibility true. `aoww dlcs` lists these names.
- A data directory that still has a `dlc/` or `integrated_dlc/` folder is refused with an error that points at the merge script, rather than silently ignoring those folders.
- Tests that need the non-DLC branch of real data use `MountedData::without_qualification(name)` (test builds only): the same files, with that one name no longer qualifying `has_dlc` and the fingerprint's eligibility changed accordingly. It does not remove the merged content, so it is not a simulation of the original game without that DLC.
- With all names enabled, Germany's land OOB is the original `GER_1936_nsb`; land `set_oob`, like the naval OOB, follows the 1936.1.1 branch for the current eligibility and accepts the `oob` alias.

<a id="dlc-mount-cache"></a>

### Mounted data tree

`data_mount::mount` turns the read-only data into a derived resource tree that the map, gameplay data, interface, textures and models read. `data_mount::PreparedSources::prepare` / `mount` and `game_data::load_mounted` / `map::load_mounted` expose the same steps explicitly.

- Every file is copied; there are no hard links and the original `game-data` is not rewritten. The default location is `%LOCALAPPDATA%/AgeOfWorldWars/cache/dlc/<content-id>`; `AOWW_CACHE_DIR` sets the cache root directly and must be set when `LOCALAPPDATA` is missing. Until 2026-11-27 the engine fell back to `HOME/.cache/AgeOfWorldWars/dlc` instead, so it failed without `HOME` (for example from PowerShell); that old cache is no longer read and is listed as `legacy-home` by `python scripts/aoww.py clean --scope all`, to be removed by hand. The cache must lie outside the data tree, and the resolved path is checked before anything is created. Paths that escape the root, symbolic links and case conflicts are rejected.
- The base scan skips `.git` and `target`. A process keeps the snapshot it created; if the data is changed while the game runs, restart it.
- Daily fast mounting checks each source and cache entry's path, size and modification time and reuses the saved content digest when they are unchanged; additions, deletions, changed metadata or an invalid index trigger recalculation and any necessary rebuild. Fast mode cannot detect same-size rewrites with a restored modification time. `--verify-data` or `AOWW_VERIFY_DATA=1` enables full verification before the first mount and re-reads every source and cache byte; a process that already built a fast snapshot cannot later claim full verification.
- `PreparedSources` re-checks, before reuse, the base's complete bytes, file topology and the name list's bytes; a same-length rewrite is also rejected and needs a fresh prepare. A damaged cache, or a manifest that no longer equals the current fingerprint, is rebuilt.
- Validation, materialisation and publication of one canonical derived tree use an OS exclusive file lock that protects threads and processes alike; the index has its own publication lock. A lock file's existence does not prove a holder, so it alone cannot establish that the cache may be deleted.

<a id="dlc-content-fingerprint-v157"></a>

### Content fingerprint and continuing a game

`crates/mount/src/data_mount_fingerprint.rs` uses SHA-256. In stable path order it encodes each file's byte digest and length, plus the enabled names; the absolute install path, the cache path, directory times and creation order do not enter it, so moving the data directory is not misjudged. The name list's digest is kept per name to explain changes.

`common`, `history`, `events`, `map`, the script- and start-related directories and the version markers form the simulation-data digest; other assets have their own digest. A save is rejected when the simulation content or the enabled names differ, and the error explains the difference. When only asset bytes differ the game may continue, with a `CosmeticOnly` note. This is this engine's save-identity policy, not the original game's undisclosed rule. Synthetic fixtures may use an all-empty schema 0; real data uses schema 1; the two are not mixed. See [save compatibility](save-compatibility.md).

`crates/core/src/data_mount_native_tests.rs` (needs `real-data-tests,slow-tests`) mounts the complete real data and checks three save cases on a real World with 1- and 8-thread advancement, public save / load and continuation after rejection: an asset-only identity change continues with a warning, while a simulation-data change or the withdrawn eligibility of a real portrait pack is rejected atomically. The changed identities come from the fingerprint, not from edited files, because the data is read-only and there is no overlay to inject edits with.

Bomber interception is connected via the [air system](air.md#air-combat). Known gaps such as script rewards and natural doctrine progress are in the [comparison report](data.md#historical-inventory).

<a id="data-audit-tools"></a>

## Original-data inventory and document diagnostic tools

| Tool | Purpose and verified scope |
| --- | --- |
| scripts/check_doc_links.py | Local Markdown paths and `#anchors` (`<a id>` / GitHub heading slugs) in README, CLAUDE and docs; it also checks `docs/….md[#anchor]` in the source code of src, crates, scripts, tools and .github. It does not check the network, anchors in non-Markdown targets, or bare file names without `docs/`. |

Since 2026-11-07, the one-off inventory tools for the original data (`support_inventory.py`, `audit_dlc.py`, `audit_focus_graph.py`, `audit_event_references.py`, `audit_localisation_keys.py`, `audit_army_units.py` and `land_unit_inventory.rs`) have been removed, because the project's long-term goal is to contain no original content. This page keeps their inventory conclusions from the time; they can be retrieved from git history if needed. Results at that time: support covered 45 files and 68 support entries (baseline selectable 11, unselectable 57); DLC registration 44 descriptions / 44 valid packages; event definitions / references 6967 / 9636; English against Simplified Chinese 0 missing keys, 21 extra keys, and 131 empty values each.

<a id="data-audit-tools-常用命令"></a>

### Common commands

Run in the project root:

```powershell
python scripts/check_doc_links.py --root . --output-dir target/verification/doc-links
python -m unittest discover -s scripts -p 'test_*.py'
```

For the latest game verification see [status](current-status.md); the tool tests do not substitute for gameplay verification.

<a id="data-audit-tools-事件引用歸因"></a>

### Three categories of event-reference audit findings

The per-item attribution of the 19 errors and 39 warnings from the event-reference audit of 2026-10-11 (the tool has since been removed) reached one conclusion: **not one of them was event content we were missing.** The same batch aligned the tool to this conclusion (schema v1 → v2): where only the letter case differs, a `case_mismatch` warning is recorded; the original's dangling references alone are `data_dangling_reference` errors; a surplus `}` is recorded as a `stray_brace` warning. The engine loader then added the two definition kinds `state_event` and `unit_leader_event` (2026-10-11; schema v2 → v3 changed only the vocabulary and classification, and `unloaded_kind` no longer appears). On re-run this gave **5 errors / 14 warnings (13 case mismatches and 1 surplus brace)**, exit code 1. All 6967 definitions are `engine_loaded`.

| Category | Count | Verdict | Basis |
| --- | --- | --- | --- |
| Case mismatch | 13 references (5 IDs) | The original data mixes letter case, and the original's lookup is **case-insensitive**. Since 2026-10-11 the engine matches the same way with `EventData::index_of` (the audit records a warning under schema v2 as a regression witness). | Definitions exist: `PER_ssb_events.8/10/11` (`events/GOE_Persia.txt`), `nsb_news.1/2` (`events/NSB_NewsEvents.txt:5/65`), `NSB_news.200` (same file, line 967). References are written `PER_SSB_events.*` / `NSB_news.*` / `nsb_news.200`. |
| Dangling reference in the original | 5 | A data-layer problem: no definition exists anywhere in this installation. It is not missing content on our side. | A case-insensitive scan of all `.txt` files under `events/`, `common/`, `history/` and `dlc/` that recognises top-level event blocks found that `EST_events.3`, `news.410`, `NSB_news.201`, `mtg_usa_civil_war_fascists.1000` and `baltic.8` have only references. |
| Kinds the engine does not load | ~~39 warnings~~ resolved (2026-10-11) | This was a known loader coverage gap, not a data error. The engine's `crates/core/src/events.rs::load` now loads all four kinds (`country_event` + `news_event` + `state_event` + `unit_leader_event`; 33 `unit_leader_event` and 6 `state_event` definitions became usable as a result). The corresponding delivery path for script effects and on_action was connected in the same batch. | Re-run under schema v2 → v3: `not_engine_loaded = 0` |
| Surplus brace in the original | 1 (formerly `parse_error`; a `stray_brace` warning since v2) | A defect in the original file, harmless to the engine. The audit is stricter than both the game and the engine. | `common/national_focus/TSR_lingguang_incident_joint_branch.txt:420`. `crates/script/src/lib.rs` only warns and `crates/core/src/focus.rs` discards the warning. The Python inventory parser that has since been removed would have failed outright. |

The engine-side case problem has **been fixed** (2026-10-11, approved). `EventData` now keeps both the original spelling `index` and a lowercased mirror `index_folded`, and all script-driven lookups go through `EventData::index_of` (original spelling first, then case-insensitive). The 13 references in the table above therefore trigger as they do in the original. The rule is in [scripting](scripting.md#script-event-id-case). The schema v2 `case_mismatch` warning is kept as a regression witness for this rule (the data and definition spellings really do differ); it is not a defect.

A further **existing loader gap, not yet fixed** was found by the audit (inventory of 2026-10-11): the `random_events = { weight = id }` in original on_action bodies (11 places in `00_on_actions.txt`, including `war_justification.*` in `on_wargoal_expire`; 1 each in MTG and AAT) is not read by the engine at all. `append_root` takes only `effect` and `events`, and weighted-random semantics are not modelled, so these events never fire. Under the convention of "no new features for now", this is recorded here only; it will be connected after separate approval.

<a id="data-audit-tools-懸空引用"></a>

#### Five dangling references in the original (known data defects, not fixed by us)

The audit's 5 errors are exactly these. In all `.txt` files under `events/`, `common/`, `history/` and `dlc/` in this installation, a case-insensitive search that recognises top-level event blocks finds that every ID has **only references and no definitions**. The engine simply does not schedule such a reference (it does not report an error, guess, or create an event itself), which matches the original data, so **no fix is needed**. It is listed here so that later batches treat these 5 as known items, and do not make the audit green by "adding an event definition".

| Reference site | Kind | ID | Defined range in the same namespace | Adjacent evidence |
| --- | --- | --- | --- | --- |
| `common/decisions/formable_nation_decisions.txt:519` | news_event | `EST_events.3` | `.1`–`.901` (`events/NSB_Estonia.txt`) | Gap in the middle: `.2` and `.4` both exist |
| `common/decisions/formable_nation_decisions.txt:18569` | news_event | `news.410` | `.1`–`.409` (`events/NewsEvents.txt`) | One number past the end |
| `events/Poland.txt:1725` | news_event | `NSB_news.201` | `.1`–`.409`, including `.200` and `.301` (`events/NSB_NewsEvents.txt`) | Gap in the middle; the same file's references define only up to `.200`, suspected typo |
| `common/on_actions/00_on_actions.txt:5304` | state_event | `mtg_usa_civil_war_fascists.1000` | `.1`–`.331` (`events/MTG_USA.txt`) | Far beyond the end; `1000` does not fit this namespace's numbering habit |
| `common/on_actions/07_nsb_on_actions.txt:1484` | country_event | `baltic.8` | `.1`–`.7` (`events/Baltic.txt`) | One number past the end; the reference is intended as a notification event after a Baltic state is handed to the player |

Limitation: this installation alone cannot prove that the cause is not the absence of some content pack. However, the definition files for these five namespaces are all in the tree, and the reference sites are mostly "one past the end" or a gap in the middle. The most reasonable explanation is dangling references in the original data itself. Item-by-item evidence (four independent scanning scripts and their output) is in `target/validation/event-audit-attribution/`.

<a id="data-audit-tools-線位兵種擴充依賴"></a>

### Dependencies for expanding line-battalion unit types

The result of the separate Rust inventory layer of that time (`land_unit_inventory.rs`, removed 2026-11-07): 45 files actually read, 158 definitions: 68 support, 36 non-army or unknown group, 54 non-support army. Baseline selectable 31, unselectable 23. Unknown requirements keep diagnostics, and categories are not guessed from tank / chassis substrings.

| Dependency | Unselectable count | To confirm before implementation |
| --- | ---: | --- |
| Reuse existing slots | 6 | camelry, fake_intel_unit, hq_infantry, hq_paratrooper, hq_motorized, bus; check unit groups, technologies, OOB and special-purpose uses. Reusing a slot does not mean zero save-compatibility risk. |
| Armoured / amphibious variants | 15 | Chassis prototypes, TankClass, unit groups and designer mappings. |
| New equipment families | 2 | armored_car, hq_armored_car; stockpile, issuance, production / logistics UI and save compatibility. |

The JSON / TSV files and the 45 input SHA256 values were verified. The inventory added no deployable unit types. The actual unit-type rules are in [line battalions](land.md#line-battalions-families) and [support companies](land.md#support-companies).

<a id="ci-data-policy"></a>

## No-data CI and real-data validation

GitHub runners do not provide proprietary game data. The automatic CI on push and PR runs only `cargo check --workspace --profile iterate --no-default-features --features gui --jobs 4`, which covers the app; it runs no tests, no full data hashing and no multi-configuration builds. Cargo is fixed at 4 jobs.

Only an explicit manual workflow_dispatch with `final_accept=true` runs a single Release GUI synthetic workspace test, plus the required Clippy, architecture and Python tool checks. The jobs' event and input gates separate the automatic check from the manual final-accept, so one manual run does not execute both suites. Data-dependent cases follow the `real-data-tests` classification; when the feature is not enabled they are listed as ignored, and they cannot count as passing on original content.

Daily development pauses the full regression, and all existing tests are kept. Targeted local tests must explicitly name a package and filter; plan and affected only produce plans. Final acceptance is deferred until a candidate completion build in which the agreed features are connected, core gameplay is playable and there are no known blockers. It must be scheduled explicitly by hand; it is not triggered automatically by commit, batch or milestone.

The complete local acceptance entry point is `python scripts/aoww.py accept`, which keeps the existing full checks and requires real data. When `real-data-tests` and `AOWW_REQUIRE_DATA=1` are enabled, missing data, data parse errors and test assertion failures must all fail.

The manual CI's proprietary-data validation, native desktop operation, real external old saves and long-run simulation comparisons are all recorded as NOT_RUN. The local final report likewise lists the actual result or NOT_RUN with a reason for each item. A synthetic test or script PASS does not establish full game acceptance, and does not mean manual items were executed.

<a id="historical-inventory"></a>

## Static inventory tools and evidence use

The one-off parity-audit snapshot of 2026-10-01 was removed on 2026-10-08 (recoverable from git history), and the four `eval/` TSV baselines of the original evaluation batches were removed on 2026-11-21 (also in git history). For a new inventory, use the tools on this page; for current gaps, see the status page.

<a id="诊断解读"></a>

## Diagnostic interpretation

<a id="c1-特工技能与事件来源v164等待本批验证"></a>

### C1 Operative skills and event sources (v164, awaiting validation in this batch)

The current real, independent `OperativeEventData` has 7 definitions: `lar_test.1` at `events/LAR_TestEvents.txt:3–16`, and the six public `operative_leader_event`s at `events/LaR_agent_events.txt:4–96`. All keep the original directory order and option scripts, and none enter the old country or news directories. The original event numbers and the meaning of `Header.events` are kept. The test definition's options include harm and FROM-country political-point effects; the public `.5` adds `operative_double_agent`. The GUI screenshot test explicitly selects the six public notifications and does not mix the test definition into the 12 display images. The five active hooks in `common/on_actions/05_lar_on_actions.txt:5–267` connect to the actual mission capture, operation capture, capture, death and operation completion. Completion includes the escape and linguistics rewards, FRA/ENG nationality counts, achievement flags and their reset, rather than copying only the first two rewards. The created and recruited segments of the original are currently comments.

The independent typed evaluator's THIS is the stable operative actor or the actual operation context. The country block keeps the original ROOT / FROM / FROMFROM. It supports the original `temp_var:` random-list weights, trait modifier conditions, operative flags, nationality and independent delayed notifications. Mission exposure is at the original 40/5/55, and trade and diplomatic pressure at 40/0/60. Operation capture is at the original 45/25/25/5. The hiding and harm time limits read the local NOperatives shortest and longest rules; work is actually paused and resumed at hour boundaries. The capture experience for counter-espionage reads the original +100 and the self / foreign weights 2/1, selecting only one eligible operative.

The skill table `common/unit_leader/00_skills.txt:180–195` keeps the original values for level 1 cost 100, level 2 cost 1000 and the three modifiers. The cumulative or incremental cost, the XP units and the level-up thresholds lack first-party evidence, so **the system does not automatically level up at 100 or 1000**. The default-event ROOT still has an evidence gap; the six current notifications do not read the default ROOT. The original suicide-pill upgrade `common/intelligence_agency_upgrades/intelligence_agency_upgrades.txt:256–273` gives only a 0.1 probability, with no proof of its order relative to the captured hook. At the user's explicit choice on 2026-10-09, on capture the death check is resolved immediately: a death runs only the death hook, and only a survivor runs the captured hook. The official `ignore_death_chance = yes` skips this probability check but keeps the captured hook. A new capture saves a "checked" marker and is not re-rolled the next day. Existing prisoners in old saves without the marker follow the original first-check migration rule, and no capture event is retroactively generated.

Each operative notification has its own `choice_id` and a persistent `next_choice_id`. The existing public query and command field `dispatch_id` carries this choice ID. The hook frame's `dispatch_id` is used only for the original hook's random seed. The immediate transition notice and the next-day capture notice from the same capture cannot accept each other's stale choice commands. The real two-notice transition, the separation of coup State ID and index, and the regression for real day-end visibility in `step_day` await a concentrated run. The current installation's state IDs are contiguous; the coup fixture only changes the in-memory ID of one actual state to a unique value outside the original maximum ID, keeping the actual province, ownership and VP inputs, so as to verify the real day-end call and save readback. It is not described as an existing ID gap in the original. The current native completion hook has no notification. The completion-path regression keeps the original effect and appends a zero-delay notification probe, which must not be described as an extra notification of the original.

Forcibly keeping an operative when a full slot is transferred, with temporary over-capacity allowed, and locking the old seat from the moment of death or transfer for one native recruitment cycle, is an engine policy chosen by the user in this round. It is not proof of the original's undisclosed capacity or lock duration. Ordinary recruitment cannot bypass the seat cap or the locks on existing candidates. A transfer in from an agency-less state only creates an uncreated housing record; it does not free-create an agency or grant an upgrade. The identities are kept when the player actually creates or cancels. Named automatic AI recruitment is not implemented.

Targeted filters `operative_actor_`, `operative_hook_` and `operative_event_`; the native lifecycle and mission-related filters are still retained. Native items require `real-data-tests` and `AOWW_REQUIRE_DATA=1`, and include the real tick_intel, mission and captivity entry points, continuation after saving with 1→8 threads, replay of the JSON option receipt, and drawing of the six events' Chinese and English original GUI assets. The code and tests have been committed to the concentrated validation flow. This is not yet a PASS or a desktop acceptance. GUI images can be output via `AOWW_SHOT_DIR`, and they still need to be actually checked.

`defines(default)` only means the value read equals the hard-coded default; it cannot be used to judge that a file was not read. The script audit lists only the top 50. Lexical occurrence counts, control-routing counts and static directory entries are not gameplay completion rates. The 1939 full start, nation-specific politics, DLC asset mounting and save configuration fingerprints still need to be completed.
