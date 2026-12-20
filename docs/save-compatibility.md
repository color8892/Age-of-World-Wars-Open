# Save Format, Migration and Historical Fixtures

<a id="dev-policy"></a>

## Development policy: no compatibility with old saves (since 2026-10-24)

The user decided that during development the priority is development speed, and old engine saves are no longer supported:

- Loading accepts only the current `VERSION` (`crates/save/src/lib.rs`); any other version is explicitly rejected and not migrated.
- When persistent state changes, change the format directly and bump the version; do not write migrations, old-format projections, downgrade rejection or old-format tests.
- Kept: the full Header check, the save/load round-trip of the current format, and the "continue after saving = continue without saving" consistency test.
- Removed (2026-10-24): the save-version gates in production code, downgrade rejection and the old-version encoding of the checksum, plus about 360 old-format tests. v217 on 2026-10-26 went on to remove the leftover state and the test-only version-selection interface; tests use the current format's `Bin::writer()` directly.
- checksum (since 2026-10-24): `World::checksum` is the hash of the current-format save bytes (after the Header and the data-settings section), written by `Bin::digest_writer()`; this writer ignores save-validation failures and writes all fields anyway, so invalid synthetic test worlds also get a fingerprint. The save fields are the checksum scope; per-subsystem checksum folds are no longer written separately (about 2,000 lines deleted). v203 baseline `3739b8647f591798`; v204 baseline `0dd352aa480266e4`.
- `testkit`'s `project_pre*` / `prepare_legacy_naval_fixture` are no longer in the current source; the earlier list of items not yet cleaned up is out of date. The native characters' `legacy_id`, the current anonymous equipment and the floating-point variable views still have current consumers and are not an old-save compatibility layer.

<a id="current-format"></a>

## Current format

- The version number is only what `VERSION` in `crates/save/src/lib.rs` says; the documentation does not record the number separately, so it cannot go stale. Bump the version directly when persistent state changes, at most once per PR (see [commit conventions](development.md#commits)).
- The field order of `state_all` is the format; a full read/write includes the Header.
- Section markers (v232): `state_all` calls `b.section("name")` before each group of fields. A file that no longer matches the field lists stops at the next marker and names it. Markers are written to save files only, not to `World::checksum`. Put a new field group under an existing marker, or add a marker with a new name.
- Integrity trailer (v229): `save::write` appends `AOWWSUM1` and the 64-hex SHA-256 of the payload, and `save::read` verifies and strips it, so a flipped, cut or padded file is refused before the codec runs. `Bin`/`state_all` bytes and `World::checksum` are unchanged by the trailer. Mutation fuzzing of the codec is `sim/world/save_mutation_tests.rs` (`AOWW_FUZZ_ROUNDS` raises the budget); the load path also rejects division and capital province ids outside the map.
- Records and unit-variant enums that are only read and written field by field in declaration order, with no extra validation, use `#[derive(Serialize, Deserialize)]` plus `serde_saveable!` (leaf crates use `b.serde_inline`) to define their fields, and the data is postcard-encoded; unsaved fields are marked `#[serde(skip)]`. `Saveable` impls with custom validation or branching logic, and `World::state_*`, are still hand-written.
- A failed load does not replace the target World; strings accept only valid UTF-8.
- The per-version change history (v164–v221) is in save format history; the old-save migration and downgrade rules described there no longer apply.

<a id="save-load-validation"></a>

## Load validation

<a id="save-load-validation-原本的問題"></a>

### The original problem

`World::load_from` (`crates/core/src/sim/world/save_state.rs`) used to wait until `state_all` had read the first six sections (`state_map` … `state_forces`) before `base_save_state_valid` compared the lengths of about 90 arrays. But the old-version migrations inside those six sections were already using the freshly decoded arrays. For example, the mission migration for v<19:

```rust
for (c, active) in self.active_missions.iter().enumerate() {
    ...
    self.mission_ever_activated[c][mission.mission_idx as usize] = true;
}
```

If a corrupted v18 save had `active_missions` longer than the number of countries, this would panic out of bounds instead of returning a load error; a regression test has reproduced this panic. In addition, the length list and the reading code were maintained separately, so new fields were easy to miss.

<a id="save-load-validation-修法"></a>

### The fix

`Bin` gains length-checking read methods: `vec_len`, `res_vec_len`, `kits_len`.

- When the number of elements read differs from the expected count, the load fails immediately and the array keeps its original contents; it is neither cleared nor partially filled. Later migrations therefore never use an array of the wrong length.
- The 90 arrays whose lengths `base_save_state_valid` used to check are now checked at read time. Per-country arrays expect `n_countries`, per-province arrays expect `st.land.len()`, and per-state arrays expect `st.states.len()`.
- `base_save_state_valid` no longer lists lengths and keeps only the reference-range checks: controller, capital, overlord, faction, tech-table width, divisions, trade.

The bytes written are unchanged, so `save::VERSION` does not need to be bumped; the fixed-hash test `save_format_of_a_synthetic_world_is_pinned` still passes. Old-version migrations do not change the lengths of these arrays after reading: fields an old version lacks are created directly by the else branch with the correct length, so saves that could be loaded before can still be loaded.

<a id="save-load-validation-規則"></a>

### Rule

When adding a per-country, per-province or per-state save field, use `b.vec_len` / `b.res_vec_len` / `b.kits_len` and pass the expected length; do not use `b.vec`. This way the length check travels with the reading code and no separate list has to be maintained.

<a id="save-load-validation-尚未處理"></a>

### Not yet handled

After loading completes, `load_from` and `state_validate` still each check the later fields, and some rules are duplicated (for example the length and negative values of `state_resources`). The later fields have not been switched to `vec_len` yet. None of this causes a panic; it is only maintenance duplication.

## Validation tightening, 2026-12-15

The binary layout is unchanged. Country script arrays must have one map per
country. Global and country arrays reject malformed names and empty elements.
The string-keyed binary map and set readers reject duplicate entries. A dated
election with an active cadence and a representable first term requires a finite
deadline. Validation skips whole calendar cycles after month-end clamping.
