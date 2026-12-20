//! Parser for Paradox (Clausewitz) script text: `key = value`, `key = { ... }`,
//! bare list items, comparison operators, quoted strings, `rgb { }` tagged blocks.
//!
//! The AST borrows from the source text, so parsing does not allocate strings.
//! The parser is lenient like the game itself: stray `}` and unclosed blocks
//! produce warnings instead of hard errors.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    None,
    Eq,
    EqEq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

#[derive(Debug, Clone)]
pub enum Value<'a> {
    Scalar(&'a str),
    Quoted(&'a str),
    Block(Block<'a>),
    /// `rgb { 1 2 3 }`, `hsv { ... }`
    Tagged(&'a str, Block<'a>),
}

#[derive(Debug, Clone)]
pub struct Item<'a> {
    pub key: Option<&'a str>,
    pub op: Op,
    pub value: Value<'a>,
}

#[derive(Debug, Clone, Default)]
pub struct Block<'a> {
    pub items: Vec<Item<'a>>,
}

#[derive(Debug, Clone)]
pub struct Warning {
    pub line: u32,
    pub msg: &'static str,
}

impl<'a> Value<'a> {
    pub fn as_str(&self) -> Option<&'a str> {
        match *self {
            Value::Scalar(s) | Value::Quoted(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_block(&self) -> Option<&Block<'a>> {
        match self {
            Value::Block(b) | Value::Tagged(_, b) => Some(b),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        self.as_str()?.parse().ok()
    }
    pub fn as_i64(&self) -> Option<i64> {
        let s = self.as_str()?;
        s.parse::<i64>().ok().or_else(|| s.parse::<f64>().ok().map(f64_to_i64))
    }
}

fn f64_to_i64(f: f64) -> i64 {
    if f.is_nan() {
        return 0;
    }
    let bits = f.to_bits();
    let sign = (bits >> 63) != 0;
    let exp = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0) - 1023;
    if exp < 0 {
        return 0;
    }
    if exp >= 63 {
        return if sign { i64::MIN } else { i64::MAX };
    }
    let mantissa = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    let mag = if exp >= 52 { mantissa << (exp - 52) } else { mantissa >> (52 - exp) };
    let signed = i64::try_from(mag).unwrap_or(i64::MAX);
    if sign { -signed } else { signed }
}

impl<'a> Block<'a> {
    pub fn get(&self, key: &str) -> Option<&Value<'a>> {
        self.items.iter().find(|i| i.key == Some(key)).map(|i| &i.value)
    }
    pub fn get_all<'s>(&'s self, key: &'s str) -> impl Iterator<Item = &'s Value<'a>> + 's {
        self.items.iter().filter(move |i| i.key == Some(key)).map(|i| &i.value)
    }
    pub fn get_block(&self, key: &str) -> Option<&Block<'a>> {
        self.get(key)?.as_block()
    }
    pub fn get_str(&self, key: &str) -> Option<&'a str> {
        self.get(key)?.as_str()
    }
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key)?.as_i64()
    }
    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64()
    }
    /// Bare values without a key, e.g. the numbers in `provinces = { 1 2 3 }`.
    pub fn values(&self) -> impl Iterator<Item = &Value<'a>> {
        self.items.iter().filter(|i| i.key.is_none()).map(|i| &i.value)
    }
}

/// A script block that owns its text, for scripts kept after the file is
/// gone (focus triggers and rewards). `@constants` are substituted.
#[derive(Debug, Clone, Default)]
pub struct Script {
    pub items: Vec<ScriptItem>,
}

#[derive(Debug, Clone)]
pub struct ScriptItem {
    pub key: Option<String>,
    pub op: Op,
    pub value: ScriptValue,
}

#[derive(Debug, Clone)]
pub enum ScriptValue {
    Scalar(String),
    /// An unquoted source token copied without constant substitution.
    OriginalScalar(String),
    Block(Script),
}

