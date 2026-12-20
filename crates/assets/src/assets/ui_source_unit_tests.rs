use super::*;

#[test]
fn parse_names_and_roots() {
    assert_eq!(UiSource::default(), UiSource::Original);
    assert_eq!(UiSource::parse("original"), Ok(UiSource::Original));
    assert_eq!(UiSource::parse("own"), Ok(UiSource::Own));
    assert!(UiSource::parse("pack").unwrap_err().contains("unknown ui source"));
    let (game, ui) = (Path::new("game"), Path::new("ui"));
    assert_eq!(layout_root(UiSource::Original, game, ui), game);
    assert_eq!(layout_root(UiSource::Own, game, ui), ui);
    // No test selects a source, so the default is the original layout.
    assert_eq!(active_root(game), (game.to_owned(), false));
}
