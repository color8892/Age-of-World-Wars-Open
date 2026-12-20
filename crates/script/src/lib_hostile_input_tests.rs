use super::*;

/// Deterministic generator (splitmix64), the same family the save fuzzing uses.
fn next(rng: &mut u64) -> u64 {
    *rng = rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *rng;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[test]
fn deep_nesting_does_not_overflow_the_stack() {
    for text in ["{".repeat(200_000), "a={".repeat(200_000), "a=rgb{".repeat(200_000), "!".repeat(1_000_000)] {
        let (_, warnings) = parse(&text);
        let _ = warnings.len();
    }
    let nested = format!("{}x=1{}", "a={".repeat(300), "}".repeat(300));
    let (root, warnings) = parse(&nested);
    assert!(warnings.iter().any(|w| w.msg.contains("too deeply")));
    assert!(root.get_block("a").is_some());
}

const CORPUS: &[&str] = &[
    "state = { id = 64 name = \"STATE_64\" history = { owner = GER 1939.1.1 = { buildings = { arms_factory = 10 } } } provinces = { 375 478 3367 } color = rgb { 1 2 3 } }",
    "limit = { date > 1936.1.1 num_of_factories >= 10 tag != GER NOT = { tag == FRA } } @c = 0.5 x = @c",
    "# only a comment\n\u{feff}k = \"unterminated \\\" string",
    "a = } b = { c = = d = < e = ! f ! = g !!= h",
    "\"quoted key\" = { \"v\" \"w\" } hsv360 { 1 2 } hex = hex { aabbcc }",
    "caf\u{e9} = \u{65e5}\u{672c} = { \u{1f600} = \u{1f600} }",
];

fn mutate(seed: &str, rng: &mut u64) -> Vec<u8> {
    let mut bytes = seed.as_bytes().to_vec();
    for _ in 0..1 + next(rng) % 6 {
        let len = bytes.len().max(1) as u64;
        let at = (next(rng) % len) as usize;
        match next(rng) % 6 {
            0 if !bytes.is_empty() => bytes[at] ^= 1 << (next(rng) % 8),
            1 => bytes.truncate(at),
            2 if !bytes.is_empty() => bytes[at] = b"{}=<>!#\"\\ \n@\xff\xc3"[(next(rng) % 13) as usize],
            3 => drop(bytes.splice(at..at, std::iter::repeat_n(b"{}\"=!"[(next(rng) % 5) as usize], 1 + (next(rng) % 40) as usize))),
            4 if !bytes.is_empty() => {
                let end = (at + (next(rng) % 24) as usize).min(bytes.len());
                let piece = bytes[at..end].to_vec();
                drop(bytes.splice(at..at, piece));
            }
            _ => bytes.insert(at, next(rng) as u8),
        };
    }
    bytes
}

fn walk(block: &Block, count: &mut usize) {
    for item in &block.items {
        *count += 1;
        let _ = (item.value.as_f64(), item.value.as_i64());
        if let Some(b) = item.value.as_block() {
            walk(b, count);
        }
    }
}

/// Damaged script text must come back as warnings and a tree, never a panic.
/// AOWW_FUZZ_ROUNDS raises the budget for a longer local hunt.
#[test]
fn mutated_script_text_never_panics() {
    let rounds: u32 = std::env::var("AOWW_FUZZ_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    let mut rng = 0x5C21_0001_u64;
    let constants = std::collections::HashMap::from([("@c", 0.5)]);
    for round in 0..rounds {
        let seed = CORPUS[round as usize % CORPUS.len()];
        let bytes = mutate(seed, &mut rng);
        // Both decodings the file reader can produce: UTF-8, or Latin-1 per byte.
        let texts = [String::from_utf8_lossy(&bytes).into_owned(), bytes.iter().map(|&b| b as char).collect()];
        for text in &texts {
            let (root, warnings) = parse(text);
            let (again, again_warnings) = parse(text);
            assert_eq!(warnings.len(), again_warnings.len(), "round {round}: parsing is not deterministic");
            let mut count = 0;
            walk(&root, &mut count);
            let mut count_again = 0;
            walk(&again, &mut count_again);
            assert_eq!(count, count_again);
            let owned = Script::from_block(&root, &constants);
            let _ = (owned.get("state"), owned.get_str("x"), owned.values().count());
            for w in &warnings {
                assert!(w.line >= 1, "round {round}: line numbers start at 1");
            }
        }
    }
}

#[test]
fn read_text_accepts_bom_and_non_utf8_files() {
    let dir = std::env::temp_dir().join(format!("aoww_script_read_text_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("t.txt");
    std::fs::write(&path, b"\xEF\xBB\xBFa = 1").unwrap();
    assert_eq!(read_text(&path).unwrap(), "a = 1");
    std::fs::write(&path, b"a = \xE9\xff").unwrap();
    assert_eq!(read_text(&path).unwrap(), "a = \u{e9}\u{ff}");
    std::fs::write(&path, b"").unwrap();
    assert_eq!(read_text(&path).unwrap(), "");
    assert!(read_text(&dir.join("missing.txt")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
