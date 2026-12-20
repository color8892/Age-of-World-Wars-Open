use super::*;

#[test]
fn search_identity_rejects_invalid_target_on_write_and_read() {
    let mut writer = Bin::writer();
    SearchIdentity::default().state(&mut writer);
    assert!(writer.written().is_err());
    let mut valid = SearchIdentity { target: SearchTarget::SurfaceFleet(7), ..Default::default() };
    let mut writer = Bin::writer();
    valid.state(&mut writer);
    let template = writer.written().unwrap();
    for tag in [0, 5] {
        let mut bytes = template.clone();
        bytes[0] = tag;
        bytes[1..9].fill(0);
        let mut reader = Bin::reader(bytes);
        SearchIdentity::default().state(&mut reader);
        assert!(reader.done().unwrap_err().to_string().contains("invalid naval search target"));
    }
}
