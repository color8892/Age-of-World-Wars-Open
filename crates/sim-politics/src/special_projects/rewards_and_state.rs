use super::{
    Bin, CommandError, CountryId, NONE, PERCENT, PoliticsHost, ScientistRole, ScientistTrait, SpCtx, World, add_breakthrough,
    add_scientist_xp, assign_scientist_check, generate_scientist, project_state, project_state_mut, push_scientist_character,
    refresh_technology_effects, scientist_country, scientist_facility, scientist_level, scientist_recruit_cost, scientist_trait_sum,
    sp_context, special_project_completed, special_project_start_check,
};
use crate::world_view::split_special_projects;
use aoww_types::rng::{self, Stream};
use aoww_world::SpecialProjectState;

pub fn start_special_project(w: &mut World, host: &dyn PoliticsHost, c: u16, f: usize, p: u16) -> Result<(), CommandError> {
    let cost = special_project_start_check(w, host, c, f, p)?;
    start_special_project_in(split_special_projects(w).0.sp, c, f, p, cost);
    Ok(())
}

/// Pays the checked breakthrough cost and starts the project in the facility.
pub fn start_special_project_in(sp: &mut SpecialProjectState, c: u16, f: usize, p: u16, cost: Vec<(u8, i64)>) {
    if let Some(row) = sp.sp_breakthrough.get_mut(c as usize) {
        for (s, need) in cost {
            if let Some(slot) = row.get_mut(s as usize) {
                *slot -= need;
            }
        }
    }
    super::project_state_mut_in(sp, c, p).paid = true;
    if let Some(fac) = sp.sp_facilities.get_mut(f) {
        fac.project = Some(p);
        fac.days = 0;
    }
}

/// The facility goes back to basic research.
fn stop_facility_project_in(sp: &mut SpecialProjectState, f: usize) {
    if let Some(fac) = sp.sp_facilities.get_mut(f) {
        fac.project = None;
        fac.days = 0;
    }
}

/// Stops the facility's project; its progress stays with the country.
pub fn cancel_special_project(w: &mut World, host: &dyn PoliticsHost, c: u16, f: usize) -> Result<(), CommandError> {
    if w.alive.get(c as usize) != Some(&true) {
        return Err(CommandError::Invalid("invalid or inactive owner".into()));
    }
    let fac = w.strategic.special_projects.sp_facilities.get(f).ok_or_else(|| CommandError::invalid("no such facility"))?;
    if fac.country != c || w.controller.get(fac.province as usize) != Some(&aoww_types::CountryId(c)) {
        return Err(CommandError::Forbidden("not your facility".into()));
    }
    if fac.project.is_none() {
        return Err(CommandError::Forbidden("facility has no active project".into()));
    }
    stop_facility_project_in(split_special_projects(w).0.sp, f);
    host.reconcile_supportive_scientists(w);
    Ok(())
}

/// Puts a scientist in a facility (or takes the current one out with `None`).
pub fn assign_scientist(w: &mut World, host: &dyn PoliticsHost, c: u16, f: usize, s: Option<u32>) -> Result<(), CommandError> {
    assign_scientist_check(w, host, c, f, s)?;
    if let Some(fac) = split_special_projects(w).0.sp.sp_facilities.get_mut(f) {
        fac.scientist = s;
    }
    Ok(())
}

/// Recruits a scientist with level 1 in `spec` (estimate: the game rolls skills), and with
/// `RECRUIT_SCIENTIST_ONE_TRAIT_CHANCE` one trait that suits it.
pub fn recruit_scientist(w: &mut World, host: &dyn PoliticsHost, c: u16, spec: u8) -> Result<usize, CommandError> {
    if w.alive.get(c as usize) != Some(&true) || w.people.characters.get(c as usize).is_none() {
        return Err(CommandError::Invalid("invalid or inactive owner".into()));
    }
    let sp = w.st.special_projects.clone();
    let id = sp.specializations.get(spec as usize).ok_or(CommandError::Invalid("unknown specialization".into()))?.clone();
    let cost = aoww_types::cast::f64_to_i32((scientist_recruit_cost(w, host, c) * 100.0).round());
    let pp = w.politics.political_power.get_mut(c as usize).ok_or(CommandError::Invalid("invalid owner".into()))?;
    if *pp < cost {
        return Err(CommandError::forbidden("not enough political power"));
    }
    *pp -= cost;
    let mut role = ScientistRole { skills: vec![(id, 1)], traits: Vec::new() };
    let n = w.strategic.special_projects.sp_scientists.len() as u64;
    if rng::unit(Stream::SpecialProject, &[0, u64::from(w.day), c as u64, n]) < w.st.defines.sp_recruit_trait_chance as f64 {
        let fits: Vec<&ScientistTrait> = sp
            .traits
            .iter()
            .filter(|t| t.specializations.is_empty() || t.specializations.contains(&spec))
            .filter(|t| {
                t.available.as_ref().is_none_or(|trigger| host.trigger_with_country_from(w, trigger, CountryId(c), c) == Some(true))
            })
            .collect();
        if !fits.is_empty() {
            let pick =
                aoww_types::cast::f64_to_usize(rng::unit(Stream::SpecialProject, &[1, u64::from(w.day), c as u64, n]) * fits.len() as f64);
            if let Some(trait_def) = fits.get(pick.min(fits.len() - 1)) {
                role.traits.push(trait_def.id.clone());
            }
        }
    }
    let s = generate_scientist(w, c, &role);
    keep_only_specialization_in(split_special_projects(w).0.sp, s, spec);
    Ok(s)
}

