//! Shared art mode selection for CLI arguments and GUI resolution.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArtMode {
    Original,
    Pack,
    Placeholder,
}
impl ArtMode {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "original" => Ok(Self::Original),
            "pack" => Ok(Self::Pack),
            "placeholder" => Ok(Self::Placeholder),
            _ => Err(format!("unknown art mode {value}")),
        }
    }
}
