# Age of World Wars documentation index

Start with the [current status](current-status.md). It also holds the [next steps](current-status.md#active-line) and their [acceptance criteria](current-status.md#priorities). Dated reports through 2026-12-15 were removed on 2026-12-19 and are only in the git history.

| Entry | Contents |
| --- | --- |
| [Current status](current-status.md) | Current scope of development, latest validation and remaining gaps |

## Game systems and development

| Entry | Contents |
| --- | --- |
| [Land forces, templates and land combat](land.md) | Templates, land combat, tactics, training, equipment use and railway guns |
| [Equipment, designs and issuing](equipment.md) | Production, designs, MIOs, stockpiles, sources and licences |
| [Air force, air transport and paradrops](air.md) | Aircraft, missions, wings, carrier aircraft, accidents, air transport and air volunteers |
| [Navy, dockyards and sea transport](navy.md) | Ships, refits, repair, naval combat, landings and transport |
| [Economy, energy and supply](economy-supply.md) | Factories, coal, energy, railways, hubs, shipping and fuel |
| [Country, politics, diplomacy and intelligence](country.md) | Research, characters, diplomacy, peace, occupation and intelligence |
| [Script syntax and execution contract](scripting.md) | Scopes, conditions, effects, variables and lifecycles |
| [CLI and player JSON interface](player.md) | Commands, queries, command receipts, versions and the replay window |
| [Command-stream recording and replay](replay.md) | `--record`, `aoww replay`, the record format, digest checks and current limits |
| [Command contracts and known limits](command-contracts.md) | Domain enums, error returns, indexed batch rejections and no-op / partial-apply boundaries |
| [MIO player management](player.md#mio-management) | Own traits, policies, costs and cooldown pre-checks |
| [GUI and native automation](gui.md) | Control categories, information panels and desktop acceptance scope |
| [Game data, DLC and packaging](data.md) | Data paths, mounting, content checks and configuration fingerprints |
| [AI rules and evaluation](ai.md) | Current rules, boundaries and evaluation switches |
| [Map replacement](map-replacement.md) | What separates the open-data map prototype from a map that stands alone, and the order to close it |
| [Learned attack decision trial](ai-learning-trial.md) | Design of a small learned model for the attack choice (not implemented) |
| [Development, builds and acceptance](development.md) | 16 local jobs, 4 CI jobs, quick regressions and full acceptance |
| [Compile-time and performance baseline](performance-baseline.md) | `aoww baseline` re-measurement and the recorded numbers |
| [Core split plan (analysis)](core-split-plan.md) | Module dependency analysis, blockers and a staged plan to split `aoww-core` for faster builds |
| [World split: domain boundaries and views](world-split.md) | Which domain owns each `World` field, the cross-domain write and host-method ratchets, and the view pattern |
| [Static-verification rules inventory](static-rules-inventory.md) | Completed record of the 18 rules rewritten from static verification to engine rules (batch E) |
| [Core and application architecture](architecture.md) | Core, application, semantic queries and the Snapshot boundary |
| [Project controls](ui-controls-own.md) · [Original layout controls](ui-controls.md) | Static per-window reports and [regeneration instructions](gui.md#ui-function-audit) |
| [Graphics and display settings](graphics-settings.md) | Engine rules for display settings such as multisampling and texture quality |

## Earlier reviews and measurements

| Entry | Contents |
| --- | --- |
| [Stage 2 acceptance, 2026-12-12](stage2-acceptance.md) | Release results, performance comparisons, open issues and the day 150 baseline difference |

## December 2026 review and performance records

| Stage | Reports | Measurements |
| --- | --- | --- |
| First improvements | [P0 and P1 architecture review](architecture-p0-p1.md) | [First comparison CSV](bench-improvements.csv) · [Second comparison CSV](bench-round2.csv) |
| Stage 2 | [Acceptance and handoff](stage2-acceptance.md) | [Paired benchmarks](stage2-acceptance.md#效能) |