/// Recruits know only their field: the other specializations stay at 0.
fn keep_only_specialization_in(sp: &mut SpecialProjectState, s: usize, spec: u8) {
    if let Some(sci) = sp.sp_scientists.get_mut(s) {
        for (k, level) in sci.levels.iter_mut().enumerate() {
            if k != spec as usize {
                *level = 0;
            }
        }
    }
}

/// Marks an output's hidden technology researched (its unlocks and battalion bonuses).
pub fn grant_special_project_tech(w: &mut World, host: &dyn PoliticsHost, c: u16, t: u16) {
    let Some(row) = w.research.researched.get_mut(c as usize) else { return };
    if row.len() <= t as usize {
        row.resize(w.st.tech.techs.len(), false);
    }
    let Some(slot) = row.get_mut(t as usize) else { return };
    if *slot {
        return;
    }
    *slot = true;
    refresh_technology_effects(w, host, CountryId(c));
}

/// Completes a project: its output, its technology, and in a facility the scientist's
/// `DEFAULT_PROJECT_COMPLETION_SCIENTIST_EXPERIENCE_GAIN`; the facility returns to basic research.
pub fn complete_special_project(w: &mut World, host: &dyn PoliticsHost, c: u16, p: u16, facility: Option<usize>, scripted: bool) -> bool {
    if special_project_completed(w, c, p) || w.st.special_projects.projects.get(p as usize).is_none() {
        return false;
    }
    if project_state(w, c, p).is_some_and(|s| s.pending_output.is_some()) {
        return false;
    }
    // Capture the actual aid roster before completion effects can stop the
    // project, remove a facility, or reconcile its support bindings.
    let support_xp = if scripted {
        Vec::new()
    } else {
        facility
            .and_then(|f| w.strategic.special_projects.sp_facilities.get(f))
            .filter(|f| f.country == c && f.project == Some(p))
            .map_or_else(Vec::new, |f| host.supportive_completion_xp(w, f.province, p))
    };
    let previous = project_state(w, c, p).cloned();
    let state = project_state_mut(w, c, p);
    state.completed = true;
    state.progress = state.progress.max(100 * PERCENT);
    let sp = w.st.special_projects.clone();
    let Some(def) = sp.projects.get(p as usize) else { return false };
    let ctx = sp_context(w, c, p, facility);
    // A project completed by script has no facility or scientist: their blocks are skipped.
    let ctx = if scripted { SpCtx { facility: None, scientist: None, state: None, ..ctx } } else { ctx };
    if let Err(error) = host.sp_apply_output(w, &def.output, ctx) {
        // Inline equipment rewards are the first output mutation and their
        // grant is atomic. Keep the completed progress and live facility so
        // the next tick can retry, without issuing scientist XP twice.
        if let Some(previous) = previous {
            *project_state_mut(w, c, p) = previous;
        } else {
            project_state_mut(w, c, p).completed = false;
        }
        host.diag_msg(&format!("special project output refused: {error}"));
        return false;
    }
    if !scripted {
        if let Some(s) = ctx.scientist {
            add_scientist_xp(w, s as usize, def.specialization, w.st.defines.sp_completion_xp as f64);
        }
        for (scientist, xp) in support_xp {
            if w.strategic.special_projects.sp_scientists.get(scientist).is_some_and(|s| !s.removed) {
                add_scientist_xp(w, scientist, def.specialization, xp);
            }
        }
    }
    stop_project_everywhere_in(split_special_projects(w).0.sp, c, p);
    host.reconcile_supportive_scientists(w);
    true
}

