//! Deterministic mutation fuzzing of the map file readers (`definition.csv`, `provinces.bmp`,
//! `rivers.bmp`, `adjacencies.csv`, railways, supply nodes, building placements).
//!
//! These files come from outside the program. Damaged copies must give an `Err`, an empty or
//! partial result, never a panic, a stack overflow or an out-of-memory abort.
//! `AOWW_FUZZ_ROUNDS` raises the budget for a longer local hunt.

use super::bmp_layout;
use aoww_core::map::test_runtime::air_base_placements;
use aoww_core::map::test_runtime::building_placements;
use aoww_core::map::test_runtime::load_adjacency_rules;
use aoww_core::map::test_runtime::load_bmp_ids;
use aoww_core::map::test_runtime::load_definitions;
use aoww_core::map::test_runtime::load_railways;
use aoww_core::map::test_runtime::load_river_edges;
use aoww_core::map::test_runtime::load_supply_nodes;
use aoww_types::rng::splitmix64_next;
use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

fn rounds() -> u32 {
    std::env::var("AOWW_FUZZ_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1000)
}

fn mutate(seed: &[u8], rng: &mut u64) -> Vec<u8> {
    let mut out = seed.to_vec();
    let at = |rng: &mut u64, n: usize| (splitmix64_next(rng) % n.max(1) as u64) as usize;
    for _ in 0..1 + splitmix64_next(rng) % 4 {
        match splitmix64_next(rng) % 6 {
            0 if !out.is_empty() => {
                let i = at(rng, out.len());
                out[i] ^= 1 << (splitmix64_next(rng) % 8);
            }
            1 => out.truncate(at(rng, out.len())),
            2 if out.len() > 4 => {
                // A hostile 32-bit field (size, offset, id, count).
                let i = at(rng, out.len() - 4);
                let value = [u32::MAX, i32::MAX as u32, 0x8000_0000, 0, 65_535, 65_536][at(rng, 6)];
                out[i..i + 4].copy_from_slice(&value.to_le_bytes());
            }
            3 => {
                let (i, n) = (at(rng, out.len()), 1 + at(rng, 12));
                drop(out.splice(i..i, std::iter::repeat_n(b";\n-9 "[at(rng, 5)], n)));
            }
            4 => {
                let (i, n) = (at(rng, out.len()), 1 + at(rng, 8));
                for b in out.iter_mut().skip(i).take(n) {
                    *b = splitmix64_next(rng) as u8;
                }
            }
            _ => {
                let i = at(rng, out.len());
                out.insert(i, splitmix64_next(rng) as u8);
            }
        }
    }
    out
}

/// Feeds mutated seeds to `body`; collects the inputs that made it panic.
fn hunt(name: &str, seeds: &[Vec<u8>], body: impl Fn(&[u8])) {
    let mut rng = 0x3A90_0001_u64 ^ name.len() as u64;
    let mut failures: Vec<Vec<u8>> = Vec::new();
    for round in 0..rounds() {
        let bytes = mutate(&seeds[round as usize % seeds.len()], &mut rng);
        if catch_unwind(AssertUnwindSafe(|| body(&bytes))).is_err() && failures.len() < 3 {
            failures.push(bytes);
        }
    }
    for seed in seeds {
        body(seed);
    }
    assert!(
        failures.is_empty(),
        "{name} panicked on damaged input, e.g. {:?}",
        failures.iter().map(|f| String::from_utf8_lossy(f)).collect::<Vec<_>>()
    );
}

/// A scratch folder that is removed when the test is done with it.
struct Scratch {
    dir: std::path::PathBuf,
    input: std::path::PathBuf,
}

impl std::ops::Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.input
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn scratch(name: &str, bytes: &[u8]) -> Scratch {
    let dir = std::env::temp_dir().join(format!("aoww_map_hostile_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("input");
    std::fs::write(&path, bytes).unwrap();
    Scratch { dir, input: path }
}

fn bmp(bits: u16, width: i32, height: i32, pixels: &[u8]) -> Vec<u8> {
    let mut f = vec![0u8; 54];
    f[0..2].copy_from_slice(b"BM");
    f[10..14].copy_from_slice(&54_i32.to_le_bytes());
    f[18..22].copy_from_slice(&width.to_le_bytes());
    f[22..26].copy_from_slice(&height.to_le_bytes());
    f[28..30].copy_from_slice(&bits.to_le_bytes());
    f.extend_from_slice(pixels);
    f
}

#[test]
fn definition_csv_with_a_huge_province_id_is_refused_not_allocated() {
    for id in ["70000", "4294967296", "18446744073709551615", "99999999999999"] {
        let path = scratch("hugeid", format!("{id};1;2;3;land;false;plains;1\n").as_bytes());
        assert!(load_definitions(&path).is_err(), "id {id}");
    }
}

#[test]
fn damaged_definition_csv_never_panics() {
    let seed =
        b"0;0;0;0;land;false;unknown;0\n1;255;0;0;land;false;plains;1\n2;0;255;0;sea;true;ocean;0\n3;0;0;255;lake;false;lakes;0\n".to_vec();
    hunt("definition", &[seed], |bytes| {
        let path = scratch("definition", bytes);
        let _ = load_definitions(&path);
    });
}

#[test]
fn damaged_bmp_files_never_panic() {
    let colors = HashMap::from([(0x00FF_0000_u32, 1_u16), (0x0000_FF00, 2)]);
    // 24-bit provinces: 3 x 2 pixels, rows padded to 12 bytes.
    let provinces = bmp(24, 3, 2, &[0, 0, 255, 0, 255, 0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 0, 255, 0, 255, 0, 0, 0, 0]);
    // 8-bit rivers, same size, rows padded to 4 bytes.
    let rivers = bmp(8, 3, 2, &[0, 255, 3, 0, 255, 254, 5, 0]);
    let pixels = vec![1_u16, 2, 1, 2, 1, 2];
    hunt("provinces.bmp", std::slice::from_ref(&provinces), |bytes| {
        let _ = load_bmp_ids(&scratch("provinces", bytes), &colors);
    });
    hunt("rivers.bmp", &[rivers, provinces.clone()], |bytes| {
        let _ = load_river_edges(&scratch("rivers", bytes), 3, 2, &pixels);
    });
    // bmp_layout is public and takes any byte slice that has the 54-byte header.
    hunt("bmp_layout", std::slice::from_ref(&provinces), |bytes| {
        if bytes.len() >= 54 {
            let _ = bmp_layout(bytes, 3);
            let _ = bmp_layout(bytes, 1);
        }
    });
}

#[test]
fn damaged_table_files_never_panic() {
    let adjacency = b"From;To;Type;Through;start_x;start_y;stop_x;stop_y;adjacency_rule_name;Comment\n1;2;sea;3;0;0;0;0;;x\n4;5;impassable;-1;0;0;0;0;;y\n".to_vec();
    hunt("adjacencies", &[adjacency], |bytes| {
        let _ = load_adjacency_rules(&scratch("adjacency", bytes));
    });
    let rail = b"1 3 10 11 12\n2 2 12 13\n5 1000 1 2 3\n3 4294967295 1 2\n".to_vec();
    hunt("railways", &[rail], |bytes| {
        let _ = load_railways(&scratch("railways", bytes), 20);
    });
    let supply = b"1 10\n2 12\n9 4294967295\n".to_vec();
    hunt("supply_nodes", &[supply], |bytes| {
        let _ = load_supply_nodes(&scratch("supply", bytes), 20);
    });
    let placements = b"2;rocket_site_spawn;1.75;10;4.20;0;0\n2;air_base;2.20;10;1.50;0;0\n".to_vec();
    let pixels: Vec<u16> = (0..60).map(|i| (i % 7) as u16).collect();
    hunt("placements", &[placements], |bytes| {
        let text = String::from_utf8_lossy(bytes);
        let _ = building_placements(&text, 10, 6, &pixels, "rocket_site_spawn");
        let _ = air_base_placements(&text, 10, 6, &pixels);
    });
}