impl ScriptValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => Some(s),
            _ => None,
        }
    }
    pub fn original_scalar(&self) -> Option<&str> {
        match self {
            ScriptValue::OriginalScalar(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_block(&self) -> Option<&Script> {
        match self {
            ScriptValue::Block(b) => Some(b),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        self.as_str()?.parse().ok()
    }
}

impl Script {
    pub fn from_block(b: &Block, consts: &std::collections::HashMap<&str, f64>) -> Script {
        Script {
            items: b
                .items
                .iter()
                .map(|i| ScriptItem {
                    key: i.key.map(str::to_owned),
                    op: i.op,
                    value: match &i.value {
                        Value::Scalar(s) => consts
                            .get(s)
                            .map_or_else(|| ScriptValue::OriginalScalar((*s).to_owned()), |v| ScriptValue::Scalar(v.to_string())),
                        Value::Quoted(s) => ScriptValue::Scalar(consts.get(s).map_or_else(|| (*s).to_owned(), |v| v.to_string())),
                        Value::Block(b) | Value::Tagged(_, b) => ScriptValue::Block(Script::from_block(b, consts)),
                    },
                })
                .collect(),
        }
    }
    pub fn get(&self, key: &str) -> Option<&ScriptValue> {
        self.items.iter().find(|i| i.key.as_deref() == Some(key)).map(|i| &i.value)
    }
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key)?.as_str()
    }
    pub fn values(&self) -> impl Iterator<Item = &ScriptValue> {
        self.items.iter().filter(|i| i.key.is_none()).map(|i| &i.value)
    }
}

#[derive(Debug, Clone, Copy)]
enum Tok<'a> {
    Open,
    Close,
    Op(Op),
    Word(&'a str),
    Str(&'a str),
    Eof,
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
    line: u32,
    peeked: Option<Tok<'a>>,
}

fn is_word_byte(b: u8) -> bool {
    !(b.is_ascii_whitespace() || matches!(b, b'{' | b'}' | b'=' | b'<' | b'>' | b'!' | b'#' | b'"'))
}

impl<'a> Lexer<'a> {
    fn lex(&mut self) -> Tok<'a> {
        let bytes = self.src.as_bytes();
        loop {
            while let Some(&byte) = bytes.get(self.pos).filter(|b| b.is_ascii_whitespace()) {
                if byte == b'\n' {
                    self.line += 1;
                }
                self.pos += 1;
            }
            if bytes.get(self.pos) == Some(&b'#') {
                while bytes.get(self.pos).is_some_and(|&b| b != b'\n') {
                    self.pos += 1;
                }
                continue;
            }
            break;
        }
        let Some(&b) = bytes.get(self.pos) else {
            return Tok::Eof;
        };
        let next = bytes.get(self.pos + 1).copied();
        self.pos += 1;
        match b {
            b'{' => Tok::Open,
            b'}' => Tok::Close,
            b'=' if next == Some(b'=') => {
                self.pos += 1;
                Tok::Op(Op::EqEq)
            }
            b'=' => Tok::Op(Op::Eq),
            b'<' if next == Some(b'=') => {
                self.pos += 1;
                Tok::Op(Op::Le)
            }
            b'<' => Tok::Op(Op::Lt),
            b'>' if next == Some(b'=') => {
                self.pos += 1;
                Tok::Op(Op::Ge)
            }
            b'>' => Tok::Op(Op::Gt),
            b'!' if next == Some(b'=') => {
                self.pos += 1;
                Tok::Op(Op::Ne)
            }
            // A lone `!` is ignored. Looping (not recursing) keeps a file made of
            // millions of them from overflowing the stack.
            b'!' => {
                self.pos -= 1;
                while bytes.get(self.pos) == Some(&b'!') && bytes.get(self.pos + 1) != Some(&b'=') {
                    self.pos += 1;
                }
                self.lex()
            }
            b'"' => {
                let start = self.pos;
                while let Some(&byte) = bytes.get(self.pos).filter(|&&b| b != b'"') {
                    match byte {
                        b'\\' => self.pos += 1,
                        b'\n' => self.line += 1,
                        _ => {}
                    }
                    self.pos += 1;
                }
                let end = self.pos.min(bytes.len());
                self.pos = (self.pos + 1).min(bytes.len());
                Tok::Str(&self.src[start..end])
            }
            _ => {
                let start = self.pos - 1;
                while bytes.get(self.pos).is_some_and(|&b| is_word_byte(b)) {
                    self.pos += 1;
                }
                Tok::Word(&self.src[start..self.pos])
            }
        }
    }

    fn next(&mut self) -> Tok<'a> {
        self.peeked.take().unwrap_or_else(|| self.lex())
    }

    fn peek(&mut self) -> Tok<'a> {
        if let Some(tok) = self.peeked {
            tok
        } else {
            let tok = self.lex();
            self.peeked = Some(tok);
            tok
        }
    }
}

/// Nesting deeper than this is skipped with a warning. Real scripts stay far below it;
/// the limit keeps recursive parsing, conversion and drop within the thread's stack.
const MAX_DEPTH: u32 = 256;

struct Parser<'a> {
    lx: Lexer<'a>,
    warnings: Vec<Warning>,
    depth: u32,
}

