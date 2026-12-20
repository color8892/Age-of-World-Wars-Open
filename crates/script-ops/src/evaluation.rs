//! Thread-local scratch for nested triggers, effects and loops.
use crate::{ArrayEdit, edit_array};
use std::cell::RefCell;
use std::{collections::BTreeMap, marker::PhantomData, rc::Rc};

#[derive(Default)]
struct Frame {
    world: usize,
    depth: usize,
    loop_iterations: usize,
    temps: BTreeMap<String, f64>,
    temp_mios: BTreeMap<String, u32>,
    /// Engine rule (docs/scripting.md#temp-arrays): evaluation-local arrays of
    /// scope tokens (country tags, state IDs), never saved.
    temp_arrays: BTreeMap<String, Vec<String>>,
}

thread_local! {
    // Trigger evaluation takes &World and may run on several worker threads.
    // Scratch values are private to a call chain and never enter saves/clones.
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

/// A foreign world's frame also forbids reuse. A conflicting borrow must not
/// turn a conservative eligibility query into a panic or permission to reuse.
pub fn evaluation_frames_empty() -> bool {
    FRAMES.with(|frames| frames.try_borrow().is_ok_and(|frames| frames.is_empty()))
}

/// One nested call. The guard must be dropped on the thread that entered it.
#[must_use]
pub struct Evaluation<T>(PhantomData<*const T>);
/// A country invocation must not borrow its caller's temporary operands/budget.
#[must_use]
pub struct IsolatedEvaluation(Vec<Frame>, PhantomData<Rc<()>>);
impl IsolatedEvaluation {
    pub fn enter() -> Self {
        Self(FRAMES.with_borrow_mut(std::mem::take), PhantomData)
    }
}
impl Drop for IsolatedEvaluation {
    fn drop(&mut self) {
        FRAMES.with_borrow_mut(|frames| *frames = std::mem::take(&mut self.0));
    }
}
impl<T> Evaluation<T> {
    /// The identity is compared only while evaluations are nested.
    pub fn enter(world: &T) -> Option<Self> {
        let id = std::ptr::from_ref(world).addr();
        FRAMES.with_borrow_mut(|frames| {
            if frames.last().is_none_or(|f| f.world != id) {
                frames.push(Frame { world: id, ..Default::default() });
            }
            let frame = frames.last_mut()?;
            if frame.depth >= 64 {
                return None;
            }
            frame.depth += 1;
            Some(Self(PhantomData))
        })
    }
}
impl<T> Drop for Evaluation<T> {
    fn drop(&mut self) {
        FRAMES.with_borrow_mut(|frames| {
            if let Some(frame) = frames.last_mut() {
                frame.depth -= 1;
                if frame.depth == 0 {
                    frames.pop();
                }
            }
        });
    }
}

pub fn temp(name: &str) -> Option<f64> {
    FRAMES.with_borrow(|frames| frames.last()?.temps.get(name).copied())
}
pub fn store_temp(name: &str, value: Option<f64>) {
    FRAMES.with_borrow_mut(|frames| {
        if let Some(frame) = frames.last_mut() {
            frame.temp_mios.remove(name);
            match value {
                Some(value) => {
                    frame.temps.insert(name.to_owned(), value);
                }
                None => {
                    frame.temps.remove(name);
                }
            }
        }
    });
}

pub fn temp_array(name: &str) -> Option<Vec<String>> {
    FRAMES.with_borrow(|frames| frames.last()?.temp_arrays.get(name).cloned())
}
pub fn edit_temp_array(name: &str, edit: ArrayEdit) -> bool {
    FRAMES.with_borrow_mut(|frames| {
        let Some(frame) = frames.last_mut() else {
            return false;
        };
        edit_array(&mut frame.temp_arrays, name, edit)
    })
}
pub fn temp_mio(name: &str) -> Option<u32> {
    FRAMES.with_borrow(|frames| frames.last()?.temp_mios.get(name).copied())
}
pub fn store_temp_mio(name: &str, mio: u32) {
    FRAMES.with_borrow_mut(|frames| {
        if let Some(frame) = frames.last_mut() {
            frame.temp_mios.insert(name.into(), mio);
        }
    });
}

/// Shared by nested loops and named effects in one evaluation chain.
pub fn take_loop_iteration() -> bool {
    FRAMES.with_borrow_mut(|frames| {
        let Some(frame) = frames.last_mut() else {
            return false;
        };
        if frame.loop_iterations >= 4096 {
            return false;
        }
        frame.loop_iterations += 1;
        true
    })
}

/// The name of a global variable: `global.name`, also written `GLOBAL.name` in the game's scripts.
pub fn global_name(name: &str) -> Option<&str> {
    name.get(..7).filter(|p| p.eq_ignore_ascii_case("global.")).map(|_| &name[7..])
}

#[cfg(feature = "test-support")]
pub fn with_borrowed_frames(run: impl FnOnce()) {
    FRAMES.with(|frames| {
        let _borrow = frames.borrow_mut();
        run();
    });
}
