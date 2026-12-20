//! The game's front end, drawn from its own window files: the main menu
//! (`frontendmainview.gui`), scenario and country selection
//! (`frontendgamesetupview.gui`, bookmarks from `common/bookmarks`, leaders
//! from `common/characters`), and the in-game menu (`ingamemenu.gui`).

use super::ui_helpers::layout_of;
use crate::assets::gui::Element;
use crate::assets::image::Image;
use crate::assets::ui::{Rect, Ui};
use crate::game_data::GameData;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

/// Which screen the player is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    MainMenu,
    Scenario,
    Countries,
    Game,
}

pub use crate::query::presentation::load_bookmarks;
use crate::query::presentation::{load_country_info, load_ideologies};
pub use crate::view::presentation::{Bookmark, CountryInfo};

/// Legacy placeholder list; all front-end and in-game menu buttons are now wired.
pub const UNSUPPORTED: &[&str] = &[];

/// Front-end controls removed from the runtime layout because they require
/// platform accounts, online services, a web browser, or DLC ownership checks.
pub const REMOVE_ONLINE_ELEMENTS: &[&str] = &[
    "multi_player_button",
    "career_profile_button",
    "friends_button",
    "frontend_friends_view",
    "career_profile_button_star",
    "single_player_button_warn",
    "subscription_divider",
    "subscription_widget",
    "subscription_widget_simp_chinese",
    "subscription_widget_subscribed",
    "mainmenu_dlc_ownership",
    "mainmenu_social_buttons",
    "browser_window",
    "ingame_online_accountlogin_window",
    "menu_wiki_button",
    "wiki_button",
    "friends_online",
    "new_message",
    "new_friend",
    "new_content",
    "achievements_button",
    "bluesky_button",
    "discord_button",
    "facebook_button",
    "forum_button",
    "homepage_button",
    "instagram_button",
    "privacy_policy_button",
    "show_subscription",
    "twitter_button",
    "youtube_button",
    // The publisher's logo, achievements and the DLC ownership list: this build has no accounts,
    // and every DLC counts as part of the base game.
    "pdx_int_logo",
    "mainmenu_achievement_button",
    "button_toggle_socialview_icon",
    "dlc_button",
    "owned_dlc_item",
    "unowned_dlc_item",
    "potential_dlc_list",
    "missing_dlc_sign",
];

/// Remove the front end's online-only controls, store/DLC widgets and links
/// from this runtime copy of the original UI tree.
pub fn remove_online_elements(windows: &mut HashMap<String, Element>) -> usize {
    let mut removed = crate::assets::gui::remove_named_elements(windows, REMOVE_ONLINE_ELEMENTS);
    removed += crate::assets::gui::remove_named_prefixes(windows, &["social_", "pdx_online_", "online_account"]);
    removed += crate::assets::gui::remove_external_links(windows);
    removed
}

/// Front end state: the bookmarks, the choice so far, and cached data.
pub struct Frontend {
    pub bookmarks: Vec<Bookmark>,
    pub bookmark: usize,
    /// Selected country tag.
    pub country: String,
    flags: HashMap<(crate::assets::art::ArtMode, String, Vec<String>, [u8; 3]), Rc<Image>>,
    art: Option<Rc<RefCell<crate::assets::art::ArtResolver>>>,
    ideologies: HashMap<String, String>,
    info: HashMap<String, CountryInfo>,
}

impl Frontend {
    pub fn new(game_dir: &Path) -> Frontend {
        let bookmarks = load_bookmarks(game_dir);
        let country = bookmarks.first().map_or_else(String::new, |b| b.default_country.clone());
        Frontend {
            bookmarks,
            bookmark: 0,
            country,
            flags: HashMap::new(),
            art: None,
            ideologies: load_ideologies(game_dir),
            info: HashMap::new(),
        }
    }

    /// Attach the UI resolver; changing mode invalidates every cached flag.
    pub fn set_art(&mut self, art: Option<Rc<RefCell<crate::assets::art::ArtResolver>>>) {
        self.art = art;
        self.flags.clear();
    }

    pub fn live_flag(&mut self, game_dir: &Path, appearance: &crate::view::presentation::CountryAppearance) -> Option<Rc<Image>> {
        // set_art clears the cache on mode changes; identity and colour cover
        // cosmetic/ideology and colour changes within a mode.
        let mode = self.art.as_ref().map_or(crate::assets::art::ArtMode::Original, |art| art.borrow().mode());
        let key = (mode, appearance.flag_cache_key.clone(), appearance.flag_paths.clone(), appearance.ui_color);
        if let Some(image) = self.flags.get(&key) {
            return Some(image.clone());
        }
        let image = if let Some(art) = &self.art {
            art.borrow_mut().flag(&appearance.flag_cache_key, &appearance.flag_paths, appearance.ui_color, 82, 52)?
        } else {
            Rc::new(super::units::load_country_flag(game_dir, appearance)?)
        };
        self.flags.insert(key, image.clone());
        Some(image)
    }