/// Every facility of `c` that worked on the completed project goes back to basic research.
fn stop_project_everywhere_in(sp: &mut SpecialProjectState, c: u16, p: u16) {
    let facilities: Vec<(u32, u8)> = sp.sp_facilities.iter().map(|f| (f.province, f.specialization)).collect();
    for (province, specialization) in facilities {
        if let Some(fac) = sp.sp_facilities.iter_mut().find(|f| f.province == province && f.specialization == specialization)
            && fac.country == c
            && fac.project == Some(p)
        {
            fac.project = None;
            fac.days = 0;
        }
    }
}

/// One prototype iteration done: progress between the project's `complexity` bounds, then
/// the reward roll on the progress the iteration started from, then completion at 100 %.
pub(super) fn finish_iteration(w: &mut World, host: &dyn PoliticsHost, f: usize) {
    let Some(fac) = w.strategic.special_projects.sp_facilities.get(f) else {
        return;
    };
    let (c, Some(p), province) = (fac.country, fac.project, fac.province) else {
        return;
    };
    let sp = w.st.special_projects.clone();
    let Some(def) = sp.projects.get(p as usize) else { return };
    let (lo, hi) = def.complexity;
    let state = project_state_mut(w, c, p);
    let before = state.progress;
    let iterations = state.iterations;
    let r = rng::unit(Stream::SpecialProject, &[2, u64::from(w.day), c as u64, p as u64, iterations as u64]);
    let gain = (lo.floor() + (r * (hi.floor() - lo.floor() + 1.0)).floor()).min(hi);
    let state = project_state_mut(w, c, p);
    let gain = aoww_types::cast::f64_to_i64((gain * PERCENT as f64).round());
    state.progress += gain;
    state.iterations = state.iterations.saturating_add(1);
    host.share_supportive_iteration(w, province, p, gain);
    roll_prototype_reward(w, host, f, c, p, before);
    if project_state(w, c, p).is_some_and(|s| s.pending_output.is_some()) {
        return;
    }
    if project_state(w, c, p).is_some_and(|s| s.progress >= 100 * PERCENT) {
        complete_special_project(w, host, c, p, Some(f), false);
    }
}

/// Picks a reward (or none, by `empty_reward_weight`) among the project's rewards whose
/// threshold holds `before` and which have not fired if `fire_only_once`; the AI takes an
/// option by `ai_chance`, everyone else the default option.
pub fn roll_prototype_reward(world: &mut World, host: &dyn PoliticsHost, f: usize, c: u16, p: u16, before: i64) {
    let sp = world.st.special_projects.clone();
    let Some(def) = sp.projects.get(p as usize) else { return };
    let ctx = sp_context(world, c, p, Some(f));
    let pct = before as f64 / PERCENT as f64;
    let fired = project_state(world, c, p).map(|s| s.fired.clone()).unwrap_or_default();
    let mut weights: Vec<(u16, f64)> = Vec::new();
    for &r in &def.rewards {
        let Some(reward) = sp.rewards.get(r as usize) else { continue };
        if reward.fire_only_once && fired.contains(&r) {
            continue;
        }
        if reward.threshold.is_some_and(|(min, max)| pct < min || pct >= max) {
            continue;
        }
        if reward.allowed.as_ref().is_some_and(|t| host.sp_trigger(world, t, ctx) != Some(true)) {
            continue;
        }
        let w = reward.weight.as_ref().map_or(world.st.defines.sp_reward_weight as f64, |w| host.sp_weight(world, w, ctx));
        if w > 0.0 {
            weights.push((r, w));
        }
    }
    let empty =
        def.empty_reward_weight.as_ref().map_or(world.st.defines.sp_empty_reward_weight as f64, |w| host.sp_weight(world, w, ctx)).max(0.0);
    let total = empty + weights.iter().map(|&(_, w)| w).sum::<f64>();
    if total <= 0.0 {
        return;
    }
    let iterations = project_state(world, c, p).map_or(0, |s| s.iterations) as u64;
    let mut roll = rng::unit(Stream::SpecialProject, &[3, u64::from(world.day), c as u64, p as u64, iterations]) * total - empty;
    if roll < 0.0 {
        return;
    }
    let Some(&(r, _)) = weights.iter().find(|&&(_, w)| {
        roll -= w;
        roll < 0.0
    }) else {
        return;
    };
    let option = choose_reward_option(world, host, ctx, r);
    apply_prototype_reward(world, host, ctx, r, option);
}

