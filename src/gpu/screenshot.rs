use super::*;

/// Camera placement for a screenshot: map point (x, z) and distance.
pub struct Shot {
    pub art_mode: assets::art::ArtMode,
    pub art_dir: PathBuf,
    pub at: (f32, f32, f32),
    pub size: (u32, u32),
    pub mode: MapMode,
    pub out: PathBuf,
    /// Panel window to show open, e.g. `countrypoliticsview`.
    pub panel: Option<String>,
    /// Hour of the day (UTC, 0..24) for the day/night terminator.
    pub hour: f32,
    /// Optional elapsed animation time; None preserves ordinary single-shot behavior.
    pub animation_time: Option<f32>,
}

/// Renders one frame offscreen with the GPU pipeline and writes it as PNG.
/// Strict batch-only validation. Single-shot parsing remains unchanged.
pub(crate) fn validate_batch_panel(
    world: &World,
    data: &GameData,
    player: u16,
    panel: &str,
    windows: &HashMap<String, Element>,
) -> Result<String, String> {
    let bad = || format!("invalid panel selector: {panel}");
    if let Some(seconds) = panel.strip_prefix("qol_clock:") {
        seconds.parse::<u64>().map_err(|_| bad())?;
        return Ok(panel.into());
    }
    let nums = |s: &str| s.parse::<usize>().map_err(|_| bad());
    let effective = if let Some(v) = panel.strip_prefix("state:") {
        let province = v.parse::<u32>().map_err(|_| bad())?;
        let snap = crate::query::take_snapshot_for(&crate::query::RULES, world, Some(player));
        if crate::query::economy_ui::state_details(&crate::query::RULES, world, &snap, player, province).is_none()
            || crate::query::state_details::state_live_details(&crate::query::RULES, world, player, province).is_none()
        {
            return Err(bad());
        }
        state_ui::PANEL
    } else if let Some(v) = panel.strip_prefix("template_models:") {
        let mut parts = v.split(':');
        let (first, second, third) = (parts.next(), parts.next(), parts.next());
        if parts.next().is_some() {
            return Err(bad());
        }
        let index = first.ok_or_else(bad)?.parse::<u8>().map_err(|_| bad())?;
        let kind = second.map(nums).transpose()?.unwrap_or(0);
        let page = third.map(nums).transpose()?.unwrap_or(0);
        let template = crate::query::app::division_template(world, player, index).ok_or_else(bad)?;
        let q = crate::query::designers::DesignerQueries::new(world, player);
        let mut policy = template_equipment_ui::PolicyUi::open(&q, Some(index), &template).map_err(|_| bad())?;
        if !q.policy_load_category(&mut policy.draft, kind) {
            return Err(bad());
        }
        if page >= policy.rows(&q).len().div_ceil(7).max(1) {
            return Err(bad());
        }
        division_designer_ui::PANEL
    } else if let Some(v) = panel.strip_prefix("template_lines:") {
        let mut parts = v.split(':');
        let (first, second, third) = (parts.next(), parts.next(), parts.next());
        if parts.next().is_some() {
            return Err(bad());
        }
        let index = first.ok_or_else(bad)?.parse::<u8>().map_err(|_| bad())?;
        let cell = second.map(nums).transpose()?.unwrap_or(5);
        let page = third.map(nums).transpose()?.unwrap_or(1);
        if crate::query::app::division_template(world, player, index).is_none()
            || cell >= 25
            || page > (crate::sim::DivisionTemplate::LINE_COUNT - 1) / 22
        {
            return Err(bad());
        }
        division_designer_ui::PANEL
    } else if panel == "techtree" || panel.starts_with("techtree:") {
        let parts: Vec<_> = panel.split(':').collect();
        if parts.len() > 3 {
            return Err(bad());
        }
        let folder = parts.get(1).filter(|s| !s.is_empty()).copied().unwrap_or("infantry_folder");
        if !data.tech.techs.iter().any(|t| t.folder == folder) {
            return Err(bad());
        }
        if let Some(id) = parts.get(2) {
            let id = id.parse::<u16>().map_err(|_| bad())? as usize;
            if !data.tech.techs.get(id).is_some_and(|t| t.folder == folder) {
                return Err(bad());
            }
        }
        research_ui::PANEL
    } else if panel == "tank_designer" || panel.starts_with("tank_designer:") {
        let parts: Vec<_> = panel.split(':').collect();
        if parts.len() > 4 {
            return Err(bad());
        }
        let q = crate::query::designers::DesignerQueries::new(world, player);
        let mut tank = tank_designer_ui::TankUi::open(&q);
        if let Some(id) = parts.get(1).filter(|s| !s.is_empty()) {
            let id = id.parse::<u32>().map_err(|_| bad())?;
            tank.click(&q, &format!("tank_parent_{id}")).map_err(|_| bad())?;
        }
        if let Some(slot) = parts.get(2).filter(|s| !s.is_empty()) {
            tank.click(&q, &format!("tank_slot_{slot}")).map_err(|_| bad())?;
            if let Some(page) = parts.get(3)
                && nums(page)? >= tank.candidates(&q).len().div_ceil(8).max(1)
            {
                return Err(bad());
            }
        } else if parts.len() > 3 {
            return Err(bad());
        }
        production_ui::PANEL
    } else if panel == "cryptology" || panel.starts_with("cryptology:") {
        if let Some(tag) = panel.strip_prefix("cryptology:") {
            if tag.is_empty() || tag.contains(':') || data.tag(tag).is_none() {
                return Err(bad());
            }
        } else if data.tag("POL").is_none() {
            return Err(bad());
        }
        intelligence_ui::PANEL
    } else {
        match panel {
            "production_picker" | "production_models" | "production_models_next" | "production_retool" => production_ui::PANEL,
            "lawpicker" | "politicsscrolled" | "politicsadvisor" => politics_ui::PANEL,
            "diplomacylist" => diplomacy_ui::PANEL,
            "doctrine_picker" => doctrine_ui::PANEL,
            "logistics_families" => logistics_ui::PANEL,
            "mainmenu" | "scenario" | "countries" | "ingamemenu" | "settings" | "settings_game" | "help" => return Ok(panel.into()),
            p if ["techtree", "tank_designer", "cryptology", "template_models", "template_lines", "state:"]
                .iter()
                .any(|prefix| p.starts_with(prefix)) =>
            {
                return Err(bad());
            }
            p if windows.contains_key(p) => return Ok(p.into()),
            _ => return Err(bad()),
        }
    };
    if !windows.contains_key(effective) {
        return Err(format!("panel window unavailable: {effective}"));
    }
    Ok(effective.into())
}

