# Age of World Wars

**Public source snapshot · Windows · In development**

[Code: MPL-2.0](LICENSE) · [Artwork and content rights](ASSETS.md) · [Third-party notices](art/licenses.tsv)

This edition contains the engine and a minimal sample pack. It excludes private development history, external game data and external sprite inventories. Some interface elements use fallback graphics. The development notes describe the upstream environment and may refer to checks and content outside this snapshot.

A single-player grand strategy game and simulation engine written in Rust, set in the world wars of the twentieth century. It is still in development: rules, interfaces and the save format keep changing, and saves from earlier versions are not loaded.

## Design goals

- **CLI first**: the game must be playable through text commands, and flows can be replayed from scripts, which makes debugging and verification easy.
- **Maintainability**: the simulation core is kept apart from the interface, so the CLI and the graphical interface share the same rules; coupling inside the core is still being reduced.
- **Learning Rust**: the project is a way to learn the language, using ownership and type checking to lower the risk of memory and concurrency bugs.

## Current features

- Simulation of countries, diplomacy, research, production, supply, and land, naval and air forces, plus a computer AI.
- A graphical interface, and a text CLI that takes one command per line, prints JSON and can replay a script file.
- Game data loading, script parsing, saving and loading.
- Simulation performance measurement, save-and-continue checks, and result consistency checks across thread counts.

## Project layout

Crate folders live under `crates/` without the `aoww-` prefix (`crates/core` is package `aoww-core`).

| Crate | Responsibility |
| --- | --- |
| `aoww-core` | Data loading, simulation coordination, script execution, saves and state wiring; `World`'s state is in `aoww-world`, see [architecture](docs/architecture.md#domain-modules) |
| `aoww-query` | Downstream read-only state queries, map colors and UI view projections |
| `aoww-world` | `World` state structs, save layouts and runtime snapshots |
| `aoww-sim-intel`, `aoww-sim-economy`, `aoww-sim-politics`, `aoww-sim-naval-air`, `aoww-sim-land`, `aoww-sim-ai` | Domain simulation crates split out of `aoww-core` |
| `aoww-types`, `aoww-data`, `aoww-rules` | Shared types, data definitions and pure rule formulas |
| `aoww-save` | The save codec |
| `aoww-economy`, `aoww-logistics`, `aoww-country`, `aoww-diplomacy`, `aoww-intel` | Domain state and rules split out of the simulation |
| `aoww-tactics`, `aoww-air-combat`, `aoww-air-service`, `aoww-navy`, `aoww-operatives` | Combat, air, naval and operative rules |
| `aoww-script` | Parsing of the text format of data files |
| `aoww` | Graphical interface, CLI and application flow |

## Running

Use the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml). The project targets Windows only and needs the MSVC C++ toolchain, the Windows SDK and a graphics driver.

The repository includes a small original content pack in `content/own/` for headless play. A development build with `original-data` can also read compatible local data supplied through `--game PATH` or `AOWW_DATA_DIR`.

From the repository root, in PowerShell:

Graphical interface with a content pack that includes map textures. See [map generation and installation](docs/map-replacement.md).

```powershell
cargo run --release -- play --pack open_map_1936
```

Text interface (`help` lists the actions and queries, see [CLI](docs/player.md#cli-windows)):

```powershell
cargo run --release --no-default-features --features app -- cli --game content/own
```

Run commands line by line from a text file:

```powershell
cargo run --release --no-default-features --features app -- cli --game content/own --country AAA --threads 8 --script route.txt
```

When `--country` is omitted, the player entry points use the saved active country, an eligible bookmark default, or the first living country by tag.

### Build output location

Builds go to `target/`. To keep the large intermediate files outside the checkout on your machine, pick a new or empty directory and first claim it for this checkout, before any Cargo build writes there (a directory that already has files cannot be claimed):

```powershell
python scripts/aoww.py dev --build-dir D:/aoww-build
```

Then create the git-ignored `.cargo/config.local.toml` pointing to it:

```toml
[build]
build-dir = "D:/aoww-build"
```

Executables and reports stay in `target/`. Cache cleanup needs the same path (`python scripts/aoww.py trim --build-dir D:/aoww-build`); see [development and testing](docs/development.md#validation) for cache maintenance.

## Checks

Development tools run through `python scripts/aoww.py` (`--help` lists the subcommands). They need Python 3 and, for the lint and type checks, the packages in [requirements-dev.txt](scripts/requirements-dev.txt).

| Command | Purpose |
| --- | --- |
| `python scripts/aoww.py dev` | Compile check while editing |
| `python scripts/aoww.py check` | Architecture rules, documentation links, toolchain sync, Python lint and types, whitespace |
| `python scripts/aoww.py quick` | Bounded synthetic regressions, no game data needed |
| `python scripts/aoww.py accept` | Final acceptance of a candidate build; needs game data and takes hours |
| `python scripts/aoww.py trim` | Remove old incremental build caches |

For local validation see [Development](docs/development.md). The workflow is manual only. No private runner is connected.

## Next steps

Keep reducing the coupling between core state and systems, unify commands and error feedback, and improve the AI, performance and the full play flow. The long-term goal is to replace all data and assets with original ones.

## Documentation

- [Core and interface architecture](docs/architecture.md)
- [CLI and player interface](docs/player.md)
- [Development and testing](docs/development.md#validation)
- [Current progress and known limits](docs/current-status.md)

## License

Copyright © 2026 color8892 and the respective contributors.

The project source code is available under the [Mozilla Public License 2.0](LICENSE). The license applies to the code files described in [ASSETS.md](ASSETS.md). Original artwork and game content are reserved. Third-party material retains its own terms. This is a source release, not a license to redistribute the complete game with its assets.
