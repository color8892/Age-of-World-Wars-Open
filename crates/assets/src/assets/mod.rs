//! Loaders for the game's own art, UI and text: textures, bitmap fonts, sprite
//! and font definitions, window layouts, localisation.

#[cfg(feature = "gui")]
pub mod art;
pub mod art_mode;
#[cfg(feature = "gui")]
pub mod bmp;
#[cfg(feature = "gui")]
pub mod font;
#[cfg(feature = "gui")]
pub mod gfx;
#[cfg(feature = "gui")]
pub mod gui;
#[cfg(feature = "gui")]
pub mod icon_audit;
#[cfg(feature = "gui")]
pub mod image;
pub mod loc;
#[cfg(feature = "gui")]
pub mod mesh;
pub mod scripted_loc;
#[cfg(feature = "gui")]
pub mod ui;
pub mod ui_source;
#[cfg(feature = "gui")]
pub mod usage_log;
