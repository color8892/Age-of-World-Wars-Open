//! Native OS accessibility adapter fed by the same inventory as desktop tests.
use crate::automation::Tree;
use accesskit::{Action, ActionData, ActionRequest, Node, NodeId, Role, TreeUpdate};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, mpsc};
use winit::{event_loop::ActiveEventLoop, window::Window};

struct Activation(Arc<Mutex<Option<TreeUpdate>>>);
impl accesskit::ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}
struct Actions(mpsc::SyncSender<ActionRequest>);
impl accesskit::ActionHandler for Actions {
    fn do_action(&mut self, action: ActionRequest) {
        let _ = self.0.try_send(action);
    }
}
struct Deactivation;
impl accesskit::DeactivationHandler for Deactivation {
    fn deactivate_accessibility(&mut self) {}
}

pub(super) struct Bridge {
    pub adapter: accesskit_winit::Adapter,
    rx: mpsc::Receiver<ActionRequest>,
    snapshot: Arc<Mutex<Option<TreeUpdate>>>,
    ids: BTreeMap<String, NodeId>,
    next_id: u64,
    last_revision: u64,
    last_focus: Option<String>,
}
impl Bridge {
    pub fn new(event_loop: &ActiveEventLoop, window: &Window) -> Self {
        let snapshot = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::sync_channel(32);
        let adapter =
            accesskit_winit::Adapter::with_direct_handlers(event_loop, window, Activation(snapshot.clone()), Actions(tx), Deactivation);
        Self { adapter, rx, snapshot, ids: BTreeMap::new(), next_id: 2, last_revision: u64::MAX, last_focus: None }
    }
    pub fn update(&mut self, tree: &Tree, focus: Option<&str>) {
        if self.last_revision == tree.content_revision && self.last_focus.as_deref() == focus {
            return;
        }
        self.last_revision = tree.content_revision;
        self.last_focus = focus.map(str::to_owned);
        let root_id = NodeId(1);
        let mut root = Node::new(Role::Window);
        root.set_label("aoww");
        let mut children = Vec::new();
        let mut nodes = Vec::new();
        let mut focused = root_id;
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for control in &tree.controls {
            *counts.entry(control.id.as_str()).or_insert(0) += 1;
        }
        for control in &tree.controls {
            // Duplicate GUI ids are unavailable to RPC and must not create an invalid tree.
            if counts.get(control.id.as_str()).copied() != Some(1) {
                continue;
            }
            let id = *self.ids.entry(control.id.clone()).or_insert_with(|| {
                let id = NodeId(self.next_id);
                self.next_id += 1;
                id
            });
            let role = match control.role.as_str() {
                "label" => Role::Label,
                "text_input" => Role::TextInput,
                _ => Role::Button,
            };
            let mut node = Node::new(role);
            if role == Role::Label {
                node.set_value(control.name.clone());
            } else {
                node.set_label(control.name.clone());
            }
            if let Some(value) = &control.value {
                node.set_value(value.clone());
            }
            let [x, y, w, h] = control.rect;
            node.set_bounds(accesskit::Rect::new(x as f64, y as f64, (x + w) as f64, (y + h) as f64));
            if control.enabled == Some(false) {
                node.set_disabled();
            } else if control.actions.iter().any(|a| a == "click") {
                node.add_action(Action::Click);
                if role == Role::TextInput {
                    node.add_action(Action::Focus);
                    node.add_action(Action::SetValue);
                }
            }
            if role == Role::TextInput
                && let Some(value) = &control.value
            {
                let text_key = format!("{}/text", control.id);
                let text_id = *self.ids.entry(text_key).or_insert_with(|| {
                    let id = NodeId(self.next_id);
                    self.next_id += 1;
                    id
                });
                let mut run = Node::new(Role::TextRun);
                run.set_value(value.clone());
                // The existing editor removes one Rust char with Backspace.
                run.set_character_lengths(value.chars().map(|c| aoww_types::cast::to_u8(c.len_utf8())).collect::<Vec<_>>());
                node.set_children(vec![text_id]);
                let caret = accesskit::TextPosition { node: text_id, character_index: value.chars().count() };
                node.set_text_selection(accesskit::TextSelection { anchor: caret, focus: caret });
                nodes.push((text_id, run));
            }
            if Some(control.id.as_str()) == focus {
                focused = id;
            }
            children.push(id);
            nodes.push((id, node));
        }
        root.set_children(children);
        nodes.push((root_id, root));
        let update = TreeUpdate { nodes, tree: Some(accesskit::Tree::new(root_id)), focus: focused };
        *self.snapshot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(update.clone());
        self.adapter.update_if_active(|| update);
    }
    fn next_action(&self) -> Option<(String, Action, Option<ActionData>)> {
        let action = self.rx.try_recv().ok()?;
        let id = self.ids.iter().find(|(_, id)| **id == action.target)?.0.clone();
        Some((id, action.action, action.data))
    }
}

impl super::App {
    pub(super) fn poll_accessibility(&mut self) {
        // Finish an RPC transaction before accepting independent OS actions.
        if self.pending_test.is_some() {
            return;
        }
        let next = self.accessibility.as_ref().and_then(Bridge::next_action);
        let Some((id, action, data)) = next else {
            return;
        };
        if self.control_tree.find(&id).is_err() || self.control_tree.find(&id).is_ok_and(|c| c.enabled == Some(false)) {
            return;
        }
        match action {
            Action::Click | Action::Focus => {
                let _ = self.pointer_click(&id);
            }
            Action::SetValue if id == "air_name" => {
                if let Some(ActionData::Value(value)) = data
                    && self.pointer_click(&id).is_ok()
                {
                    use winit::{event::ElementState, keyboard::KeyCode};
                    self.input_key(KeyCode::ControlLeft, ElementState::Pressed, None, false);
                    self.input_key(KeyCode::KeyA, ElementState::Pressed, None, false);
                    self.input_key(KeyCode::KeyA, ElementState::Released, None, false);
                    self.input_key(KeyCode::ControlLeft, ElementState::Released, None, false);
                    let _ = self.input_text(&value);
                }
            }
            _ => {}
        }
    }
}