#[derive(Default)]
pub(crate) struct ShotTrace {
    pub injected_clock_utc_seconds: Option<u64>,
    pub faction_source: Option<u16>,
    pub war_source: Option<u16>,
    pub occupation_source: Option<u16>,
    pub player_event: Option<(u32, u16)>,
    pub legal_event_choices: Vec<u16>,
    pub rendered_event_choices: Vec<u16>,
    pub operative_event: Option<String>,
    pub operative_choices: Vec<u16>,
    pub rendered_operative_choices: Vec<u16>,
}

pub(super) fn shot_snapshot(world: &World, player: u16) -> Snapshot {
    let mut preview = world.clone();
    crate::query::take_live_snapshot(&mut preview, Some(player))
}

pub fn screenshot(game_dir: &Path, language: &str, world: &World, data: &GameData, player: u16, shot: &Shot) -> Result<(), String> {
    screenshot_with_trace(game_dir, language, world, data, player, shot, &mut ShotTrace::default())
}

pub(crate) fn screenshot_with_trace(
    game_dir: &Path,
    language: &str,
    world: &World,
    data: &GameData,
    player: u16,
    shot: &Shot,
    trace: &mut ShotTrace,
) -> Result<(), String> {
    let t = Instant::now();
    let textures = load_map_textures(game_dir, world)?;
    let (mut ui, windows) = new_ui(game_dir, language);
    ui.configure_art(shot.art_mode, &shot.art_dir)?;
    set_mapmode_buttons(&mut ui, shot.mode);
    // The army panel's sample rows, built while the UI is still borrowed
    // immutably (both overlay calls below need it).
    let army_view = crate::query::army_panel(&crate::query::RULES, world, player);
    let sample_armies = Some(army_ui::build_armies(&ui, &army_view));
    let mut r = pollster::block_on(Renderer::new(None, shot.size, &textures, crate::query::app::map_geometry(world).num_provinces()))?;
    r.animation_time = shot.animation_time;
    let (object_set, soldier_models) = load_objects(game_dir, world, data, &textures);
    r.set_objects(&object_set)?;
    println!("GPU: {} (setup {:.0} ms)", r.adapter_name, t.elapsed().as_secs_f64() * 1000.0);
    // The live evaluator may mutate script scratch; isolate all preview effects.
    let snap = shot_snapshot(world, player);
    record_event_trace(&snap, trace);
    let flags = province_flags(world, &snap, player, true);
    r.fog = true;
    r.clock = (day_of_year(crate::query::app::simulation_date(world)), shot.hour);
    upload_provinces(
        &mut r,
        world,
        &snap,
        player,
        shot.mode,
        &province_states(data, crate::query::app::map_geometry(world).num_provinces()),
        &flags,
    );
    r.set_counter_atlas(&units::build_atlas(
        &mut ui,
        game_dir,
        &crate::query::presentation::country_appearances(world),
        units::CounterColor::default(),
    ));
    r.set_supply_atlas(&supply::build_atlas(&mut ui));
    r.set_battle_atlas(&battles::build_atlas(&mut ui));
    setup_labels(&mut r, game_dir, &ui, world, &snap)?;
    let cam = setup_scene(&mut r, game_dir, world, &snap, &flags, player, shot, &object_set, &soldier_models);
    set_live_player_flag(&mut ui, game_dir, world, player);
    let values = topbar_values(&ui, player, data, &snap, crate::query::app::simulation_date(world));
    let view = view_fraction(&cam, shot.size);
    let t = Instant::now();
    let alert_list = alerts(player, world, &snap, 0, &ui.loc);
    set_focus_overrides(&mut ui, world, &snap, data, player);
    let names = state_names(&ui, data);
    let state_name = |id: u32| names.get(&id).cloned();
    let fv = crate::query::app::focus_tree(world, player)
        .map(|tree| focus_ui::initial_scroll(tree, shot.size))
        .and_then(|sc| focus_view(world, &snap, player, sc, &state_name));
    let mut overlay = render_panel_overlay(
        &mut ui,
        &windows,
        game_dir,
        world,
        data,
        &snap,
        player,
        shot,
        &values,
        view,
        &alert_list,
        fv.as_ref(),
        &names,
        &sample_armies,
        trace,
    );
    if shot.mode == MapMode::Supply {
        supply::draw_rail_legend(&mut ui, &mut overlay);
    }
    println!("UI composited in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    warm_recomposite(
        &mut ui,
        &windows,
        world,
        data,
        &snap,
        player,
        shot,
        &values,
        view,
        &alert_list,
        fv.as_ref(),
        sample_armies,
        &mut overlay,
        trace,
    );
    r.set_overlay(&overlay);
    capture_and_write_png(&mut r, &cam, shot)
}

