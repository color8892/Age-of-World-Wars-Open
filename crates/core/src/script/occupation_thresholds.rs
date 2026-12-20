//! Native initial threshold scopes. Scheduling and active membership belong to
//! the occupation service, not to these interpreter entry points.
use super::{IsolatedCountries, Op, Scope, Script, ScriptValue, World, audit_unsupported, captured_army_leaders, navy_leaders, variables};
use crate::script::effect_dispatch::effects_with_previous;
use crate::script::isolated_scope_frame;
use crate::script::previous_scope;
use crate::script::previous_scope_n;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OccupationScope {
    State { state: usize, occupier: u16, occupied: u16 },
    Core { occupier: u16, occupied: u16 },
}

impl OccupationScope {
    fn valid(self, world: &World) -> bool {
        let (occupier, occupied) = match self {
            Self::State { state, occupier, occupied } => {
                if state >= world.st.states.len() {
                    return false;
                }
                (occupier, occupied)
            }
            Self::Core { occupier, occupied } => (occupier, occupied),
        };
        (occupier as usize) < world.st.n_countries && (occupied as usize) < world.st.n_countries
    }
    pub(super) fn bind(self, world: &World) -> Option<(IsolatedCountries, Scope, u16)> {
        let (scope, occupier, occupied) = match self {
            Self::State { state, occupier, occupied } => {
                world.st.states.get(state)?;
                (Scope::State(state), occupier, occupied)
            }
            Self::Core { occupier, occupied } => (Scope::Country(occupier), occupier, occupied),
        };
        if occupier as usize >= world.st.n_countries || occupied as usize >= world.st.n_countries {
            return None;
        }
        let from = match self {
            Self::State { .. } => occupier,
            Self::Core { .. } => occupied,
        };
        let guard = IsolatedCountries::occupation(world, scope, from, occupied);
        Some((guard, scope, occupier))
    }
}

thread_local! {
    // Only these explicit callback invocations capture unsupported effects;
    // ordinary scripts retain their existing audit/skip policy. Thread-local
    // frames keep unrelated worlds and parallel trigger checks independent.
    static UNKNOWN_EFFECTS: std::cell::RefCell<Vec<Vec<String>>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn record_unknown_effect(key: &str) {
    UNKNOWN_EFFECTS.with_borrow_mut(|frames| {
        if let Some(frame) = frames.last_mut()
            && frame.len() < 16
            && !frame.iter().any(|old| old == key)
        {
            frame.push(key.to_owned());
        }
    });
}

pub struct EffectCapture(usize);
impl EffectCapture {
    pub fn enter() -> Self {
        UNKNOWN_EFFECTS.with_borrow_mut(|frames| {
            let depth = frames.len();
            frames.push(Vec::new());
            Self(depth)
        })
    }
    fn finish(self) -> Vec<String> {
        UNKNOWN_EFFECTS.with_borrow_mut(|frames| frames.get_mut(self.0).map(std::mem::take).unwrap_or_default())
    }
}
impl Drop for EffectCapture {
    fn drop(&mut self) {
        UNKNOWN_EFFECTS.with_borrow_mut(|frames| frames.truncate(self.0));
    }
}

pub(super) fn occupation_callback_active(w: &World) -> bool {
    isolated_scope_frame(w).is_some_and(|frame| frame.initial_prev.is_some())
}

pub(super) fn effect_condition_limit(w: &World, block: &Script, root: u16, scope: Scope) -> Option<bool> {
    let mut limits = block.items.iter().filter(|field| field.key.as_deref().is_some_and(|key| key.eq_ignore_ascii_case("limit")));
    let Some(limit) = limits.next() else {
        return Some(true);
    };
    if !occupation_callback_active(w) {
        return Some(limit.value.as_block().is_none_or(|script| crate::script::conditions::all(w, script, root, scope) == Some(true)));
    }
    if limits.next().is_some() || limit.op != Op::Eq {
        return None;
    }
    crate::script::conditions::all(w, limit.value.as_block()?, root, scope)
}

/// Override explicit typed invocation frames (thresholds or native targeted helpers). Legacy event effects retain
/// their own country/state scope rules.
pub(super) fn occupation_effect_scope(
    w: &mut World,
    key: &str,
    value: &ScriptValue,
    root: u16,
    scope: Scope,
    previous_state: Option<u32>,
) -> bool {
    let Some(frame) = isolated_scope_frame(w).filter(|frame| frame.initial_prev.is_some()) else {
        return false;
    };
    let token = key.to_ascii_uppercase();
    let target = match token.as_str() {
        "ROOT" => frame.root,
        "THIS" => Some(scope),
        "FROM" => frame.from,
        "FROMFROM" | "FROM.FROM" => frame.from_from,
        _ if frame.repeated_from && token.starts_with("FROM.") && token.split('.').all(|part| part == "FROM") => frame.from_from,
        "PREV" => previous_scope(w, scope),
        _ if token.starts_with("PREV.") && token.split('.').all(|part| part == "PREV") => {
            previous_scope_n(w, scope, token.split('.').count())
        }
        _ => return false,
    };
    if let (Some(target), Some(script)) = (target, value.as_block()) {
        let previous_state = match scope {
            Scope::State(state) => w.st.states.get(state).map(|s| s.id).or(previous_state),
            _ => previous_state,
        };
        effects_with_previous(w, script, root, target, previous_state);
    } else {
        audit_unsupported("effect", key);
    }
    true
}

pub fn occupation_threshold_trigger(w: &World, script: &Script, context: OccupationScope) -> Option<bool> {
    let (_scopes, scope, actor) = context.bind(w)?;
    let _variables = variables::IsolatedEvaluation::enter();
    let _roles = navy_leaders::IsolatedRoles::enter();
    let _defeat = captured_army_leaders::IsolatedDefeat::enter();
    crate::script::conditions::all(w, script, actor, scope)
}

/// Interpreter-reported unsupported effects return an error without audit mode. Supported
/// effects already applied before that error are not rolled back.
pub(crate) fn occupation_threshold_effect(w: &mut World, script: &Script, context: OccupationScope) -> Result<(), String> {
    let (_scopes, scope, actor) = context.bind(w).ok_or("invalid occupation threshold scope")?;
    let _variables = variables::IsolatedEvaluation::enter();
    let _roles = navy_leaders::IsolatedRoles::enter();
    let _defeat = captured_army_leaders::IsolatedDefeat::enter();
    let capture = EffectCapture::enter();
    crate::script::effect_dispatch::effects(w, script, actor, scope);
    let unknown = capture.finish();
    if unknown.is_empty() { Ok(()) } else { Err(format!("unsupported occupation threshold callback effects: {}", unknown.join(", "))) }
}

/// Interpreter adapter for an explicitly supplied active-list context. It does
/// not choose membership, initialize a cache or schedule a World refresh.
pub struct WorldThresholdHooks(pub OccupationScope);

fn definition_script<'a>(definition: &'a crate::occupation_laws::ResistanceComplianceModifier, name: &str) -> Option<Option<&'a Script>> {
    let mut fields = definition.script.items.iter().filter(|item| item.key.as_deref() == Some(name));
    let Some(field) = fields.next() else {
        return Some(None);
    };
    if fields.next().is_some() || field.op != Op::Eq {
        return None;
    }
    Some(Some(field.value.as_block()?))
}

