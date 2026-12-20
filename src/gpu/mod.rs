//! Interactive GPU front end: the game's map textures rendered with wgpu, the
//! game's UI art composited on top, and the multi-core simulation underneath.

mod air_batches_ui;
mod army_ui;
pub mod audit;
mod battle_plan_ui;
mod battles;
mod bottom_nav;
mod camera;
mod command_bar;
mod command_feedback;
mod credits_ui;
mod fleet_editor_ui;
mod game_rules_ui;
mod lend_lease_ui;
mod name_edit_ui;
mod naval_policy_ui;
mod nudge_ui;
mod parent_fleet_editor_ui;
mod player_actions;
mod playthrough_stats_ui;
mod sea_refuel_ui;
mod ui_helpers;
use battle_plan_ui::PlanDraw;
#[cfg(feature = "accessibility")]
mod accessibility;
mod air_designer_ui;
mod app_audio;
mod army_abilities_ui;
use aoww_audio::audio_engine;
mod audio_ui;
mod automation_ui;
pub mod config;
mod construction_ui;
mod decision_ui;
mod deployment_ui;
mod diplomacy_ui;
mod division_designer_ui;
mod doctrine_ui;
mod event_ui;
mod faction_ui;
mod file_alert;
mod focus_ui;
mod frontend;
mod frontline;
mod graphics;
mod help_ui;
mod intelligence_ui;
mod labels;
mod licenses_ui;
mod logistics_ui;
mod market_ui;
mod mio_ui;
mod naval_designer_ui;
mod naval_invasion_ui;
mod navy_air_ui;
mod objects;
mod occupation_ui;
mod officer_ui;
mod operative_missions_ui;
mod paradrop_ui;
mod peace_ui;
mod politics_ui;
mod production_ui;
mod raids_ui;
mod renderer;
mod research_ui;
mod save_ui;
mod settings_ui;
mod singleplayer_settings;
mod special_projects_ui;
mod state_ui;
mod supply;
mod tank_designer_ui;
mod template_equipment_ui;
mod tension_ui;
mod trade_ui;
mod ui_batch;
mod ui_scale;
mod units;
mod war_ui;

// App methods are grouped by UI responsibility; simulation initialization
// and the shared presentation types stay in this parent module.
mod app_armies;
mod app_diplomacy;
mod app_dispatch;
mod app_dispatch_hud;
mod app_dispatch_modals;
mod app_economy;
mod app_input;
mod app_intelligence;
mod app_map_input;
mod app_operations;
mod app_overlay;
mod app_overlay_hud;
mod app_overlay_popups;
mod app_plans;
mod app_session;
mod app_snapshot;
mod app_window;
mod hud_overlay;
use hud_overlay::*;
mod hud_panels;
use hud_panels::*;
mod hud_widgets;
pub use hud_widgets::Alert;
pub(crate) use hud_widgets::draw_tooltip;
use hud_widgets::*;
mod map_world;
use map_world::*;
pub(crate) mod loading;

use crate::assets::{self, gui::Element, image::Image, ui::Ui};
use crate::game_data::GameData;
use crate::render::{MapMode, Snapshot};
use crate::runner::SimRunner;
use crate::sim::{NONE, World};
use camera::Camera;
use config::Config;
use glam::Vec2;
use labels::Labels;
use renderer::{COUNTER_MAX_DIST, MapTextures, OBJECT_MAX_DIST, Renderer};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

/// Operations on a state follow its capital's controller, not legal ownership.
/// Map clicks outside a state use `u32::MAX`, so guard before `state_holder`.
#[cfg(test)]
fn state_held_by(world: &World, state: usize, country: u16) -> bool {
    crate::query::app::state_held_by(world, state, country)
}

fn state_owned_and_held_by(world: &World, state: usize, country: u16) -> bool {
    crate::query::app::state_owned_and_held_by(world, state, country)
}

pub struct Setup {
    pub art_mode: assets::art::ArtMode,
    pub art_dir: PathBuf,
    pub game_dir: PathBuf,
    /// Localisation folder, e.g. `simp_chinese`.
    pub language: String,
    /// Persisted settings (window mode, size, vsync, language).
    pub config: Config,
    pub world: World,
    pub data: GameData,
    pub sim: SimRunner,
    /// Country index the top bar shows.
    pub player: u16,
    /// Start at the main menu (else straight in the game as `player`).
    pub menu: bool,
    pub automation: bool,
}

#[derive(Clone, Copy)]
enum UnitMapOrder {
    AirTarget(u32),
    AirRebase(u32),
    AirDeploy(crate::sim::AirWingType),
    AirDeployBatch(crate::sim::AirWingType, Option<u32>, u32),
    FleetTarget(u32),
    FleetRebase(u32),
    FleetDeploy(bool),
    /// Pick a controlled state for a contiguous training conveyor run.
    TrainingDeploy(u16, u16),
    /// An army's front plan: the next click picks the enemy to hold against.
    ArmyFront(u32),
    /// An army's move plan: the next click picks the province to march to.
    ArmyMove(u32),
    /// The command bar's "move": the next click picks the province to march to.
    SelectionMove,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod ui_scale_app_integration_tests;

#[cfg(test)]
mod late_video_frame_tests;

mod app_catalog_construction;

mod app;
use app::*;

mod screenshot;
pub use screenshot::*;