fn record_event_trace(snap: &Snapshot, trace: &mut ShotTrace) {
    trace.player_event = snap.player_event;
    trace.legal_event_choices = snap.player_event_choices.clone();
    trace.operative_event = snap.operative_event.as_ref().map(|e| e.event_id.clone());
    trace.operative_choices = snap.operative_event.as_ref().map(|e| e.choices.iter().map(|c| c.index).collect()).unwrap_or_default();
}

fn setup_labels(r: &mut Renderer, game_dir: &Path, ui: &Ui, world: &World, snap: &Snapshot) -> Result<(), String> {
    let t = Instant::now();
    let labels = new_labels(game_dir, ui, world)?;
    r.set_label_atlas(labels.atlas());
    let glyphs = labels.layout(crate::query::app::map_geometry(world), &crate::query::presentation::map_label_regions(world, snap));
    r.set_labels(&glyphs);
    if std::env::var_os("AOWW_DEBUG_LABELS").is_some() {
        let a = labels.atlas();
        let write_atlas = || -> Result<(), Box<dyn std::error::Error>> {
            let mut enc = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create("shots/label_atlas.png")?), a.width, a.height);
            enc.set_color(png::ColorType::Rgba);
            enc.write_header()?.write_image_data(&a.rgba)?;
            Ok(())
        };
        if let Err(error) = write_atlas() {
            eprintln!("label atlas write failed: {error}");
        }
        for g in glyphs.iter().take(5) {
            println!("{g:?}");
        }
    }
    println!(
        "country names: {} glyphs, atlas {}x{}, {:.0} ms",
        glyphs.len(),
        labels.atlas().width,
        labels.atlas().height,
        t.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}

fn setup_scene(
    r: &mut Renderer,
    game_dir: &Path,
    world: &World,
    snap: &Snapshot,
    flags: &[u32],
    player: u16,
    shot: &Shot,
    object_set: &objects::ObjectSet,
    soldier_models: &[Option<(usize, f32)>],
) -> Camera {
    let positions = units::unit_positions(game_dir, crate::query::app::map_geometry(world));
    // Divisions under the player's command show as selected, with their orders.
    let commanded: HashSet<u32> = snap.units.iter().filter(|u| u.owner == player && u.manual).map(|u| u.loc).collect();
    let is_selected = |p: usize| u32::try_from(p).is_ok_and(|p| commanded.contains(&p));
    r.set_counters(&units::instances(
        &crate::query::presentation::visible_counters(&crate::query::RULES, world, snap, flags, player),
        &positions,
        crate::query::app::map_geometry(world).width as f32,
        shot.at.0,
        &is_selected,
    ));
    r.set_orders(&order_arrows(snap, &positions, crate::query::app::map_geometry(world).width as f32, player));
    r.set_battles(&battles::instances(snap, &positions, crate::query::app::map_geometry(world).width as f32, flags, player));
    let mut cam =
        Camera::new(Vec2::new(crate::query::app::map_geometry(world).width as f32, crate::query::app::map_geometry(world).height as f32));
    cam.target = Vec2::new(shot.at.0, shot.at.1);
    cam.dist = shot.at.2;
    cam.aspect = shot.size.0 as f32 / shot.size.1 as f32;
    let mut scratch = (Vec::new(), Vec::new());
    let soldiers = soldier_instances(world, snap, &positions, soldier_models, flags, player);
    update_objects(r, object_set, &soldiers, &cam, &mut scratch, &objects::ObjectLayers { trees: true, buildings: true, cities: true });
    println!("3D objects in view: {}", scratch.0.len());
    cam
}