impl WorldThresholdHooks {
    fn loaded<'a>(&self, world: &'a World, id: &str) -> Option<&'a crate::occupation_laws::ResistanceComplianceModifier> {
        use crate::occupation_laws::ResistanceComplianceKind as Kind;
        if !self.0.valid(world) {
            return None;
        }
        let definition = world.st.occupation_laws.resistance_compliance.get(id)?;
        match (self.0, definition.kind.as_ref()) {
            (OccupationScope::State { .. }, Some(Kind::StateResistance | Kind::StateCompliance))
            | (OccupationScope::Core { .. }, Some(Kind::CoreResistance | Kind::CoreCompliance)) => Some(definition),
            _ => None,
        }
    }
    fn gate(&self, world: &World, id: &str, name: &str) -> Option<bool> {
        let script = definition_script(self.loaded(world, id)?, name)?;
        script.map_or(Some(true), |script| occupation_threshold_trigger(world, script, self.0))
    }
}

impl crate::occupation_thresholds::ThresholdHooks<World> for WorldThresholdHooks {
    fn definition(&mut self, world: &mut World, id: &str) -> Option<crate::occupation_thresholds::ThresholdDefinition> {
        let definition = self.loaded(world, id)?;
        Some(crate::occupation_thresholds::ThresholdDefinition {
            id: definition.id.clone(),
            threshold_raw: definition.threshold_raw,
            margin_raw: definition.margin_raw,
            is_dynamic: definition.is_dynamic,
        })
    }
    fn visible(&mut self, world: &mut World, definition: &crate::occupation_thresholds::ThresholdDefinition) -> Option<bool> {
        self.gate(world, &definition.id, "visible")
    }
    fn enabled(&mut self, world: &mut World, definition: &crate::occupation_thresholds::ThresholdDefinition) -> Option<bool> {
        self.gate(world, &definition.id, "enabled")
    }
    fn attached(&mut self, _: &mut World, _: &crate::occupation_thresholds::ThresholdDefinition) -> Option<bool> {
        // Threshold attachments are not generic state_dynamic_mods. Until the
        // actual instance ledger is supplied, their presence is unresolved.
        None
    }
    fn effect(
        &mut self,
        world: &mut World,
        transition: crate::occupation_thresholds::Transition,
        definition: &crate::occupation_thresholds::ThresholdDefinition,
        _: &[crate::occupation_thresholds::ActiveThreshold],
    ) -> Result<(), String> {
        let loaded =
            self.loaded(world, &definition.id).ok_or_else(|| format!("unknown occupation threshold definition: {}", definition.id))?;
        let name = match transition {
            crate::occupation_thresholds::Transition::Enable => "on_enable",
            crate::occupation_thresholds::Transition::Disable => "on_disable",
        };
        let script = definition_script(loaded, name)
            .ok_or_else(|| format!("unresolved occupation threshold callback: {}.{name}", definition.id))?
            .cloned();
        if let Some(script) = script { occupation_threshold_effect(world, &script, self.0) } else { Ok(()) }
    }
}
