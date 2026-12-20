# Icon requirements spec (tool-generated)

Categories are suggested values; counts come from this run's input. "runtime observed" means there is a record of a use request; it does not mean the icon was displayed successfully.

Valid mounted source: yes
Runtime records: provided (partial historical records)

Historical R3, GER, original / pack / placeholder each have 49 partial desktop records; the collector did not finish all steps, so this cannot prove the current version, multiple countries or acceptance of every interaction.
For sources and line-by-line mapping see `target/icons/usage-manifest.json` and `usage-provenance.tsv`; the complete raw merge is `usage.tsv`.
The runtime figures in this table include only sprites and known UI image families; raw records for maps / models / fonts etc. are still kept, but are not treated as icon art requirements or as evidence of successful display.
The static input keeps 12 bracket-structure diagnostics, which may leave some source evidence incomplete; there is also 1 reminder about a lexical-only Rust scan, see `target/icons/summary.json`. Do not treat this table as a complete parse or as display acceptance.

| Shared ID | Type | Suggested pixels | Original names | With records | Awaiting manual review |
| --- | --- | --- | ---: | ---: | ---: |
| decision_default | decision | 64×64 | 642 | 20 | 0 |
| event_default | event | 512×256 | 974 | 0 | 0 |
| flag_default | flag | 128×80 | 555 | 550 | 0 |
| focus_default | focus | 96×96 | 6399 | 58 | 0 |
| global_placeholder | awaiting manual classification | to be decided | 13369 | 580 | 13369 |
| idea_default | idea | 64×64 | 4013 | 10 | 0 |
| interface_default | interface | 64×64 | 1121 | 144 | 0 |
| portrait_default | portrait | 156×210 | 67 | 4 | 0 |
| technology_default | technology | 128×96 | 5526 | 311 | 0 |
| trait_default | trait | 64×64 | 864 | 15 | 0 |
| unit_default | unit | 64×64 | 119 | 11 | 0 |

Each category default is only a first-stage resolution default; it does not mean the final art needs only one image. Frames, button states, animation frames and nine-slice details are in inventory.tsv; per-item sources are in evidence.tsv.
In sprite-metadata.tsv, width/height is the full horizontal strip; kind=plain/cornered, tiling_center=true/false, and unknown sizes are left empty.
icon-mappings.pdx outputs only exact categories whose content semantics are confirmed or manually assigned; guesses from name keywords and rows awaiting manual review never become resolution rules.
mapping = { name = "GFX_x" category = "technology" shared_target = "technology_default" }; a direct image name uses image:normalized-path.
shared_target is the shared target ID; when the icon pack does not define that ID, a category placeholder should still be generated, and it must not be reported as loaded final art.
Fine-grained national focus, spirit, decision, technology, unit, character, event and interface categories need manual review; 600–1,000 images is a budget target, not an accepted count.

## Texture-directory classification (2026-12-10)

`python scripts/icon_classify.py` adds one exact mapping to `art/icon-mappings.pdx` (between the `BEGIN`/`END texture-directory classification` markers, replaced on each run; `--check` fails when the file is stale) for every sprite in `sprite-metadata.tsv` that has no mapping yet, by the directory of its texture in the original `interface/*.gfx`: `gfx/interface/ideas` idea, `technologies` technology, `goals` focus, `decisions` decision, `traits` trait, `military_industrial_organization` mio, `military_raids` raid, `gfx/event_pictures` event, `gfx/leaders` and `gfx/aces` portrait, `gfx/flags` flag, any other `gfx/interface`, `gfx/texticons` and `gfx/keyicons` interface. The first run classified 25,043 sprites (interface 8,101, idea 5,361, technology 4,460, focus 3,263, portrait 2,965, mio 327, trait 224, decision 147, event 117, raid 78); 594 stay unclassified (516 have no texture in the `.gfx` files). The table above predates this run and the inventory tool that made it was removed; categories are presentation defaults, not art.
