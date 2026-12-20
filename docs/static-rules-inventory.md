# Static-verification rules inventory

All 18 rules wired in before 2026-10-25 from static verification against the original executable (instruction reading, native contracts, "native static basis") have been rewritten as self-designed, explainable engine rules whose parameters come from the local defines (rule-source principle, [dependency list](design-commercial-independence.md#二程式與文件中的原版衍生內容), batch E, completed 2026-11-28). This page keeps the completed work list. It changes no code.

<a id="how-counted"></a>

## How the list was made (2026-11-27)

The dependency list used to say "about 130 places marked static". That count was taken on the Chinese documents before translation and matched every `靜態／static`, including the game's static modifiers (`common/modifiers/00_static_modifiers.txt`), the `Static` world struct and static UI inventories, none of which are rule sources. This inventory searched the current documents for the actual evidence markers: "native static basis / evidence / audit / instruction", "statically", "native contract / evidence", `target/validation/*native*` evidence directories and "matches vanilla static". That gives 66 passages, grouped below into 18 rules. Passages that only cite a define value, a public wiki page or a developer announcement are data or public sources, not static verification; they are listed under [not in scope](#not-in-scope).

Each row gives where the rule is described, what the static evidence decided, and the rewrite: the engine rule to state instead, which parameters it reads, and how to check it. "Priority" weighs how much of the simulation the rule touches against how far the current text leans on executable equivalence.

<a id="rewrite-pattern"></a>

## The rewrite, rule by rule

For every row the work is the same:

1. State the rule in the domain document as **engine rule**, in plain terms (what happens, in what order, with which parameters), with no reference to executable behaviour, instruction order or native enums.
2. Keep parameters that come from the user's local defines or content files, read through the existing typed loaders; constants that only existed to match the executable (entity-rank phases, raw 1/100,000 truncation, descriptor-ID orders) become engine choices or go away.
3. Remove the claims of executable equivalence and the links to `target/validation/*native*` static evidence from the document (the evidence stays in the validation archive; it just stops being the rule's source).
4. Retune where the behaviour changes, with `aoww eval` scenarios and the determinism matrix; a change of results is expected and is recorded as a rule change, not a regression.

<a id="air"></a>

## Air

| # | Rule | Where | What the static evidence decided | Rewrite as engine rule | Priority |
| --- | --- | --- | --- | --- | --- |
| A1 | Anti-air damage reduction curve (**done 2026-11-27**, [rule](air.md#cas-aa-curve)) | [air.md](air.md) (damage reduction and its sources, around the 55 % / 75 % calibration) | The curve shape `0.75 × AA^1.5 / (AA^1.5 + 625)` "per vanilla static evidence"; scaling inputs to 100,000 | Keep a saturating reduction curve as an engine rule with three named engine parameters (cap, exponent, half-point); drop the fixed-point scaling that only mirrored the executable; explain it from the public calibration (55 % / 75 %) rather than from instructions | High |
| A2 | CAS loss order and random draws (**done 2026-11-27**, [rule](air.md#cas-loss-model)) | [air.md](air.md) section "Physical Model Ordering and RNG Source Verification for CAS" | Shared land/CAS RNG state, draw order, an 8-hour rescheduling divisor, the `SCALE` / `PLANES` / `PLANES_FACTOR` consumption chain and `FINAL_DAMAGE` | Define the engine's own CAS loss model: per hour, counter-based deterministic draws per wing and model (as now), an engine cadence, and one documented damage formula; the three **PROVISIONAL_GUESS** formulas become engine rules with their parameters listed. Drop the open "consumption chain" questions | High |
| A3 | Static anti-air against bombers and transports (**done 2026-11-28**, [rule](air.md#regional-air-movement-20261011)) | [air.md](air.md) bombing and "Independent Transport AA" | Already an estimate from published coefficients; only the wording leans on missing "closed-source" formulas | Relabel as engine rules (they already are); keep the define coefficients | Low |

<a id="country"></a>

## Country, politics and scripting

| # | Rule | Where | What the static evidence decided | Rewrite as engine rule | Priority |
| --- | --- | --- | --- | --- | --- |
| C1 | Targeted decision lifecycle (**done 2026-11-28**, [rule](country.md#targeted-lifecycle-rule)) | [country.md](country.md#targeted-lifecycle-rule) (runtime, candidate materialisation, bootstrap and clocks), [scripting.md](scripting.md) `activate_targeted_decision` | Candidate proxy roots, list filtering, country link-rank generation, fresh/load bootstrap forcing one E8/100 step, hourly updates by entity rank `% 24`, state 0 → 1 → 2 gates and callback order | A daily lifecycle: candidates evaluated once a day in country order, state available → active → cooldown with timers in days, callbacks in a fixed documented order; no entity-rank phases or E8 bootstrap step | High |
| C2 | Relation publication (**done 2026-11-28**, [rule](country.md#relation-publication-rule)) | [country.md](country.md) (relation publication, "static instruction verification") | Publication order and timing of bilateral relations, TBB synchronisation | Publish relation changes at a defined point of the day in country-pair order; document which changes are visible the same day | Medium |
| C3 | Script value arithmetic (**done 2026-11-28**, [rule](scripting.md#script-numbers)) | [country.md](country.md) (days evaluation of scoped variables) | Raw values divided by 100,000 and truncated toward zero into the low 32 bits; Lua binary64 → i64 conversion | One engine fixed-point convention for script numbers (scale, rounding, range), stated once in [scripting.md](scripting.md) and used everywhere | Medium |
| C4 | Country tag loading order (**done 2026-11-28**, [rule](country.md#country-tag-loading-rule)) | [country.md](country.md) (country tag loading) | "First valid declaration wins" and native flat `.txt` byte ordering | Keep "first declaration wins, later files override fields" as an engine load rule with the file order defined by the engine's sorted loader | Low |
| C5 | Character trait removal and swaps (**done 2026-11-28**, [rule](country.md#political-trait-rule)) | [country.md](country.md) (`remove_trait`, `swap_ruler_traits`) | Hole filling from the list tail, append-then-delete swaps, no deduplication | Stable removal and in-place replacement; duplicates rejected; the list order is the order traits were gained | Low |
| C6 | Modifier source registry and row order (**done 2026-11-28**, [rule](country.md#modifier-aggregation-rule)) | [country.md](country.md) (nine-family caching, descriptor rows) | Ideology DB slot dispatch, pre-ideology dynamic registration, rows stored by unsigned descriptor ID ascending | Aggregate modifiers by key name in a fixed source order (ideas, technology, characters, decisions, dynamic, balance of power); no descriptor-ID ordering | Medium |
| C7 | Starting compliance and compliance floor (**done 2026-11-28**, [rule](country.md#compliance-resistance-rule)) | [country.md](country.md) (starting compliance, compliance floor) | Signed 1/100,000 raw sums per source with overflow checks, then 1/100 of a percentage point | Compliance as an engine percentage with one documented rounding step; keep the source list and the floor rule | Medium |
| C8 | War goal expiry scopes (**done 2026-11-28**, [rule](country.md#wargoal-expiry-scope-v197)) | [country.md](country.md#wargoal-expiry-scope-v197), [scripting.md](scripting.md) `on_wargoal_expire` | Initial THIS / ROOT / FROM = holder, PREV = target, "verified via matching vanilla static audits" | State the scope assignment as the engine's hook contract (it is a reasonable reading of the content scripts); remove the audit references | Low |
| C9 | Truce on white peace (**done 2026-11-28**, [rule](scripting.md)) | [country.md](country.md) peace conference, [scripting.md](scripting.md) `white_peace` | Native base truce duration used directly | Already a define (`BASE_TRUCE_PERIOD`); relabel as engine rule | Low |
| C10 | Spymaster costs and operative slots (**done 2026-11-28**, [rule](country.md)) | [country.md](country.md) (spymaster) | Define values plus the FI-or-PP choice by DLC | Defines are data; make the FI / PP choice an engine rule now that every DLC is part of the base data | Low |

<a id="economy"></a>

## Economy and supply

| # | Rule | Where | What the static evidence decided | Rewrite as engine rule | Priority |
| --- | --- | --- | --- | --- | --- |
| E1 | Energy production, demand and coverage (**done 2026-11-27**, [rule](economy-supply.md#energy-rule)) | [economy-supply.md](economy-supply.md#energy-rule) | Coal gain applied only to coal, base energy added after it, national and state modifiers added, one shared coverage ratio for the three input categories, fixed-point merge arithmetic | One engine energy formula in plain terms (production, demand, coverage, category priority), parameters from defines; drop the goal of matching fixed-point precision | High |
| E2 | Modifier aggregation with thresholds (**done 2026-11-27**: hysteresis kept as an engine rule from content `margin`) | [economy-supply.md](economy-supply.md) (30 static evidence files, `compliance_40`) | Copy-then-add rows, per-source truncation, threshold hysteresis (remove at `threshold − margin`, add at `threshold`), group-average core compliance | Keep threshold modifiers with an explicit engine hysteresis margin and averaging rule; aggregation per [C6](#country) | Medium |
| E3 | `local_factories` counting (**done 2026-11-27**: one usable share in every path, capped at 1) | [economy-supply.md](economy-supply.md) (energy counting) | `max(0, 1 + local_factories)` entering both factory count and demand, no cap | Decide the engine rule (count and demand both scaled, or only demand) and retune energy with it | Medium |
| E4 | Captured hub trucks (**done 2026-11-28**, [rule](economy-supply.md#captured-hub-trucks)) | [economy-supply.md](economy-supply.md) (hub truck disposal) | Static checks of disposal and donor fields | Engine rule for what happens to trucks of a captured hub (lost, captured share, or returned), with conservation of physical lots | Low |

<a id="equipment-navy-land"></a>

## Equipment, navy and land

| # | Rule | Where | What the static evidence decided | Rewrite as engine rule | Priority |
| --- | --- | --- | --- | --- | --- |
| Q1 | Licence acceptance (**done 2026-11-28**, [rule](equipment.md#licence-acceptance-rule)) | [equipment.md](equipment.md) (licence status check) | Sign of the technology-base deduction, model-only scope, integer `>= threshold` gate | An engine acceptance score: listed terms with define weights, accepted at or above a threshold; sub-licensing an engine decision | Medium |
| N1 | Repair capacity ratio (**done 2026-11-28**, [rule](navy.md)) | [navy.md](navy.md) (repair capacity) | Each "native static effect" multiplied by the capacity ratio and modifier factors | State the repair formula as an engine rule; keep the content's base repair values as data | Low |
| L1 | Organisation damage die and marching under enemy air (**done 2026-11-28**, [rule](land.md)) | [land.md](land.md) (organisation damage, marching air superiority) | Native defence/breakthrough curves and a −30 % speed constant; a six-sided die for organisation damage from public wiki rules | The die is already a public rule: relabel. Marching penalty: engine curve with named parameters | Low |

<a id="not-in-scope"></a>

## Not in scope

- Values read from the user's local `common/defines` or content files (for example `ANTI_AIR_PLANE_DAMAGE_CHANCE`, `BECOME_SPYMASTER_PP_COST`): they are data, read at run time, and stay.
- Public sources (developer announcements, wiki pages): usable as explanations, as A1 and L1 already do.
- The game's static modifiers, the `Static` world struct, static UI control inventories and `docs/ui-controls.md`.
- Ship variant parent versions (`navy.md`): they follow the content's history files, not the executable.

<a id="order"></a>

## Suggested order

1. **E1 + E2 + E3 together**: energy touches every factory every day and is where the documents lean hardest on fixed-point equivalence.
2. **A1 + A2**: air combat, including the provisional formulas the user authorised.
3. **C2 / C3 / C6 / C7** (done 2026-11-28): the shared numeric conventions, then **C1** (done 2026-11-28), the targeted-decision lifecycle that depends on them.
4. The low-priority rows in one documentation pass (done 2026-11-28; C5 changed the trait rules in code).

Each step is its own batch with concentrated validation; the determinism baseline is re-recorded where results change.