fn is_color_tag(w: &str) -> bool {
    matches!(w.to_ascii_lowercase().as_str(), "rgb" | "hsv" | "hsv360" | "hex")
}

impl<'a> Parser<'a> {
    fn warn(&mut self, msg: &'static str) {
        self.warnings.push(Warning { line: self.lx.line, msg });
    }

    /// Parses the block after an already consumed `{`, bounded by `MAX_DEPTH`.
    fn nested_block(&mut self) -> Block<'a> {
        if self.depth >= MAX_DEPTH {
            self.warn("block nested too deeply, skipped");
            let mut open = 1_u32;
            while open > 0 {
                match self.lx.next() {
                    Tok::Open => open += 1,
                    Tok::Close => open -= 1,
                    Tok::Eof => break,
                    _ => {}
                }
            }
            return Block::default();
        }
        self.depth += 1;
        let b = self.block(true);
        self.depth -= 1;
        b
    }

    fn block(&mut self, nested: bool) -> Block<'a> {
        let mut items = Vec::new();
        loop {
            match self.lx.next() {
                Tok::Eof => {
                    if nested {
                        self.warn("unclosed block at end of file");
                    }
                    break;
                }
                Tok::Close => {
                    if nested {
                        break;
                    }
                    self.warn("stray '}'");
                }
                Tok::Open => {
                    let b = self.nested_block();
                    items.push(Item { key: None, op: Op::None, value: Value::Block(b) });
                }
                Tok::Op(_) => self.warn("operator without key"),
                tok @ (Tok::Word(_) | Tok::Str(_)) => {
                    let text = match tok {
                        Tok::Word(w) | Tok::Str(w) => w,
                        _ => unreachable!(),
                    };
                    if let Tok::Op(op) = self.lx.peek() {
                        self.lx.next();
                        let value = self.value();
                        items.push(Item { key: Some(text), op, value });
                    } else {
                        let value = match tok {
                            Tok::Str(s) => Value::Quoted(s),
                            _ => Value::Scalar(text),
                        };
                        items.push(Item { key: None, op: Op::None, value });
                    }
                }
            }
        }
        Block { items }
    }

    fn value(&mut self) -> Value<'a> {
        match self.lx.peek() {
            Tok::Open => {
                self.lx.next();
                Value::Block(self.nested_block())
            }
            Tok::Word(w) => {
                self.lx.next();
                if is_color_tag(w) && matches!(self.lx.peek(), Tok::Open) {
                    self.lx.next();
                    Value::Tagged(w, self.nested_block())
                } else {
                    Value::Scalar(w)
                }
            }
            Tok::Str(s) => {
                self.lx.next();
                Value::Quoted(s)
            }
            // Leave `}` / EOF for the enclosing block to consume.
            Tok::Close | Tok::Eof | Tok::Op(_) => {
                self.warn("missing value after operator");
                Value::Scalar("")
            }
        }
    }
}

pub fn parse(src: &str) -> (Block<'_>, Vec<Warning>) {
    let mut p = Parser { lx: Lexer { src, pos: 0, line: 1, peeked: None }, warnings: Vec::new(), depth: 0 };
    let b = p.block(false);
    (b, p.warnings)
}

/// Reads a script file, stripping a UTF-8 BOM. Files that are not valid UTF-8
/// (older content saved as Windows-1252) are decoded byte-by-byte as Latin-1.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    let bytes = std::fs::read(path)?;
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    Ok(match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    })
}

/// The game install for real-data tests in modules that the standalone
/// `scripts/*_harness.rs` builds also include (they have no `testkit`). Same
/// rule as `testkit::game_dir`: `AOWW_DATA_DIR` (default `game-data`); without an
/// install the test returns early, unless `real-data-tests` or
/// `AOWW_REQUIRE_DATA` requires the install.
#[cfg(test)]
pub fn test_game_dir() -> Option<std::path::PathBuf> {
    let dir = std::path::PathBuf::from(std::env::var_os("AOWW_DATA_DIR").unwrap_or_else(|| "game-data".into()));
    if dir.join("map/definition.csv").exists() {
        return Some(dir);
    }
    eprintln!("skipped: no game data at {} (set AOWW_DATA_DIR)", dir.display());
    if cfg!(feature = "real-data-tests") || std::env::var_os("AOWW_REQUIRE_DATA").is_some() {
        panic!("real-data-tests or AOWW_REQUIRE_DATA requires an install, missing at {}", dir.display());
    }
    None
}

#[cfg(test)]
#[path = "lib_unit_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "lib_hostile_input_tests.rs"]
mod hostile_input_tests;