fn choose_reward_option(world: &World, host: &dyn PoliticsHost, ctx: SpCtx, r: u16) -> usize {
    let c = ctx.country;
    let sp = world.st.special_projects.clone();
    let Some(reward) = sp.rewards.get(r as usize) else { return 0 };
    if world.session.human_country == Some(c) || reward.options.len() < 2 {
        return reward.default_option();
    }
    let weights: Vec<f64> =
        reward.options.iter().map(|o| o.ai_chance.as_ref().map_or(1.0, |w| host.sp_weight(world, w, ctx)).max(0.0)).collect();
    let total: f64 = weights.iter().sum();
    if total <= 0.0 {
        return reward.default_option();
    }
    let mut roll = rng::unit(Stream::SpecialProject, &[4, u64::from(world.day), c as u64, r as u64]) * total;
    weights
        .iter()
        .position(|&w| {
            roll -= w;
            roll < 0.0
        })
        .unwrap_or(reward.default_option())
}

/// The same eligibility and once-only bookkeeping applies to rolls and scripted rewards.
pub fn apply_prototype_reward(w: &mut World, host: &dyn PoliticsHost, ctx: SpCtx, r: u16, option: usize) -> bool {
    let Ok(option_id) = u16::try_from(option) else {
        return false;
    };
    if project_state(w, ctx.country, ctx.project).and_then(|s| s.pending_output).is_some_and(|pending| pending != (r, option_id)) {
        return false;
    }
    let sp = w.st.special_projects.clone();
    let Some(reward) = sp.rewards.get(r as usize) else { return false };
    let Some(option) = reward.options.get(option) else { return false };
    if reward.fire_only_once && project_state(w, ctx.country, ctx.project).is_some_and(|s| s.fired.contains(&r)) {
        return false;
    }
    if reward.allowed.as_ref().is_some_and(|t| host.sp_trigger(w, t, ctx) != Some(true)) {
        return false;
    }
    if reward.fire_only_once {
        project_state_mut(w, ctx.country, ctx.project).fired.push(r);
    }
    // Retry runs the same native effects as the initial selected option:
    // its own scripted completion must not be blocked by the retry marker.
    project_state_mut(w, ctx.country, ctx.project).pending_output = None;
    if let Err(error) = host.sp_apply_output(w, &option.output, ctx) {
        if reward.fire_only_once {
            project_state_mut(w, ctx.country, ctx.project).fired.retain(|&id| id != r);
        }
        project_state_mut(w, ctx.country, ctx.project).pending_output = Some((r, option_id));
        host.diag_msg(&format!("prototype reward output refused: {error}"));
        return false;
    }
    project_state_mut(w, ctx.country, ctx.project).pending_output = None;
    true
}

/// A facility now held by another country: the old owner loses `PROJECT_LOSS_FACTOR_ON_CAPTURE`
/// of the project's progress; the captor gains `PROJECT_CAPTURE_GAIN_RATIO` of the lead it had
/// over the captor's own progress (× `PROJECT_CAPTURE_DIMINISHING_RETURN` per earlier capture)
/// and `PROJECT_CAPTURE_BREAKTHROUGH_PROGRESS` of a point in the facility's specialization.
pub(super) fn capture_facility(world: &mut World, host: &dyn PoliticsHost, f: usize, captor: u16) {
    let Some(fac) = world.strategic.special_projects.sp_facilities.get(f) else {
        return;
    };
    let (old, project, spec) = (fac.country, fac.project, fac.specialization);
    let d = world.st.defines.clone();
    let live = |w: &World, c: u16| c != NONE && w.alive.get(c as usize).copied().unwrap_or(false);
    if old != NONE {
        if let Some(p) = project {
            let state = project_state_mut(world, old, p);
            let had = state.progress;
            state.progress -= aoww_types::cast::f64_to_i64((had as f64 * d.sp_capture_loss as f64).round());
            if live(world, captor) && !special_project_completed(world, captor, p) {
                let mine = project_state_mut(world, captor, p);
                let lead = (had - mine.progress).max(0) as f64;
                let gain = lead * d.sp_capture_gain as f64 * (d.sp_capture_diminishing as f64).powi(mine.captures as i32);
                mine.progress += aoww_types::cast::f64_to_i64(gain.round());
                mine.captures = mine.captures.saturating_add(1);
                if mine.progress >= 100 * PERCENT {
                    complete_special_project(world, host, captor, p, None, true);
                }
            }
        }
        if live(world, captor) {
            add_breakthrough(world, captor, Some(spec), d.sp_capture_breakthrough as f64);
        }
    }
    hand_over_facility_in(split_special_projects(world).0.sp, f, captor);
}

