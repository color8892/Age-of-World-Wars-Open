//! Typed scope history for nested script conditions and effects.
use std::marker::PhantomData;

/// What a script is running on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Country(u16),
    /// A state, by index into `Static::states`.
    State(usize),
    /// One person, by index into `CharacterData::characters`; the country is
    /// the one whose recruit list holds them.
    Character(u32),
    /// A military industrial organization, by index into `World::mios`; its country is the owner.
    Mio(u32),
    /// Stable division id, including a division currently travelling on a raid.
    Unit(u32),
}

thread_local! {
    /// The scopes a script evaluation on this thread has entered, outermost first. A block that
    /// switches scope (`ROOT = { }`, `any_other_country = { }`, a state id) adds one; `NOT`, `OR`
    /// and `limit` stay in the same scope and add none. The one before the current is `PREV`.
    static SCOPE_TRAIL: std::cell::RefCell<Vec<Scope>> = const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    /// An explicitly isolated invocation with typed ROOT and FROM chain.
    static ISOLATED_COUNTRIES: std::cell::Cell<Option<IsolatedScopeFrame>> = const { std::cell::Cell::new(None) };
}

#[derive(Clone, Copy)]
pub struct IsolatedScopeFrame {
    world: usize,
    pub root: Option<Scope>,
    pub from: Option<Scope>,
    pub from_from: Option<Scope>,
    pub initial_prev: Option<Scope>,
    /// Native targeted fresh contexts link the target's FROM back to itself.
    pub repeated_from: bool,
}

#[must_use]
pub struct IsolatedCountries<T> {
    previous: Option<IsolatedScopeFrame>,
    _trail: SavedTrail,
    _world: PhantomData<*const T>,
}

/// Live `IsolatedCountries` guards on all threads. While it is zero no thread has an isolated frame,
/// so frame lookups skip the thread-local slot (an OS-key lookup on this target).
static ISOLATED_GUARDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
impl<T> IsolatedCountries<T> {
    #[cfg(feature = "test-support")]
    pub fn enter(world: &T, from: Option<u16>) -> Self {
        Self::enter_scopes(world, None, from, None)
    }
    pub fn enter_scopes(world: &T, root: Option<Scope>, from: Option<u16>, from_from: Option<u16>) -> Self {
        Self::enter_typed(world, root, from.map(Scope::Country), from_from.map(Scope::Country))
    }
    pub fn enter_typed(world: &T, root: Option<Scope>, from: Option<Scope>, from_from: Option<Scope>) -> Self {
        Self::enter_frame(world, root, from, from_from, None, false)
    }

    /// A targeted invocation repeats its target through the FROM chain.
    pub fn targeted(world: &T, owner: Scope, target: Scope) -> Self {
        Self::enter_frame(world, Some(owner), Some(target), Some(target), Some(owner), true)
    }

    /// Occupation callbacks anchor PREV at the initial scope.
    pub fn occupation(world: &T, scope: Scope, from: u16, occupied: u16) -> Self {
        Self::enter_frame(world, Some(scope), Some(Scope::Country(from)), Some(Scope::Country(occupied)), Some(scope), false)
    }

    fn enter_frame(
        world: &T,
        root: Option<Scope>,
        from: Option<Scope>,
        from_from: Option<Scope>,
        initial_prev: Option<Scope>,
        repeated_from: bool,
    ) -> Self {
        let trail = SavedTrail::empty();
        ISOLATED_GUARDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            previous: ISOLATED_COUNTRIES.with(|slot| {
                slot.replace(Some(IsolatedScopeFrame {
                    world: std::ptr::from_ref(world).addr(),
                    root,
                    from,
                    from_from,
                    initial_prev,
                    repeated_from,
                }))
            }),
            _trail: trail,
            _world: PhantomData,
        }
    }
}
impl<T> Drop for IsolatedCountries<T> {
    fn drop(&mut self) {
        ISOLATED_GUARDS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        ISOLATED_COUNTRIES.with(|slot| slot.set(self.previous));
    }
}

/// Marks a scope as entered for as long as it lives. Entering the scope that is already current
/// changes nothing, so a switch to the scope one is in keeps the older `PREV`.
#[must_use]
pub struct ScopeTrail(bool, PhantomData<*const ()>);