#[allow(clippy::too_many_arguments)]
fn render_panel_overlay(
    ui: &mut Ui,
    windows: &HashMap<String, Element>,
    game_dir: &Path,
    world: &World,
    data: &GameData,
    snap: &Snapshot,
    player: u16,
    shot: &Shot,
    values: &[(&str, String)],
    view: Option<[f32; 4]>,
    alert_list: &[Alert],
    fv: Option<&focus_ui::FocusView<'_>>,
    names: &HashMap<u32, String>,
    sample_armies: &Option<army_ui::Armies>,
    trace: &mut ShotTrace,
) -> Image {
    // `--panel mainmenu|scenario|countries|ingamemenu`: the game's menus.
    let menu = match shot.panel.as_deref() {
        Some("mainmenu") => Some(frontend::Screen::MainMenu),
        Some("scenario") => Some(frontend::Screen::Scenario),
        Some("countries") => Some(frontend::Screen::Countries),
        _ => None,
    };
    if let Some(screen) = menu {
        let mut front = frontend::Frontend::new(game_dir);
        front.set_art(ui.art_handle());
        front.country = data.countries.get(player as usize).map(|c| c.tag.clone()).unwrap_or_default();
        let mut canvas = Image::new(shot.size.0, shot.size.1);
        frontend::draw(
            ui,
            &mut canvas,
            windows,
            &mut front,
            screen,
            game_dir,
            data,
            &crate::query::presentation::country_appearances(world),
        );
        canvas
    } else if shot.panel.as_deref() == Some("ingamemenu") {
        let mut canvas = compose_overlay(ui, windows, None, values, shot.size, view, alert_list, fv, None);
        frontend::draw_ingame_menu(ui, &mut canvas, windows);
        canvas
    } else if matches!(shot.panel.as_deref(), Some("settings" | "settings_game")) {
        // The settings window over the game. `settings` previews the video
        // tab; `settings_game` previews the game tab and its language selector.
        let cfg = config::Config {
            language: ui.loc.language.trim_start_matches("l_").to_owned(),
            disabled_features: vec!["weather".into()],
            ..config::Config::default()
        };
        let mut s = settings_ui::SettingsUi::open(&cfg, (shot.size.0, shot.size.1), vec![(1920, 1080), (2560, 1440)]);
        s.tab = usize::from(shot.panel.as_deref() == Some("settings"));
        let mut canvas = compose_overlay(ui, windows, None, values, shot.size, view, alert_list, fv, None);
        s.prepare(ui);
        ui.clear_controls();
        settings_ui::draw(ui, &mut canvas, windows, &s);
        canvas
    } else if shot.panel.as_deref() == Some("help") {
        // The help window over the game.
        let mut canvas = compose_overlay(ui, windows, None, values, shot.size, view, alert_list, fv, None);
        help_ui::prepare(ui);
        ui.clear_controls();
        help_ui::draw(ui, &mut canvas, windows);
        canvas
    } else {
        render_ingame_panel_overlay(
            ui,
            windows,
            game_dir,
            world,
            data,
            snap,
            player,
            shot,
            values,
            view,
            alert_list,
            fv,
            names,
            sample_armies,
            trace,
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn render_ingame_panel_overlay(
    ui: &mut Ui,
    windows: &HashMap<String, Element>,
    game_dir: &Path,
    world: &World,
    data: &GameData,
    snap: &Snapshot,
    player: u16,
    shot: &Shot,
    values: &[(&str, String)],
    view: Option<[f32; 4]>,
    alert_list: &[Alert],
    fv: Option<&focus_ui::FocusView<'_>>,
    names: &HashMap<u32, String>,
    sample_armies: &Option<army_ui::Armies>,
    trace: &mut ShotTrace,
) -> Image {
    // Production picker aliases also render model pagination and retooling for visual QA.
    let picker =
        matches!(shot.panel.as_deref(), Some("production_picker" | "production_models" | "production_models_next" | "production_retool"));
    let state_province = shot.panel.as_deref().and_then(|p| p.strip_prefix("state:")).and_then(|p| p.parse::<u32>().ok());
    let model_picker = shot.panel.as_deref().and_then(|p| p.strip_prefix("template_models:")).and_then(|p| {
        let mut args = p.split(':');
        Some((
            args.next()?.parse::<u8>().ok()?,
            args.next().unwrap_or("0").parse::<usize>().ok()?,
            args.next().unwrap_or("0").parse::<usize>().ok()?,
        ))
    });
    let tank_shot = shot.panel.as_deref().and_then(|p| p.strip_prefix("tank_designer"));
    let line_picker = shot.panel.as_deref().and_then(|p| p.strip_prefix("template_lines:")).and_then(|p| {
        let mut args = p.split(':');
        Some((
            args.next()?.parse::<u8>().ok()?,
            args.next().unwrap_or("5").parse::<usize>().ok()?,
            args.next().unwrap_or("1").parse::<usize>().ok()?,
        ))
    });
    let crypto_shot = shot.panel.as_deref().and_then(|p| p.strip_prefix("cryptology"));
    let panel = if crypto_shot.is_some() {
        Some(intelligence_ui::PANEL)
    } else if picker || tank_shot.is_some() {
        Some(production_ui::PANEL)
    } else if state_province.is_some() {
        Some(state_ui::PANEL)
    } else if model_picker.is_some() || line_picker.is_some() {
        Some(division_designer_ui::PANEL)
    } else if shot.panel.as_deref() == Some("logistics_families") {
        Some(logistics_ui::PANEL)
    } else {
        shot.panel.as_deref()
    };
    let cipher_ui = intelligence_ui::IntelligenceUi {
        crypto: crypto_shot.is_some(),
        target: crypto_shot.and_then(|args| data.tag(args.trim_start_matches(':'))).or_else(|| crypto_shot.and_then(|_| data.tag("POL"))),
        ..Default::default()
    };
    let mut state = production_ui::ProductionUi {
        logistics_page: usize::from(shot.panel.as_deref() == Some("logistics_families")),
        picker: picker.then_some(if shot.panel.as_deref() == Some("production_picker") {
            production_ui::Category::Infantry
        } else {
            production_ui::Category::Armor
        }),
        picker_page: usize::from(shot.panel.as_deref() == Some("production_models_next")),
        target_line: (shot.panel.as_deref() == Some("production_retool"))
            .then(|| crate::query::app::armor_retool_line(world, player))
            .flatten(),
        ..Default::default()
    };
    // `--panel techtree`: the research panel's technology tree (infantry folder).
    if let Some(args) = tank_shot {
        let mut tank = tank_designer_ui::TankUi::open(&crate::query::designers::DesignerQueries::new(world, player));
        let mut args = args.trim_start_matches(':').split(':');
        if let Some(id) = args.next().and_then(|s| s.parse::<u32>().ok()) {
            let _ = tank.click(&crate::query::designers::DesignerQueries::new(world, player), &format!("tank_parent_{id}"));
            tank.deriving = true;
        }
        if let Some(slot) = args.next().filter(|s| !s.is_empty()) {
            let _ = tank.click(&crate::query::designers::DesignerQueries::new(world, player), &format!("tank_slot_{slot}"));
            tank.page = args.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        }
        state.tank = Some(tank);
    }
    // Optional folder and hovered technology for reproducible UI acceptance.
    let mut tree_args = shot.panel.as_deref().unwrap_or("").split(':');
    let tree = tree_args.next() == Some("techtree");
    let panel = if tree { Some(research_ui::PANEL) } else { panel };
    let mut research = research_ui::ResearchUi { tree_open: tree, ..Default::default() };
    if tree {
        if let Some(folder) = tree_args.next().filter(|s| !s.is_empty()) {
            research.folder = folder.into();
        }
        if let Some(tech) = tree_args.next().and_then(|s| s.parse::<u16>().ok()) {
            ui.hovered = Some(format!("tech_{tech}"));
        }
    }
    // `--panel lawpicker`: the politics panel with the economy law picker open.
    let picker = shot.panel.as_deref() == Some("lawpicker");
    let panel = if picker { Some(politics_ui::PANEL) } else { panel };
    let politics_scrolled = shot.panel.as_deref() == Some("politicsscrolled");
    let politics_advisor = shot.panel.as_deref() == Some("politicsadvisor");
    let panel = if politics_scrolled || politics_advisor { Some(politics_ui::PANEL) } else { panel };
    let pstate = politics_ui::PoliticsUi {
        picker: picker.then(|| "economy".to_owned()),
        advisor_picker: politics_advisor.then_some(0),
        scroll: if politics_scrolled { politics_ui::max_scroll(shot.size.1) } else { 0.0 },
        ..Default::default()
    };
    let mut snap = snap.clone();
    // `--panel countryconstructionsview`: with a sample construction queue.
    if panel == Some(construction_ui::PANEL) {
        let mine = crate::query::app::held_states(world, player, 4);
        snap.build_free = 30;
        snap.build_queue = mine
            .iter()
            .enumerate()
            .map(|(i, &s)| {
                (
                    s,
                    if i % 2 == 1 {
                        crate::country_ai::BuildingKind::MilitaryFactory
                    } else {
                        crate::country_ai::BuildingKind::CivilFactory
                    },
                    0.2 * i as f32 + 0.1,
                    [15, 15, 0, 0].get(i).copied().unwrap_or(0),
                    false,
                    0,
                    0,
                )
            })
            .collect();
    }
    let build_state_name = |s: u32| data.states.get(s as usize).and_then(|st| names.get(&st.id)).cloned().unwrap_or_default();
    // `--panel countrydeploymentview`: with a sample training queue.
    if panel == Some(deployment_ui::PANEL) {
        snap.training =
            vec![(0, 30, 90, 1.0, true, 1, u32::MAX), (0, 60, 90, 0.4, true, 1, u32::MAX), (0, 90, 90, 0.0, false, 1, u32::MAX)];
        if snap.templates.get(player as usize).is_some_and(|t| t.len() > 1) {
            snap.training.push((1, 45, 90, 0.7, true, 1, u32::MAX));
        }
    }
    let snap = &snap;
    let tag = data.countries.get(player as usize).map(|c| c.tag.clone()).unwrap_or_default();
    // `--panel countrydiplomacyview`: towards the country the player's
    // capital borders first (another country than the player).
    let mut front = frontend::Frontend::new(game_dir);
    front.set_art(ui.art_handle());
    // `--panel diplomacylist`: the player's own diplomacy, the country list.
    let list_mode = shot.panel.as_deref() == Some("diplomacylist");
    let panel = if list_mode { Some(diplomacy_ui::PANEL) } else { panel };
    // `--panel doctrine_picker`: the doctrine view with its selection list open.
    let doctrine_picker = shot.panel.as_deref() == Some("doctrine_picker");
    let panel = if doctrine_picker { Some(doctrine_ui::PANEL) } else { panel };
    let target = if list_mode { player } else { data.tag("POL").or_else(|| data.tag("FRA")).filter(|&t| t != player).unwrap_or(player) };
    let target_tag = data.countries.get(target as usize).map(|c| c.tag.clone()).unwrap_or_default();
    let target_info = front.info(game_dir, data, &target_tag);
    let diplomacy = diplomacy_ui::Diplo {
        snap,
        panel: &crate::query::government::diplomacy_panel(&crate::query::RULES, world, snap, player, target),
        action_scroll: 0,
        player,
        target,
        tag: &target_tag,
        info: &target_info,
        flag: live_flag(&mut front, game_dir, world, target),
        focus: crate::query::app::focus_tree(world, target),
        ideas: &data.idea_data,
        colors: politics_ui::load_colors(game_dir),
        list: crate::query::app::diplomacy_preview_countries(world, snap, player)
            .into_iter()
            .take(if list_mode { diplomacy_ui::LIST_ROWS } else { 0 })
            .map(|c| (c, country_name(&ui.loc, world, c), live_flag(&mut front, game_dir, world, c)))
            .collect(),
    };
    let leader = frontend::Frontend::new(game_dir).info(game_dir, data, &tag);
    let faction = faction_with_fallback(ui, world, snap, data, player, &mut front, game_dir, trace);
    let war = war_with_fallback(ui, world, snap, player, &mut front, game_dir, trace);
    let occupation = occupation_with_fallback(ui, world, snap, player, &mut front, game_dir, names, trace);
    let doctrine =
        doctrine_ui::build(ui, &crate::query::presentation::doctrine_panel(&crate::query::RULES, world, player, 0), doctrine_picker);
    let navy_air = if panel == Some(navy_air_ui::NAVY_PANEL) || panel == Some(navy_air_ui::AIR_PANEL) {
        Some(navy_air_ui::build(&crate::query::presentation::navy_air_panel(world, player)))
    } else {
        None
    };
    let army = if panel == Some(army_ui::PANEL) { Some(army_ui::build(ui, snap, player, &ui.loc.resolve(&tag))) } else { None };
    let state_view = if panel == Some(state_ui::PANEL) {
        let cap = state_province.unwrap_or_else(|| snap.capital.get(player as usize).copied().unwrap_or(0));
        state_view(ui, snap, world, data, &mut front, game_dir, names, player, cap)
    } else {
        None
    };
    let subject_rows = politics_ui::subject_rows(&crate::query::government::subjects(world, player), &mut front, game_dir, &ui.loc);
    let exile_rows =
        politics_ui::exile_rows(&crate::query::government::exiles(&crate::query::RULES, world, player), &mut front, game_dir, &ui.loc);
    let politics = politics_ui::Politics {
        snap,
        panel: &crate::query::government::politics_panel(world, snap, player),
        player,
        tag: &tag,
        leader: &leader,
        focus: crate::query::app::focus_tree(world, player),
        ideas: &data.idea_data,
        colors: politics_ui::load_colors(game_dir),
        subjects: &subject_rows,
        exiles: &exile_rows,
    };
    let trade_rows = trade_rows_for(ui, snap, world, &mut front, game_dir, player, &trade_ui::TradeUi::default());
    let tension_rows =
        tension_rows_for(ui, world, &mut front, game_dir, crate::query::app::tension_history(world), &tension_ui::TensionUi::default());
    let sample_designer = sample_designer_ui(world, player, line_picker, model_picker);
    compose_overlay(
        ui,
        windows,
        panel,
        values,
        shot.size,
        view,
        alert_list,
        fv,
        Some(PanelData {
            snap,
            player,
            prod: &state,
            production: crate::query::economy_ui::production_panel(
                &crate::query::RULES,
                world,
                snap,
                player,
                state.picker.map(production_ui::Category::core),
                state.target_line,
            ),
            designers: crate::query::designers::DesignerQueries::new(world, player),
            naval_designers: crate::query::naval_designer::NavalDesignerQueries::new(world, player),
            research: &research,
            tech: &data.tech,
            events: &data.events,
            game_data: data,
            event_scroll: 0,
            politics: Some((politics, &pstate)),
            deploy: Some((&Default::default(), &data.unit_data)),
            designer: Some((&sample_designer, &data.unit_data)),
            construction: Some((
                &construction_ui::ConstructionUi { picking: Some(crate::country_ai::BuildingKind::CivilFactory), ..Default::default() },
                &build_state_name,
                crate::query::catalog_construction::panel(&crate::query::RULES, world, player, None, false),
            )),
            diplomacy: Some(diplomacy),
            player_flag: live_flag(&mut front, game_dir, world, player),
            decisions: Some((&Default::default(), &data.decision_data)),
            trade: Some((&Default::default(), trade_rows)),
            officers: Some(&Default::default()),
            spirits: if panel == Some(officer_ui::PANEL) {
                crate::query::government::military_spirits(&crate::query::RULES, world, player)
            } else {
                Vec::new()
            },
            faction,
            war,
            occupation,
            doctrine: Some(doctrine),
            intelligence: Some((
                crate::query::government::intelligence_panel(&crate::query::RULES, world, snap, player, cipher_ui.target),
                &cipher_ui,
            )),
            state_view,
            state_detail_page: 0,
            navy_air,
            army,
            armies: sample_armies.clone(),
            army_picking: Some(1),
            army_scroll: 0,
            general_scroll: 0,
            group_picking: None,
            marshal_picking: None,
            other_picker_scroll: 0,
            group_list_scroll: 0,
            tension: Some((&tension_ui::TensionUi::default(), tension_rows)),
        }),
    )
}

#[allow(clippy::too_many_arguments)]
fn faction_with_fallback(
    ui: &Ui,
    world: &World,
    snap: &Snapshot,
    data: &GameData,
    player: u16,
    front: &mut frontend::Frontend,
    game_dir: &Path,
    trace: &mut ShotTrace,
) -> Option<faction_ui::Faction> {
    // `--panel countryfactionview`: a faction leader if the player has no
    // faction (the shot still shows a populated panel).
    let mut faction = faction_ui::build(
        ui,
        crate::query::presentation::faction_panel(&crate::query::RULES, world, snap, data, player).as_ref(),
        front,
        game_dir,
    );
    if faction.is_some() {
        trace.faction_source = Some(player);
        return faction;
    }
    let leader_idx = (0..aoww_types::cast::to_u16(snap.faction_leader.len()))
        .find(|&c| snap.faction_leader.get(c as usize).copied().flatten() == Some(c));
    if let Some(c) = leader_idx {
        faction = faction_ui::build(
            ui,
            crate::query::presentation::faction_panel(&crate::query::RULES, world, snap, data, c).as_ref(),
            front,
            game_dir,
        );
        if faction.is_some() {
            trace.faction_source = Some(c);
        }
    }
    faction
}

fn war_with_fallback(
    ui: &Ui,
    world: &World,
    snap: &Snapshot,
    player: u16,
    front: &mut frontend::Frontend,
    game_dir: &Path,
    trace: &mut ShotTrace,
) -> Option<war_ui::War> {
    // `--panel waroverview_window`: a country at war if the player is at
    // peace (the shot still shows a populated panel).
    let mut war =
        war_ui::build(ui, crate::query::presentation::war_panel(&crate::query::RULES, world, snap, player).as_ref(), front, game_dir);
    if war.is_some() {
        trace.war_source = Some(player);
        return war;
    }
    if let Some(c) = crate::query::presentation::first_country_at_war(world, snap) {
        war = war_ui::build(ui, crate::query::presentation::war_panel(&crate::query::RULES, world, snap, c).as_ref(), front, game_dir);
        if war.is_some() {
            trace.war_source = Some(c);
        }
    }
    war
}

#[allow(clippy::too_many_arguments)]
fn occupation_with_fallback(
    ui: &Ui,
    world: &World,
    snap: &Snapshot,
    player: u16,
    front: &mut frontend::Frontend,
    game_dir: &Path,
    names: &HashMap<u32, String>,
    trace: &mut ShotTrace,
) -> Option<occupation_ui::Occupation> {
    // `--panel countryoccupationview`: a country that occupies land if the
    // player does not (the shot still shows a populated panel).
    let mut occupation = occupation_ui::build(
        ui,
        &crate::query::government::occupation_panel(world, snap, player),
        front,
        game_dir,
        names,
        occupation_ui::Tab::Resistance,
    );
    if occupation.as_ref().is_some_and(|o| !o.entries.is_empty()) {
        trace.occupation_source = Some(player);
        return occupation;
    }
    if let Some(c) = crate::query::government::first_occupier(world, snap) {
        occupation = occupation_ui::build(
            ui,
            &crate::query::government::occupation_panel(world, snap, c),
            front,
            game_dir,
            names,
            occupation_ui::Tab::Resistance,
        );
        if occupation.is_some() {
            trace.occupation_source = Some(c);
        }
    }
    occupation
}

fn sample_designer_ui(
    world: &World,
    player: u16,
    line_picker: Option<(u8, usize, usize)>,
    model_picker: Option<(u8, usize, usize)>,
) -> division_designer_ui::DesignerUi {
    let mut sample_designer =
        division_designer_ui::DesignerUi::new(None, crate::sim::DivisionTemplate::standard_infantry(), deployment_ui::PANEL);
    if let Some((index, cell, page)) = line_picker
        && let Some(template) = crate::query::app::division_template(world, player, index)
    {
        sample_designer = division_designer_ui::DesignerUi::new(Some(index), template.clone(), deployment_ui::PANEL);
        sample_designer.line_cell = Some(cell.min(24));
        sample_designer.line_page = page.min((crate::sim::DivisionTemplate::LINE_COUNT - 1) / 22);
    }
    if let Some((index, kind, page)) = model_picker
        && let Some(template) = crate::query::app::division_template(world, player, index)
    {
        sample_designer = division_designer_ui::DesignerUi::new(Some(index), template.clone(), deployment_ui::PANEL);
        if let Ok(mut policy) =
            template_equipment_ui::PolicyUi::open(&crate::query::designers::DesignerQueries::new(world, player), Some(index), &template)
        {
            policy.load_category(&crate::query::designers::DesignerQueries::new(world, player), kind);
            policy.page = page;
            sample_designer.models = Some(policy);
        }
    }
    sample_designer
}

#[allow(clippy::too_many_arguments)]
fn warm_recomposite(
    ui: &mut Ui,
    windows: &HashMap<String, Element>,
    world: &World,
    data: &GameData,
    snap: &Snapshot,
    player: u16,
    shot: &Shot,
    values: &[(&str, String)],
    view: Option<[f32; 4]>,
    alert_list: &[Alert],
    fv: Option<&focus_ui::FocusView<'_>>,
    sample_armies: Option<army_ui::Armies>,
    overlay: &mut Image,
    trace: &mut ShotTrace,
) {
    let t = Instant::now();
    compose_overlay(
        ui,
        windows,
        shot.panel.as_deref(),
        values,
        shot.size,
        view,
        alert_list,
        fv,
        Some(PanelData {
            snap,
            player,
            prod: &Default::default(),
            production: crate::query::economy_ui::production_panel(&crate::query::RULES, world, snap, player, None, None),
            designers: crate::query::designers::DesignerQueries::new(world, player),
            naval_designers: crate::query::naval_designer::NavalDesignerQueries::new(world, player),
            research: &Default::default(),
            tech: &data.tech,
            events: &data.events,
            game_data: data,
            event_scroll: 0,
            politics: None,
            deploy: None,
            designer: None,
            construction: None,
            diplomacy: None,
            player_flag: None,
            decisions: None,
            trade: None,
            officers: None,
            spirits: Vec::new(),
            faction: None,
            war: None,
            occupation: None,
            doctrine: None,
            intelligence: None,
            state_view: None,
            state_detail_page: 0,
            navy_air: None,
            army: None,
            armies: sample_armies,
            army_picking: None,
            army_scroll: 0,
            general_scroll: 0,
            group_picking: None,
            marshal_picking: None,
            other_picker_scroll: 0,
            group_list_scroll: 0,
            tension: None,
        }),
    );
    trace.rendered_event_choices = ui.hits.iter().filter_map(|hit| event_ui::click(&hit.name)).collect();
    trace.rendered_operative_choices = ui.hits.iter().filter_map(|hit| event_ui::operative_click(&hit.name)).collect();
    println!("UI re-composited (warm caches) in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    if let Some(seconds) = shot.panel.as_deref().and_then(|p| p.strip_prefix("qol_clock:")).and_then(|s| s.parse::<u64>().ok()) {
        trace.injected_clock_utc_seconds = Some(seconds);
        singleplayer_settings::draw_clock(ui, overlay, seconds);
    }
}

fn capture_and_write_png(r: &mut Renderer, cam: &Camera, shot: &Shot) -> Result<(), String> {
    // First frame includes pipeline warm-up; then measure steady-state GPU frame time.
    r.render(cam, 0, 0);
    let img = r.capture()?;
    const FRAMES: u32 = 60;
    let t = Instant::now();
    for _ in 0..FRAMES {
        r.render(cam, 0, 0);
    }
    r.capture()?;
    let per_frame = t.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64;
    println!("{}x{}: {per_frame:.1} ms per frame ({:.0} FPS) on this GPU", shot.size.0, shot.size.1, 1000.0 / per_frame);
    let file = std::fs::File::create(&shot.out).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&img.rgba).map_err(|e| e.to_string())?;
    println!("wrote {}", shot.out.display());
    Ok(())
}