/// The captor takes the facility empty: no project and no scientist.
fn hand_over_facility_in(sp: &mut SpecialProjectState, f: usize, captor: u16) {
    if let Some(fac) = sp.sp_facilities.get_mut(f) {
        fac.country = captor;
        fac.project = None;
        fac.scientist = None;
        fac.days = 0;
    }
}

/// Research speed from scientists on basic research in facilities of the technology's
/// specializations: `BASIC_RESEARCH_TECHNOLOGY_BONUS_FACTOR` per skill level (with the
/// scientist's `scientist_research_bonus_factor`), each further scientist ×
/// `BASIC_RESEARCH_TECHNOLOGY_BONUS_DIMINISHING_RETURN_FACTOR` of the one before.
pub fn basic_research_bonus(w: &World, c: u16, tech: u16) -> f32 {
    let mask = w.st.special_projects.tech_specializations.get(tech as usize).copied().unwrap_or(0);
    if mask == 0 {
        return 0.0;
    }
    let d = &w.st.defines;
    let mut bonuses: Vec<f64> = w
        .strategic
        .special_projects
        .sp_facilities
        .iter()
        .filter(|f| f.country == c && f.project.is_none() && f.damage == 0 && mask & (1 << f.specialization) != 0)
        .filter_map(|f| {
            let s = f.scientist? as usize;
            if w.strategic.special_projects.sp_scientists.get(s).is_none_or(|x| x.removed || x.injured_until > w.day) {
                return None;
            }
            Some(
                d.sp_basic_research_tech_bonus as f64
                    * scientist_level(w, s, f.specialization) as f64
                    * (1.0 + scientist_trait_sum(w, s, f.specialization, |t| t.scientist_research_bonus_factor)),
            )
        })
        .collect();
    bonuses.sort_by(|a, b| b.total_cmp(a));
    let mut factor = 1.0;
    let mut total = 0.0;
    for b in bonuses {
        total += b * factor;
        factor *= d.sp_basic_research_diminishing as f64;
    }
    aoww_types::cast::f64_to_f32(total)
}

/// A separate AI for facilities (the existing AI is unchanged): weekly, each AI country puts
/// its best idle scientist in each empty facility (recruiting one when it has none and the
/// political power to spare), then starts the available project its `ai_will_do` rates
/// highest; with none to start the scientist does basic research.
pub fn tick_special_project_ai(world: &mut World, host: &dyn PoliticsHost) {
    if world.strategic.special_projects.sp_facilities.is_empty() || world.day % 7 != 3 {
        return;
    }
    let sp = world.st.special_projects.clone();
    for f in 0..world.strategic.special_projects.sp_facilities.len() {
        let Some(fac) = world.strategic.special_projects.sp_facilities.get(f) else {
            continue;
        };
        let (c, spec, has_scientist) = (fac.country, fac.specialization, fac.scientist.is_some());
        if c == NONE || !world.alive.get(c as usize).copied().unwrap_or(false) || world.session.human_country == Some(c) {
            continue;
        }
        if !has_scientist {
            let best = world
                .strategic
                .special_projects
                .sp_scientists
                .iter()
                .enumerate()
                .filter(|&(s, sci)| {
                    !sci.removed
                        && sci.injured_until <= world.day
                        && scientist_country(world, host, s) == c
                        && scientist_facility(world, s).is_none()
                        && !host.has_scientist_support(world, s)
                })
                .map(|(s, _)| s)
                .max_by_key(|&s| (scientist_level(world, s, spec), std::cmp::Reverse(s)));
            let best = best.filter(|&s| scientist_level(world, s, spec) > 0).or_else(|| {
                let cost = scientist_recruit_cost(world, host, c);
                (world.politics.political_power.get(c as usize).copied().unwrap_or(0) as f64 >= (cost + 50.0) * 100.0)
                    .then(|| recruit_scientist(world, host, c, spec).ok())
                    .flatten()
            });
            if let Some(s) = best {
                let _ = assign_scientist(world, host, c, f, Some(aoww_types::cast::to_u32(s)));
            }
        }
        if world.strategic.special_projects.sp_facilities.get(f).is_none_or(|fac| fac.scientist.is_none() || fac.project.is_some()) {
            continue;
        }
        let mut pick: Option<(f64, u16)> = None;
        for (p, def) in sp.projects.iter().enumerate() {
            if def.specialization != spec || special_project_start_check(world, host, c, f, aoww_types::cast::to_u16(p)).is_err() {
                continue;
            }
            let w = def
                .ai_will_do
                .as_ref()
                .map_or(1.0, |w| host.sp_weight(world, w, sp_context(world, c, aoww_types::cast::to_u16(p), Some(f))));
            if w > 0.0 && pick.is_none_or(|(best, _)| w > best) {
                pick = Some((w, aoww_types::cast::to_u16(p)));
            }
        }
        if let Some((_, p)) = pick {
            let _ = start_special_project(world, host, c, f, p);
        }
    }
}

