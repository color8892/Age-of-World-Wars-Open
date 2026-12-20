use aoww_save::{Bin, Saveable};
use aoww_types::{CountryId, NONE};

/// Process-wide source of generation numbers. Each value is handed out once, so
/// two diverging copies of a value can never end up with the same generation.
pub fn next_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Which countries are at war with which. Changes during the game (declarations,
/// capitulations), so it lives in the `World`, not in `Static`.
#[derive(Clone, Default)]
pub struct Wars {
    n: usize,
    war: Vec<bool>,
    count: Vec<u16>,
    /// Complete observations that an isolated typed direct declaration had
    /// no reciprocal goal. Stored as (defender, attacker), in lexicographic order.
    isolated_defenders: Vec<(u16, u16)>,
    /// Runtime only, never saved: changes whenever the war matrix changes. Equal
    /// generations mean an identical matrix, so caches can compare one number.
    generation: u64,
}

impl Wars {
    pub fn new(n: usize) -> Wars {
        Wars { n, war: vec![false; n * n], count: vec![0; n], isolated_defenders: Vec::new(), generation: next_generation() }
    }

    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// See the `generation` field. Isolated-defender observations do not change it.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn at_war(&self, a: u16, b: u16) -> bool {
        a != NONE && b != NONE && self.war.get(a as usize * self.n + b as usize).copied().unwrap_or(false)
    }

    /// Whether the table describes `n` countries. `n` comes from the save file,
    /// so a damaged one must be rejected before `at_war` indexes with it.
    pub fn fits(&self, n: usize) -> bool {
        self.n == n && self.war.len() == n * n && self.count.len() == n
    }

    /// Record an observed isolated direct war whose defender did not initiate
    /// the goal. A duplicate is an idempotent successful observation.
    pub fn record_isolated_defender(&mut self, defender: CountryId, attacker: CountryId) -> bool {
        if defender == CountryId::NONE
            || attacker == CountryId::NONE
            || defender == attacker
            || defender.index() >= self.n
            || attacker.index() >= self.n
            || !self.at_war(defender.raw(), attacker.raw())
            || !self.at_war(attacker.raw(), defender.raw())
            || self.count(defender.raw()) != 1
            || self.count(attacker.raw()) != 1
        {
            return false;
        }
        let observation = (defender.raw(), attacker.raw());
        match self.isolated_defenders.binary_search(&observation) {
            Ok(_) => true,
            Err(index) => {
                self.isolated_defenders.insert(index, observation);
                true
            }
        }
    }

    pub fn knows_isolated_defender(&self, defender: CountryId, attacker: CountryId) -> bool {
        self.isolated_defenders.binary_search(&(defender.raw(), attacker.raw())).is_ok()
    }

    /// Remove both directed observations for one unordered pair.
    pub fn clear_isolated_defender_pair(&mut self, a: u16, b: u16) {
        self.isolated_defenders.retain(|&(defender, attacker)| !((defender == a && attacker == b) || (defender == b && attacker == a)));
    }

    /// Clear observations when a fixture directly replaces its war matrix.
    pub fn forget_isolated_defenders(&mut self) {
        self.isolated_defenders.clear();
    }

    pub fn isolated_defenders(&self) -> &[(u16, u16)] {
        &self.isolated_defenders
    }

    fn clear_isolated_defender_touching(&mut self, country: CountryId) {
        self.isolated_defenders.retain(|&(defender, attacker)| defender != country.raw() && attacker != country.raw());
    }

    fn isolated_defenders_valid(&self) -> bool {
        self.n <= NONE as usize
            && self.n.checked_mul(self.n) == Some(self.war.len())
            && self.count.len() == self.n
            && self.isolated_defenders.windows(2).all(|w| matches!(w, [a, b] if a < b))
            && self.isolated_defenders.iter().all(|&(defender, attacker)| {
                defender != NONE
                    && attacker != NONE
                    && defender != attacker
                    && (defender as usize) < self.n
                    && (attacker as usize) < self.n
                    && self.count(defender) == 1
                    && self.count(attacker) == 1
                    && self.at_war(defender, attacker)
                    && self.at_war(attacker, defender)
                    // Cached counts in an untrusted save are not evidence of
                    // isolation. Check both rows and columns, including self.
                    && (0..aoww_types::cast::to_u16(self.n)).all(|c| {
                        self.war.get(defender as usize * self.n + c as usize).copied() == Some(c == attacker)
                            && self.war.get(c as usize * self.n + defender as usize).copied() == Some(c == attacker)
                            && self.war.get(attacker as usize * self.n + c as usize).copied() == Some(c == defender)
                            && self.war.get(c as usize * self.n + attacker as usize).copied() == Some(c == defender)
                    })
            })
    }

    /// Whether `c` is at war with anyone.
    pub fn any(&self, c: u16) -> bool {
        self.count.get(c as usize).copied().unwrap_or(0) > 0
    }

    pub fn count(&self, c: u16) -> u16 {
        self.count.get(c as usize).copied().unwrap_or(0)
    }

    pub fn declare(&mut self, a: u16, b: u16) {
        if a != b && a != NONE && b != NONE && (a as usize) < self.n && (b as usize) < self.n && !self.at_war(a, b) {
            self.clear_isolated_defender_touching(CountryId(a));
            self.clear_isolated_defender_touching(CountryId(b));
            if let Some(cell) = self.war.get_mut(a as usize * self.n + b as usize) {
                *cell = true;
            }
            if let Some(cell) = self.war.get_mut(b as usize * self.n + a as usize) {
                *cell = true;
            }
            if let Some(cnt) = self.count.get_mut(a as usize) {
                *cnt += 1;
            }
            if let Some(cnt) = self.count.get_mut(b as usize) {
                *cnt += 1;
            }
            self.generation = next_generation();
        }
    }

    pub fn end(&mut self, a: u16, b: u16) {
        if a != NONE && b != NONE && (a as usize) < self.n && (b as usize) < self.n && self.at_war(a, b) {
            self.clear_isolated_defender_touching(CountryId(a));
            self.clear_isolated_defender_touching(CountryId(b));
            if let Some(cell) = self.war.get_mut(a as usize * self.n + b as usize) {
                *cell = false;
            }
            if let Some(cell) = self.war.get_mut(b as usize * self.n + a as usize) {
                *cell = false;
            }
            if let Some(cnt) = self.count.get_mut(a as usize) {
                *cnt -= 1;
            }
            if let Some(cnt) = self.count.get_mut(b as usize) {
                *cnt -= 1;
            }
            self.generation = next_generation();
        }
    }

    /// Ends every war `c` is in.
    pub fn end_all(&mut self, c: u16) {
        if c == NONE || c as usize >= self.n {
            return;
        }
        for other in 0..aoww_types::cast::to_u16(self.n) {
            if self.at_war(c, other) {
                self.clear_isolated_defender_touching(CountryId(c));
                self.clear_isolated_defender_touching(CountryId(other));
                if let Some(cell) = self.war.get_mut(c as usize * self.n + other as usize) {
                    *cell = false;
                }
                if let Some(cell) = self.war.get_mut(other as usize * self.n + c as usize) {
                    *cell = false;
                }
                if let Some(cnt) = self.count.get_mut(c as usize) {
                    *cnt -= 1;
                }
                if let Some(cnt) = self.count.get_mut(other as usize) {
                    *cnt -= 1;
                }
                self.generation = next_generation();
            }
        }
    }

    pub fn enemies(&self, c: u16) -> impl Iterator<Item = u16> + '_ {
        (0..aoww_types::cast::to_u16(self.n)).filter(move |&o| self.at_war(c, o))
    }
}

impl Saveable for Wars {
    fn state(&mut self, b: &mut Bin) {
        let mut staged = self.clone();
        let mut n = if b.writing() { aoww_types::cast::to_u32(staged.n) } else { 0 };
        b.num(&mut n);
        staged.n = n as usize;
        b.vec(&mut staged.war);
        b.vec(&mut staged.count);
        b.vec(&mut staged.isolated_defenders);
        if !b.is_err() && !staged.isolated_defenders.is_empty() {
            let table_shape = staged.n.checked_mul(staged.n) == Some(staged.war.len()) && staged.count.len() == staged.n;
            if !table_shape || !staged.isolated_defenders_valid() {
                b.fail("invalid isolated defender observations");
            }
        }
        if !b.is_err() && !b.writing() {
            // A loaded matrix is new content: it must not keep the old generation.
            staged.generation = next_generation();
            *self = staged;
        }
    }
}
