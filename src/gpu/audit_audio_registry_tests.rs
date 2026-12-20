use super::*;
#[test]
fn audio_controls_and_supported_slider_consumers_are_registered() {
    for name in [
        "event_sounds_checkbox",
        "musicplayer_button",
        "playlist_button",
        "music_next_button",
        "music_pause_button",
        "audio_open",
        "audio_close",
        "audio_next",
        "audio_previous",
        "audio_pause",
        "audio_page_next",
        "audio_page_previous",
        "audio_all_stations",
        "audio_station_next",
        "audio_station_previous",
        "audio_track_0",
        "audio_station_0",
        "mastervolume_slider",
        "effectvolume_slider_landslider_TrackButton",
        "musicvolume_slider_landslider_SliderButton",
    ] {
        assert!(wired(name), "implemented audio handler missing in control registry: {name}");
        assert!(!notice(name), "implemented audio handler is still notice-only: {name}");
    }
}