/// The start's facilities and scientists, breakthroughs and projects.
pub fn state_special_projects(w: &mut World, b: &mut Bin) {
    if b.writing() && !pending_project_outputs_valid(w) {
        b.fail("invalid pending special project output");
        return;
    }
    let (m, r) = split_special_projects(w);
    b.vec_len(&mut m.sp.sp_breakthrough, r.st.n_countries);
    b.vec(&mut m.sp.sp_scientists);
    b.vec(&mut m.sp.sp_facilities);
    b.vec(&mut m.sp.sp_projects);
    if !b.writing() && !b.is_err() {
        restore_scientist_characters(w);
    }
}

/// Generated scientists' characters are not in the character files: add them back, then
/// find every scientist's character by id.
fn restore_scientist_characters(w: &mut World) {
    // Finding a character reads only its id and adds only characters, so all can be found
    // first and then set, in the same order.
    let mut found = Vec::with_capacity(w.strategic.special_projects.sp_scientists.len());
    for s in 0..w.strategic.special_projects.sp_scientists.len() {
        let Some((id, name)) = w.strategic.special_projects.sp_scientists.get(s).map(|sci| (sci.id.clone(), sci.generated.clone())) else {
            continue;
        };
        let ch = match w.people.character_data.by_id.get(&id) {
            Some(&ch) => ch,
            None => match name {
                Some(name) => push_scientist_character(w, &id, &name),
                None => u32::MAX,
            },
        };
        found.push((s, ch));
    }
    let sp = split_special_projects(w).0.sp;
    for (s, ch) in found {
        if let Some(sci) = sp.sp_scientists.get_mut(s) {
            sci.character = ch;
        }
    }
}

pub fn pending_project_outputs_valid(w: &World) -> bool {
    w.strategic.special_projects.sp_projects.iter().all(|p| {
        p.pending_output.is_none_or(|(r, o)| {
            !p.completed
                && w.st
                    .special_projects
                    .rewards
                    .get(r as usize)
                    .is_some_and(|reward| (o as usize) < reward.options.len() && (!reward.fire_only_once || !p.fired.contains(&r)))
        })
    })
}

pub fn reset_special_projects_of(w: &mut World, host: &dyn PoliticsHost, c: u16) {
    // A scientist's country comes from the characters alone, which the reset does not
    // change, so both lists can be read before it starts.
    let retained: Vec<_> = w
        .strategic
        .special_projects
        .sp_support
        .iter()
        .filter(|s| s.host != c && s.donor != c && scientist_country(w, host, s.scientist as usize) != c)
        .cloned()
        .collect();
    let retired: Vec<usize> =
        (0..w.strategic.special_projects.sp_scientists.len()).filter(|&s| scientist_country(w, host, s) == c).collect();
    reset_special_projects_of_in(split_special_projects(w).0.sp, c, retained, &retired);
}

/// Clears the country's special projects: the support it gave or got, its breakthrough
/// points and progress, its scientists (`retired`) and its facilities.
pub fn reset_special_projects_of_in(
    sp: &mut SpecialProjectState,
    c: u16,
    retained: Vec<aoww_world::state::supportive_scientists::SupportScientist>,
    retired: &[usize],
) {
    sp.sp_support = retained;
    if let Some(row) = sp.sp_breakthrough.get_mut(c as usize) {
        row.fill(0);
    }
    sp.sp_projects.retain(|p| p.country != c);
    for &s in retired {
        if let Some(sci) = sp.sp_scientists.get_mut(s) {
            sci.removed = true;
        }
    }
    for f in &mut sp.sp_facilities {
        if f.country == c {
            f.country = NONE;
            f.scientist = None;
            f.project = None;
            f.days = 0;
        }
    }
    if sp.sp_ctx.is_some_and(|ctx| ctx.country == c) {
        sp.sp_ctx = None;
    }
}
