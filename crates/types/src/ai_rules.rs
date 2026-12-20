//! Per-country switches used by deterministic, paired AI evaluations.

pub const ATTACK: u8 = 1;
pub const PRODUCTION: u8 = 2;
pub const NAVAL: u8 = 4;
pub const BUILD: u8 = 8;
pub const ALL: u8 = ATTACK | PRODUCTION | NAVAL | BUILD;

/// A rule name as given on the command line.
pub fn parse(name: &str) -> Option<u8> {
    match name {
        "attack" => Some(ATTACK),
        "production" => Some(PRODUCTION),
        "naval" => Some(NAVAL),
        "build" => Some(BUILD),
        "all" => Some(ALL),
        _ => None,
    }
}