    pub fn info(&mut self, game_dir: &Path, data: &GameData, tag: &str) -> CountryInfo {
        let ideologies = &self.ideologies;
        self.info.entry(tag.to_owned()).or_insert_with(|| load_country_info(game_dir, data, ideologies, tag)).clone()
    }
}

/// A copy of `e` whose named descendants are renamed by `f` (so one template
/// can be drawn many times with separate clicks and overrides).
fn renamed(e: &Element, f: &dyn Fn(&str) -> Option<String>) -> Element {
    let mut c = e.clone();
    if let Some(n) = f(&e.name) {
        c.name = n;
    }
    c.children = e.children.iter().map(|ch| renamed(ch, f)).collect();
    c
}

/// Sets the sprite of `e`'s descendant `name`.
fn set_sprite(e: &mut Element, name: &str, sprite: &str) {
    if e.name == name {
        e.sprite = Some(sprite.to_owned());
    }
    for c in &mut e.children {
        set_sprite(c, name, sprite);
    }
}

/// A leader portrait: a sprite, or a texture file drawn as an image override.
pub fn portrait(ui: &mut Ui, element: &mut Element, name: &str, portrait: &str) {
    if portrait.starts_with("GFX_") {
        ui.image_override_sizes.remove(name);
        ui.image_overrides.remove(name);
        set_sprite(element, name, portrait);
    } else if let Some(img) = ui.texture(portrait) {
        if let Some(size) = ui.texture_size(portrait) {
            ui.image_override_sizes.insert(name.to_owned(), size);
        }
        ui.image_overrides.insert(name.to_owned(), img);
    }
}

/// Draws the front end screen `screen` onto `canvas`.
pub fn draw(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    front: &mut Frontend,
    screen: Screen,
    game_dir: &Path,
    data: &GameData,
    appearances: &[crate::view::presentation::CountryAppearance],
) {
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    match screen {
        Screen::MainMenu => {
            for w in ["frontend_background", "mainmenu_panel_bottom"] {
                if let Some(e) = windows.get(w) {
                    ui.draw_element(canvas, e, full);
                }
            }
        }
        Screen::Scenario => draw_scenarios(ui, canvas, windows, front, full),
        Screen::Countries => draw_countries(ui, canvas, windows, front, full, game_dir, data, appearances),
        Screen::Game => {}
    }
}

fn draw_scenarios(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>, front: &Frontend, full: Rect) {
    if let Some(e) = windows.get("frontend_background") {
        ui.draw_element(canvas, e, full);
    }
    if let Some(b) = front.bookmarks.get(front.bookmark) {
        ui.text_overrides.insert("bookmark_title".into(), ui.loc.resolve(&b.name));
        ui.text_overrides.insert("bookmark_desc".into(), ui.loc.resolve(&b.desc));
    }
    ui.clickable.insert("bookmarks".into());
    if let Some(e) = windows.get("gamesetup_scenario_window") {
        ui.draw_element(canvas, e, full);
    }
    ui.clickable.remove("bookmarks");
    let (Some(grid), Some(entry)) = (layout_of(ui, "bookmarks"), windows.get("bookmark_entry")) else { return };
    for (i, b) in front.bookmarks.iter().enumerate() {
        let key = format!("bookmark_{i}");
        let mut e = renamed(entry, &|n| match n {
            "bookmark_entry" => Some(key.clone()),
            "icon" => Some(format!("{key}_icon")),
            "date" => Some(format!("{key}_date")),
            _ => None,
        });
        set_sprite(&mut e, &format!("{key}_icon"), &b.picture);
        let (y, m, d) = b.date;
        ui.text_overrides.insert(format!("{key}_date"), format!("{y}年{m}月{d}日"));
        ui.clickable.insert(key.clone());
        ui.draw_element(canvas, &e, Rect { x: grid.x + 260.0 * i as f32, y: grid.y, w: 260.0, h: grid.h });
    }
}

