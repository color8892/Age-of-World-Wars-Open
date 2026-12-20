# Third-party asset licensing (2026-11-07)

This document is not legal advice; have a lawyer review the license list before release. Goal: use ready-made royalty-free or permissively licensed assets for icons, music, sound effects and fonts wherever possible, and make every file traceable.

<a id="規則"></a>
## Rules

- Every third-party file shipped with the game has a row in [`art/licenses.tsv`](../art/licenses.tsv): source URL, author, license, date obtained and sha256.
- The Rust crates linked into the Windows build are listed in [`art/rust-crates.tsv`](../art/rust-crates.tsv) (name, version, licence), generated from the lock file by `python scripts/rust_crate_licenses.py`. `aoww.py check` fails when the list is out of date. The Credits screen shows both lists.
- `python scripts/check_asset_licenses.py` checks the list: fields are complete, the license is on the allow list, and the file exists with a matching hash. Add `--credits FILE` to generate the credits text (listing only licenses that require attribution).
- Allowed licenses: `CC0-1.0`, `CC-BY-3.0`, `CC-BY-4.0`, `OFL-1.1` (fonts), `Apache-2.0`, `PUBLIC-DOMAIN`, `MIT`.
- Not accepted: any `NC` (non-commercial), `ND` (no derivatives), `SA` (share-alike, which would extend to our own assets), terms limited to a specific game engine or platform, and assets with unclear licensing.
- For public-domain music, confirm that the *recording* is also in the public domain, not just the composition; modern recordings of classical pieces often carry their own copyright.
- No assets from the original game (Hearts of Iron IV) are used, and no assets are taken from its mods or wiki.

<a id="建議來源"></a>
## Suggested sources

| Type | Source | License | Notes |
| --- | --- | --- | --- |
| Icons | Kenney (kenney.nl) | CC0 | No attribution needed; consistent style |
| Icons | Material Symbols (`google/material-design-icons`) | Apache-2.0 | General UI icons; the repository is about 5 GB, so take only the SVGs needed; keep the license text, no author attribution needed |
| Icons | game-icons.net | CC BY 3.0 | Thousands of monochrome silhouettes, matching the monochrome icons of the [visual guidelines](ui-style.md); authors must be listed in the credits |
| Music | CC0 items on OpenGameArt and Freesound | CC0 | Confirm the license label file by file |
| Music | Kevin MacLeod (Incompetech) | CC BY | Author and track title must be credited |
| Music | Public-domain recordings from Musopen | Public domain | Check the license page of the specific recording first |
| Fonts | Noto Sans TC | OFL-1.1 | Missing some Simplified Chinese characters and extended Latin letters; see step 3 of the GUI plan |

Source sites may change their licenses; the page as of the date obtained is authoritative, so write the URL and date into the list.

<a id="流程"></a>
## Process

1. The user picks the asset and agrees to the download (file name, source, size).
2. Put it in the corresponding directory, compute the sha256 and add a row to the list.
3. Run `check_asset_licenses.py`; commit only after it passes.
4. Before release, generate the credits with `--credits` and put them on the "Credits" screen.

<a id="尚未做"></a>
## Not done yet

- Audio: reading the original game's audio was removed (2026-11-07), so the game is currently silent. Audio is read only from `music/` and `sound/` of a `source = own` content pack (reusing the `.asset` and playlist syntax) or from the configured `audio_root`. Our own content pack already has 8 Kenney Interface Sounds effects (CC0, registered) in `content/audio/sound/ui/`, defined in `content/audio/sound/ui.asset`; effects such as `click_default` can be played, and the tests decode every file. No music yet.
- Icon mapping table: map roughly 400–600 topics to files in the icon library.
