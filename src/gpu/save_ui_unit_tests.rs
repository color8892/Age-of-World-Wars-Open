use super::*;

fn dialog(mode: Mode, names: &[&str]) -> SaveDialog {
    let entries = names
        .iter()
        .map(|n| Entry { path: PathBuf::from(DIR).join(format!("{n}.{EXT}")), name: (*n).to_owned(), modified: None })
        .collect();
    SaveDialog { mode, entries, selected: None, name: String::new(), scroll: 0, test_root: None }
}

/// Our own skin renders the code-drawn dialog in the Material 3 colour roles.
/// With `AOWW_DUMP_UI_DIR` set it also writes the picture for a visual check.
#[cfg(feature = "gui")]
#[test]
fn own_skin_draws_the_dialog_in_material_colours() {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.join("ui");
    let loc = crate::assets::loc::Loc::load(&manifest.join("content/own"), "english");
    let mut ui = Ui::new(&root, crate::assets::gfx::load(&root), loc);
    ui.set_own_root(true);
    let mut canvas = Image::new(1280, 720);
    let mut dlg = dialog(Mode::Save, &["alpha", "beta", "gamma"]);
    dlg.selected = Some(1);
    draw(&mut ui, &mut canvas, &dlg);
    assert!(ui.missing.is_empty(), "{:?}", ui.missing);
    // The dialog window: surface container #2A2720, opaque at its bottom margin.
    assert_eq!(canvas.pixel(640, 125 + 470 - 8), [0x2A, 0x27, 0x20, 255]);
    // List rows and buttons: the tonal button's surface-container-highest fill.
    let tonal = [0x4A, 0x47, 0x39, 255];
    assert!(canvas.rgba.chunks(4).filter(|p| *p == tonal).count() > 2000, "tonal buttons are drawn");
    if let Some(dir) = std::env::var_os("AOWW_DUMP_UI_DIR") {
        let buf: Vec<u32> = canvas
            .rgba
            .chunks(4)
            .map(|p| {
                let a = u32::from(p[3]);
                let over = |c: u8, bg: u32| (u32::from(c) * a + bg * (255 - a)) / 255;
                over(p[0], 10) << 16 | over(p[1], 12) << 8 | over(p[2], 16)
            })
            .collect();
        crate::render::write_png(&std::path::Path::new(&dir).join("save_dialog.png"), &buf, 1280, 720).unwrap();
    }
}

#[test]
fn names_lose_path_and_markup_characters() {
    assert_eq!(sanitize("  ../a/b:c*? "), "abc");
    assert_eq!(sanitize("§Rred[x]$y£"), "Rredxy");
    assert_eq!(sanitize("..."), "");
    assert_eq!(sanitize("GER_1936-01-06"), "GER_1936-01-06");
}

#[test]
fn save_writes_under_the_saves_directory_and_flags_overwrites() {
    let mut d = dialog(Mode::Save, &["alpha"]);
    assert_eq!(d.confirm(), Outcome::BadName, "an empty name cannot be saved");
    d.type_text("al/pha");
    assert_eq!(d.name, "alpha");
    assert!(d.overwrites());
    assert_eq!(d.confirm(), Outcome::Save(PathBuf::from("saves/alpha.aoww")));
    d.type_text("2");
    assert!(!d.overwrites());
    d.backspace();
    d.backspace();
    assert_eq!(d.name, "alph");
}

#[test]
fn load_needs_a_selected_row_and_rows_page() {
    let names: Vec<String> = (0..12).map(|i| format!("s{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut d = dialog(Mode::Load, &refs);
    assert_eq!(d.confirm(), Outcome::None);
    d.click("savedlg_row_2");
    assert_eq!(d.confirm(), Outcome::Load(PathBuf::from("saves/s2.aoww")));
    d.click("savedlg_next");
    d.click("savedlg_row_0");
    assert_eq!(d.confirm(), Outcome::Load(PathBuf::from("saves/s9.aoww")));
    d.click("savedlg_prev");
    assert_eq!(d.scroll, 0);
    assert_eq!(d.click("savedlg_cancel"), Outcome::Cancel);
}

#[test]
fn choosing_a_row_in_save_mode_copies_its_name() {
    let mut d = dialog(Mode::Save, &["one", "two"]);
    d.click("savedlg_row_1");
    assert_eq!(d.name, "two");
}
