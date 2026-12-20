use super::*;

/// These ordinals are part of the current save/array layout, not display order.
#[test]
fn persisted_weather_tags_and_resource_slots_keep_their_schema() {
    for (tag, weather) in [
        WeatherCondition::Clear,
        WeatherCondition::Mud,
        WeatherCondition::DeepSnow,
        WeatherCondition::DesertHeat,
        WeatherCondition::MonsoonRain,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(weather as u8, tag as u8);
        assert_eq!(WeatherCondition::from_u8(tag as u8), weather);
        assert_eq!(WeatherCondition::from_id(weather.id()), Some(weather));
    }
    assert_eq!([res::OIL, res::ALUMINIUM, res::RUBBER, res::TUNGSTEN, res::STEEL, res::CHROMIUM, res::COAL], [0, 1, 2, 3, 4, 5, 6]);
    assert_eq!(res::N, 7);
    assert_eq!(NONE, u16::MAX);
}