fn draw_countries(
    ui: &mut Ui,
    canvas: &mut Image,
    windows: &HashMap<String, Element>,
    front: &mut Frontend,
    full: Rect,
    game_dir: &Path,
    data: &GameData,
    appearances: &[crate::view::presentation::CountryAppearance],
) {
    let Some(b) = front.bookmarks.get(front.bookmark) else { return };
    let countries = b.countries.clone();
    let chosen = countries.iter().find(|c| c.tag == front.country).cloned();
    // The selected country's details.
    let tag = front.country.clone();
    let info = front.info(game_dir, data, &tag);
    let text = |ui: &Ui, key: &str| ui.loc.resolve(key);
    let leader_name = info.leader.as_ref().map(|(n, _)| text(ui, n)).unwrap_or_default();
    ui.text_overrides.insert("leader".into(), leader_name);
    ui.text_overrides.insert("ideology".into(), text(ui, &info.ideology));
    ui.text_overrides.insert("government".into(), text(ui, &info.party));
    ui.text_overrides.insert("elections".into(), text(ui, if info.elections { "TRIGGER_HAS_ELECTIONS" } else { "POLITICS_NOELECTIONS" }));
    // draw_text localises once; pre-resolving NEP would localise it again as Nepal.
    ui.text_overrides.insert("party".into(), format!("{tag}_{}_party", info.party));
    ui.text_overrides.insert("history".into(), chosen.as_ref().map(|c| text(ui, &c.history)).unwrap_or_default());
    ui.text_overrides.insert(
        "nation_title".into(),
        data.tag(&tag).map(|c| super::labels::country_name(&ui.loc, appearances.get(c as usize))).unwrap_or_else(|| text(ui, &tag)),
    );
    let mut window = windows.get("gamesetup_interesting_countries_window").cloned();
    if let (Some(w), Some((_, p))) = (&mut window, &info.leader) {
        portrait(ui, w, "minor_country_leader", p);
    }
    for c in ["countries", "countries_medium", "ideas", "focus"] {
        ui.clickable.insert(c.into());
    }
    if let Some(w) = &window {
        ui.draw_element(canvas, w, full);
    }
    let majors_at = layout_of(ui, "countries");
    let minors_at = layout_of(ui, "countries_medium");
    let ideas_at = layout_of(ui, "ideas");
    let focus_at = layout_of(ui, "focus");
    for c in ["countries", "countries_medium", "ideas", "focus"] {
        ui.clickable.remove(c);
    }

    let (mut major_i, mut minor_i) = (0, 0);
    for c in &countries {
        let (template, at, i) =
            if c.minor { ("country_entry_medium", minors_at, &mut minor_i) } else { ("country_entry", majors_at, &mut major_i) };
        let (Some(entry), Some(at)) = (windows.get(template), at) else { continue };
        // The medium row holds eight.
        if c.minor && *i >= 8 {
            continue;
        }
        let tag = &c.tag;
        let pick = format!("pick_{tag}");
        let mut e = renamed(entry, &|n| match n {
            "country" => Some(pick.clone()),
            "country_flag" => Some(format!("flag_{tag}")),
            "country_name" => Some(format!("name_{tag}")),
            "country_leader" => Some(format!("leader_{tag}")),
            _ => None,
        });
        if !c.minor
            && let Some((_, p)) = front.info(game_dir, data, tag).leader
        {
            portrait(ui, &mut e, &format!("leader_{tag}"), &p);
        }
        if let Some(flag) = data.tag(tag).and_then(|c| appearances.get(c as usize).and_then(|a| front.live_flag(game_dir, a))) {
            ui.image_overrides.insert(format!("flag_{tag}"), flag);
        }
        ui.text_overrides.insert(
            format!("name_{tag}"),
            data.tag(tag).map(|c| super::labels::country_name(&ui.loc, appearances.get(c as usize))).unwrap_or_else(|| ui.loc.resolve(tag)),
        );
        // The chosen country keeps its highlighted frame.
        if *tag == front.country {
            ui.frame_overrides.insert(pick.clone(), 2);
        } else {
            ui.frame_overrides.remove(&pick);
        }
        ui.draw_element(canvas, &e, Rect { x: at.x + 150.0 * *i as f32, y: at.y, w: 150.0, h: at.h });
        *i += 1;
    }

    // The bookmark's national spirits and focuses for the chosen country.
    let Some(chosen) = chosen else { return };
    if let (Some(at), Some(entry)) = (ideas_at, windows.get("spirit_idea_entry")) {
        for (i, idea) in chosen.ideas.iter().enumerate() {
            let pic = data.idea_data.ideas.get(idea).and_then(|d| d.picture.clone()).unwrap_or_else(|| idea.clone());
            let mut e = renamed(entry, &|n| (n == "icon").then(|| format!("idea_{i}")));
            set_sprite(&mut e, &format!("idea_{i}"), &format!("GFX_idea_{pic}"));
            ui.draw_element(canvas, &e, Rect { x: at.x + 70.0 * i as f32, y: at.y, w: 70.0, h: at.h });
        }
    }
    if let (Some(at), Some(entry)) = (focus_at, windows.get("focus_entry")) {
        let tree = data.focus.tree_for(&chosen.tag).and_then(|t| data.focus.trees.get(t));
        for (i, f) in chosen.focuses.iter().enumerate() {
            let icon = tree.and_then(|t| t.focuses.iter().find(|x| &x.id == f)).map_or("GFX_goal_unknown", |x| x.icon.as_str());
            let mut e = renamed(entry, &|n| (n == "icon").then(|| format!("focus_{i}")));
            set_sprite(&mut e, &format!("focus_{i}"), icon);
            ui.draw_element(canvas, &e, Rect { x: at.x + 70.0 * i as f32, y: at.y, w: 70.0, h: at.h });
        }
    }
}

/// Draws the in-game menu (Esc) over the game.
pub fn draw_ingame_menu(ui: &mut Ui, canvas: &mut Image, windows: &HashMap<String, Element>) {
    let full = Rect { x: 0.0, y: 0.0, w: canvas.width as f32, h: canvas.height as f32 };
    if let Some(e) = windows.get("ingamemenu") {
        ui.draw_element(canvas, e, full);
    }
}

#[cfg(test)]
#[path = "frontend_art_flag_tests.rs"]
mod art_flag_tests;