impl ScopeTrail {
    pub fn enter(scope: Scope) -> Self {
        SCOPE_TRAIL.with(|t| {
            let mut t = t.borrow_mut();
            let switched = t.last() != Some(&scope);
            if switched {
                t.push(scope);
            }
            ScopeTrail(switched, PhantomData)
        })
    }
}

impl Drop for ScopeTrail {
    fn drop(&mut self) {
        if self.0 {
            SCOPE_TRAIL.with(|t| {
                t.borrow_mut().pop();
            });
        }
    }
}

/// A simulation hook starts a fresh scope history and restores its caller even
/// when a nested evaluation unwinds. Queued events retain their own context.
#[must_use]
pub struct SavedTrail(Vec<Scope>, PhantomData<*const ()>);
impl SavedTrail {
    pub fn empty() -> Self {
        Self(SCOPE_TRAIL.with_borrow_mut(std::mem::take), PhantomData)
    }

    pub fn enter(root: u16, previous: u16) -> Self {
        Self(
            SCOPE_TRAIL.with(|trail| std::mem::replace(&mut *trail.borrow_mut(), vec![Scope::Country(previous), Scope::Country(root)])),
            PhantomData,
        )
    }
}
impl Drop for SavedTrail {
    fn drop(&mut self) {
        SCOPE_TRAIL.with(|trail| *trail.borrow_mut() = std::mem::take(&mut self.0));
    }
}

pub fn isolated_scope_frame<T>(w: &T) -> Option<IsolatedScopeFrame> {
    if ISOLATED_GUARDS.load(std::sync::atomic::Ordering::Relaxed) == 0 {
        return None;
    }
    ISOLATED_COUNTRIES.with(|slot| slot.get().filter(|frame| frame.world == std::ptr::from_ref(w).addr()))
}

/// Outer Option records a recognized token even when it has no bound scope.
pub fn resolve_isolated_scope<T>(w: &T, token: &str, scope: Scope) -> Option<Option<Scope>> {
    let frame = isolated_scope_frame(w)?;
    let typed = matches!(frame.root, Some(Scope::State(_))) || frame.initial_prev.is_some();
    if token.eq_ignore_ascii_case("ROOT") {
        return frame.root.map(Some);
    }
    if token.eq_ignore_ascii_case("FROM") {
        return Some(frame.from);
    }
    if token.eq_ignore_ascii_case("FROMFROM") || token.eq_ignore_ascii_case("FROM.FROM") {
        return Some(frame.from_from);
    }
    if typed && token.eq_ignore_ascii_case("THIS") {
        return Some(Some(scope));
    }
    // Match each part once without normalizing or allocating a copy of the key.
    let mut parts = token.split('.');
    let first = parts.next()?;
    if frame.repeated_from && first.eq_ignore_ascii_case("FROM") && parts.all(|p| p.eq_ignore_ascii_case("FROM")) {
        return Some(frame.from_from);
    }
    if typed && first.eq_ignore_ascii_case("PREV") {
        let depth = parts.try_fold(1, |n, part| part.eq_ignore_ascii_case("PREV").then_some(n + 1))?;
        return Some(previous_scope_n(w, scope, depth));
    }
    None
}

/// The scope `n` steps back from `scope` (`PREV.PREV` is two), if the trail goes back that far.
pub fn previous_scope_n<T>(w: &T, scope: Scope, n: usize) -> Option<Scope> {
    SCOPE_TRAIL.with(|t| {
        let t = t.borrow();
        if t.last() != Some(&scope) {
            return None;
        }
        if let Some(idx) = t.len().checked_sub(1)?.checked_sub(n) {
            t.get(idx).copied()
        } else if n == t.len() || (t.len() == 1 && n == 2) {
            // Occupation triggers bind both PREV and PREV.PREV at the root.
            // Do not extend that binding indefinitely down a nested trail.
            isolated_scope_frame(w).and_then(|frame| frame.initial_prev)
        } else {
            None
        }
    })
}

pub fn previous_scope<T>(w: &T, scope: Scope) -> Option<Scope> {
    previous_scope_n(w, scope, 1)
}

#[cfg(feature = "test-support")]
pub fn trail_snapshot() -> Vec<Scope> {
    SCOPE_TRAIL.with_borrow(Clone::clone)
}
