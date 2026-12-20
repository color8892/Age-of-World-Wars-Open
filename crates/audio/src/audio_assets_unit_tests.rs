use super::*;
#[test]
fn catalog_links_real_ids_relative_music_and_effect_variants() {
    let mut c = Catalog::default();
    c.parse("music/hoi2/tracks.asset", r#"music={name=song file="song.ogg" volume=0.65}"#);
    c.parse("sound/gui/a.asset", "soundeffect={name=click_default volume=0.5 sounds={sound=a sound=b}}");
    c.parse("music/list.txt", "music_station=classic music={song=song chance={modifier={factor=2 has_war=yes}}}");
    assert_eq!(c.music["song"].path, "music/hoi2/song.ogg");
    assert_eq!(c.effects["click_default"].sounds, ["a", "b"]);
    assert_eq!(c.songs[0].station, "classic");
    assert_eq!(c.songs[0].rules[0].war, Some(true));
    for p in ["../outside.wav", "C:/secret.wav", "/outside.wav", "a/../../b"] {
        assert!(safe_relative(p).is_err());
    }
    c.parse("music/unknown.txt", "music={song=song chance={modifier={factor=1 unknown_trigger=yes}}}");
    assert!(!c.songs.last().unwrap().automatic);
    assert!(!c.diagnostics.is_empty());
}
#[test]
fn the_shipped_ui_sounds_resolve_read_and_decode() {
    // `content/audio` is an explicit audio root: the game directory itself supplies no audio.
    let audio = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/audio");
    let game = temp_dir("game-without-audio");
    let resolver = Resolver::selected(&game, Some(&audio)).unwrap();
    std::fs::remove_dir_all(&game).unwrap();
    let catalog = Catalog::from_resolver(&resolver).unwrap();
    assert!(catalog.diagnostics.is_empty(), "{:?}", catalog.diagnostics);
    assert_eq!(catalog.effects["click_default"].sounds.len(), 3);
    for effect in catalog.effects.values() {
        assert!(!effect.sounds.is_empty());
        for name in &effect.sounds {
            let asset = &catalog.sounds[name];
            let clip = super::super::audio_decode::decode(&resolver.read(&asset.path).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(clip.samples.iter().any(|v| v.abs() > 0.0001), "{name} decoded to silence");
        }
    }
}
fn temp_dir(label: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("aoww-audio-{label}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(root.join("music")).unwrap();
    root
}
#[test]
fn later_roots_replace_whole_files_including_removed_records() {
    let (low, high) = (temp_dir("low"), temp_dir("high"));
    std::fs::write(low.join("music/same.asset"), "music={name=removed file=old.wav} music={name=kept file=old.wav}").unwrap();
    std::fs::write(low.join("music/same.txt"), "music_station=old music={song=removed} music={song=kept}").unwrap();
    std::fs::write(high.join("music/SAME.asset"), "music={name=kept file=new.wav}").unwrap();
    std::fs::write(high.join("music/same.txt"), "music_station=new music={song=kept}").unwrap();
    let resolver = Resolver { roots: vec![low.clone(), high.clone()], description: String::new() };
    let catalog = Catalog::from_resolver(&resolver).unwrap();
    assert!(!catalog.music.contains_key("removed"));
    assert_eq!(catalog.music["kept"].path, "music/new.wav");
    assert_eq!((catalog.songs.len(), catalog.songs[0].station.as_str()), (1, "new"));
    std::fs::remove_dir_all(low).unwrap();
    std::fs::remove_dir_all(high).unwrap();
}
#[test]
fn only_own_packs_and_the_explicit_root_supply_audio() {
    let game = temp_dir("game");
    std::fs::write(game.join("music/a.asset"), "music={name=track file=a.wav}").unwrap();
    std::fs::write(game.join("music/a.wav"), b"original").unwrap();
    let none = Resolver::selected(&game, None).unwrap();
    assert!(none.definitions().unwrap().is_empty(), "an original-format directory contributes no audio");
    assert!(none.read("music/a.wav").is_err());
    let explicit = temp_dir("explicit");
    std::fs::write(explicit.join("music/b.wav"), b"own").unwrap();
    assert_eq!(Resolver::selected(&game, Some(&explicit)).unwrap().read("music/b.wav").unwrap(), b"own");
    assert!(Resolver::selected(&game, Some(&game.join("missing"))).is_err());
    std::fs::write(game.join("pack.txt"), "name = t\npack_format = 1\nstart_date = 1936.1.1\nlanguages = { english }\nsource = own\n")
        .unwrap();
    let own = Resolver::selected(&game, None).unwrap();
    assert_eq!(own.read("music/a.wav").unwrap(), b"original");
    assert_eq!(Catalog::from_resolver(&own).unwrap().music["track"].path, "music/a.wav");
    assert!(own.read("../outside").is_err());
    std::fs::remove_dir_all(game).unwrap();
    std::fs::remove_dir_all(explicit).unwrap();
}
