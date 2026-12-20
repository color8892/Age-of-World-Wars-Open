use super::*;
#[test]
fn null_device_mix_gains_pause_effects_clipping_and_event_dedup() {
    let clip = Arc::new(Clip { samples: vec![1.0; 16] });
    let mut mixer = Mixer::new(Gains { master: 0.5, music: 0.4, effects: 0.2, events: true });
    mixer.music(Arc::clone(&clip), 0.5);
    mixer.effect(clip, 1.0);
    assert_eq!(mixer.block(1), [0.2, 0.2]);
    mixer.paused = true;
    assert_eq!(mixer.block(1), [0.1, 0.1]);
    mixer.gains(Gains { master: 0.0, ..Gains::default() });
    assert!(mixer.block(512).iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    let mut limiter = Mixer::new(Gains { master: 1.0, music: 1.0, effects: 1.0, events: true });
    for _ in 0..30 {
        limiter.effect(Arc::new(Clip { samples: vec![1.0, -1.0] }), 1.0);
    }
    assert_eq!(limiter.effects.len(), 24);
    assert_eq!(limiter.block(1), [1.0, -1.0]);
    let mut gate = EventGate::default();
    assert!(gate.first("research:3:9".into()));
    assert!(!gate.first("research:3:9".into()));
    assert!(gate.first("research:3:10".into()));
    let controller = Controller::default();
    assert!(controller.worker.is_none());
    assert!(controller.tx.is_none());
}
#[test]
fn full_command_queue_keeps_latest_mute_for_null_mixer() {
    let (mut controller, rx) = Controller::recording(Gains::default());
    let latest = Arc::new(Mutex::new(Gains::default()));
    controller.latest_gains = Some(Arc::clone(&latest));
    for _ in 0..32 {
        controller.send(Command::Effect("irrelevant".into()));
    }
    controller.gains(Gains { master: 0.0, ..Gains::default() });
    assert_eq!(rx.try_iter().count(), 32);
    let mut mixer = Mixer::new(Gains::default());
    mixer.gains(*latest.lock().unwrap());
    mixer.music(Arc::new(Clip { samples: vec![1.0; 4096] }), 1.0);
    assert!(mixer.block(1024).iter().rev().take(100).all(|v| v.abs() < 0.00001));
}
#[test]
fn playlist_conditions_and_invalid_gains() {
    let song = Song {
        id: "real_song".into(),
        station: "classic".into(),
        automatic: true,
        rules: vec![super::super::audio_assets::Rule { factor: 2.0, war: Some(true), government: Some("democratic".into()) }],
    };
    assert_eq!(weight(&song, &Context { war: true, government: "democratic".into(), ..Context::default() }), 2.0);
    assert_eq!(weight(&song, &Context::default()), 0.0);
    assert_eq!(volume(f32::NAN, 0.5), 0.5);
    assert_eq!(volume(2.0, 0.5), 0.5);
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("aoww-audio-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for dir in ["music", "sound"] {
            std::fs::create_dir(root.join(dir)).unwrap();
        }
        let raw: Vec<u8> = (0..RATE * 2).flat_map(|_| [0u8, 32]).collect();
        let wav = audio_decode::test_wav(16, 1, &raw);
        std::fs::write(root.join("music/test.wav"), &wav).unwrap();
        std::fs::write(root.join("sound/click.wav"), &wav).unwrap();
        std::fs::write(root.join("music/test.asset"), "music={name=test_track file=test.wav volume=0.1}").unwrap();
        std::fs::write(root.join("music/list.txt"), "music_station=test music={song=test_track}").unwrap();
        std::fs::write(
            root.join("sound/test.asset"),
            "sound={name=test_click file=click.wav} soundeffect={name=click_default volume=0.4 sounds={sound=test_click}}",
        )
        .unwrap();
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        for file in ["music/test.wav", "sound/click.wav", "music/test.asset", "music/list.txt", "sound/test.asset"] {
            let _ = std::fs::remove_file(self.0.join(file));
        }
        for folder in ["music", "sound", ""] {
            let _ = std::fs::remove_dir(self.0.join(folder));
        }
    }
}
#[test]
fn real_parser_playlist_decoder_mixer_without_device() {
    let fixture = Fixture::new();
    let resolver = Resolver::test_root(fixture.0.clone());
    let mut catalog = Catalog::test_from_resolver(&resolver).unwrap();
    catalog.music.insert("test_next".into(), catalog.music["test_track"].clone());
    catalog.songs.push(Song { id: "test_next".into(), station: "test".into(), rules: Vec::new(), automatic: true });
    let mut player = Player::new(catalog, resolver, Gains::default());
    player.command(Command::Select("test_track".into()));
    let out = player.tick();
    assert_eq!(player.snapshot.current.as_deref(), Some("test_track"));
    assert!(out.iter().any(|v| v.abs() > 0.01));
    player.command(Command::Next);
    assert_eq!(player.snapshot.current.as_deref(), Some("test_next"));
    player.command(Command::Previous);
    assert_eq!(player.snapshot.current.as_deref(), Some("test_track"));
    player.command(Command::Effect("click_default".into()));
    assert_eq!(player.mixer.effects.len(), 1);
    player.command(Command::Gains(Gains { master: 0.0, ..Gains::default() }));
    player.tick();
    assert!(player.tick().iter().all(|v| v.abs() < 0.00001));
    player.command(Command::Pause);
    assert!(player.mixer.paused);
    player.command(Command::Select("test_track".into()));
    assert!(!player.mixer.paused);
}
#[test]
fn dummy_output_counts_queued_samples_and_drains_with_the_clock() {
    let mut output = Output {
        driver: "dummy".into(),
        shared: Arc::new(Mutex::new(VecDeque::new())),
        dummy: Some(DummyClock { start: Instant::now(), pushed: 0 }),
        _stream: None,
    };
    assert_eq!(output.queued_samples(), 0);
    output.queue(&vec![0.0; RATE as usize * 2]).unwrap();
    let queued = output.queued_samples();
    assert!(queued > RATE as usize, "a second of audio just queued must still be mostly pending, got {queued}");
    assert!(queued <= RATE as usize * 2);
    thread::sleep(Duration::from_millis(50));
    assert!(output.queued_samples() < queued, "the clock must drain the sink");
}
#[test]
fn dummy_device_worker_commands_are_isolated_from_real_audio() {
    const MARKER: &str = "AOWW_AUDIO_DUMMY_TEST_CHILD";
    const NAME: &str = "audio_engine::tests::dummy_device_worker_commands_are_isolated_from_real_audio";
    if std::env::var(MARKER).as_deref() != Ok("1") {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--test-threads=1", "--nocapture"])
            .env(MARKER, "1")
            .env("AOWW_AUDIO_DRIVER", "dummy")
            .output()
            .expect("audio dummy child");
        let out = String::from_utf8_lossy(&child.stdout);
        let err = String::from_utf8_lossy(&child.stderr);
        print!("{out}");
        eprint!("{err}");
        assert!(child.status.success(), "dummy child: {}", child.status);
        assert!(
            out.lines().any(|s| s.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;")),
            "dummy child must actually execute one passing test"
        );
        return;
    }
    assert_eq!(std::env::var("AOWW_AUDIO_DRIVER").as_deref(), Ok("dummy"));
    let fixture = Fixture::new();
    let mut controller = Controller::default();
    controller.test_resolver = Some(Resolver::test_root(fixture.0.clone()));
    assert!(!controller.started());
    controller.start(fixture.0.clone(), Some(fixture.0.clone()), Gains::default());
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        controller.poll();
        if controller.snapshot.current.is_some() && controller.snapshot.elapsed > 0.0 {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(controller.snapshot.driver, "dummy", "{:?}", controller.snapshot);
    assert_eq!(controller.snapshot.current.as_deref(), Some("test_track"), "{:?}", controller.snapshot);
    assert_eq!(controller.snapshot.tracks, [("test_track".into(), "test".into())], "synthetic worker must not import fallback definitions");
    controller.send(Command::Pause);
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        controller.poll();
        if controller.snapshot.paused {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(controller.snapshot.paused);
    controller.gains(Gains { master: 0.0, music: 0.25, effects: 0.75, events: false });
    controller.event("event-test".into(), "click_default");
    assert!(controller.gate.seen.is_empty());
    // Flood ordinary commands while the real dummy-device worker runs; the
    // final coalesced gain must eventually win even if try_send reports full.
    for _ in 0..512 {
        controller.send(Command::Effect("test_click".into()));
    }
    controller.gains(Gains { master: 0.0, ..Gains::default() });
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        controller.poll();
        if controller.snapshot.applied_gains.master == 0.0 {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(controller.snapshot.applied_gains.master, 0.0);
    drop(controller);
    drop(fixture);
}

#[test]
fn device_output_converts_rate_across_callbacks_and_keeps_front_channels() {
    let mut samples: VecDeque<_> = [0.75, -0.25].repeat(441).into();
    let mut phase = 0;
    let mut out = vec![0.0; 480 * 6];
    for part in out.chunks_mut(37 * 6) {
        device_frames(&mut samples, part, 6, 48000, &mut phase);
    }
    assert!(out.as_chunks::<6>().0.iter().all(|&f| f == [0.75, -0.25, 0.0, 0.0, 0.0, 0.0]));
    assert_eq!(phase, 0);
    assert!(samples.is_empty());
    let mut mono = [1.0; 2];
    device_frames(&mut VecDeque::from([0.75, -0.25]), &mut mono, 1, RATE, &mut phase);
    assert_eq!(mono, [0.25, 0.0]);
}
