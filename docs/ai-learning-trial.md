# Learned attack decision: trial design

Status: design only, nothing is implemented. Step 0 measured: too slow as designed, paused.

The rule-based AI (see [AI rules](ai.md)) stays the default everywhere. This note defines the
smallest trial of a learned model, so that "does it beat the rule" can be answered with numbers
before any engine change.

## Scope

One decision: whether a non-manual border division attacks an adjacent enemy province or holds.
Today this is the engine heuristic `ai_attack_min_ratio` (own stack's attack × terrain, fort and river modifiers ≥
ratio × target defence). Frontline allocation, templates, production and diplomacy are not touched.

## Model

- Input per (own province, target province), about 10 numbers: own and target defence strength,
  fort level, terrain defence, supply ratio, organisation ratio, divisions on each side, air
  superiority, whether the target is a capital or victory point.
- Output: one score; attack when it exceeds 0.
- Tiny MLP (10 → 16 → 1, about 190 weights) with fixed-order `f32` arithmetic: no threads inside
  an inference, no fused or reordered sums, so results stay bit-for-bit identical at 1 and 8 threads.
- Weights live in a plain file beside the data. No file, or the option off: the heuristic runs.
  Off by default; the saved game records which attack rule was used.

## Training (outside the engine)

- Evolution strategy (CMA-ES) over the weights: the simulation is not differentiable and 190
  parameters suit it. Candidates are scored by running the limited-war scenarios of `eval --scenario`
  headless, from fresh worlds, with the model on one side and the heuristic on the other.
- Fitness: net provinces gained, minus own division strength lost relative to the enemy's, over a
  fixed number of days. Both sides' seats are swapped so the model is not trained for one side.
- Held-out check: scenarios the training never used (for example train on poland and finland, test
  on west and pacific).

## Cost (step 0 measured, 2026-12-10)

`eval --scenario poland`, 8 threads, original data, fast build: loading takes about 9 s and each
simulated day about 0.5 s, because the whole world is simulated, not only the two belligerents.
One 60-day evaluation is about 30 s plus the load. A generation of 32 candidates is about 16
minutes on one queue, so 100 generations is more than a day. Running candidates in parallel does
not help much: each run already uses 8 threads.

Results also saturate early. Poland scores (attacker/defender) 74/39 at 30 days, 72/17 at 60 and
73/10 at 90; Finland is gone by day 60 (159/13, then 164/-15). Most of the signal is in the first
30 to 60 days, and one-sided scenarios give a weak gradient.

Conclusion: not feasible as designed. It needs a cheaper evaluator first (for example a world
that simulates only the belligerents, or a land-combat-only loop), which is its own piece of work
and would change what is being trained on. Until then the heuristic stays and the trial is paused.

## Acceptance gates

1. Determinism: the 1/8-thread consistency check passes with the model loaded; save and load
   continue identically.
2. Against the heuristic on held-out scenarios: at least equal net provinces and not worse strength
   exchange in most scenarios, with the numbers recorded; otherwise the heuristic stays.
3. No change to the game when the option is off (existing checksums unchanged).

## Limits to state plainly

- The weights are not explainable per decision, unlike the data-driven rules; this is why the
  option is separate and off by default.
- A model trained on the engine's own combat rules learns the engine, not the original game.
- The trial says nothing about frontline allocation or strategic plans.
