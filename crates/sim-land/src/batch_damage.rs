//! Batch-local damage remainders. A transfer, deletion or arrival can shift
//! roster slots at a deadline, so the stable id is always authoritative.
use aoww_world::types::Division;
use std::collections::BTreeMap;

type Damage = (i32, i32);

#[derive(Default)]
pub struct BatchDamageCarry {
    entries: Vec<(usize, u32, Damage)>,
}

impl BatchDamageCarry {
    pub fn capture(&mut self, divisions: &[Division], carry: &[Damage]) {
        self.entries.clear();
        for (i, &row) in carry.iter().enumerate() {
            if row != (0, 0)
                && let Some(d) = divisions.get(i)
            {
                self.entries.push((i, d.id, row));
            }
        }
    }

    pub fn by_id(&self) -> BTreeMap<u32, Damage> {
        self.entries.iter().map(|&(_, k, row)| (k, row)).collect()
    }

    pub fn restore(&self, divisions: &[Division], out: &mut Vec<Damage>) {
        self.restore_ids(divisions.len(), |i| divisions.get(i).map(|d| d.id), out);
    }

    fn restore_ids(&self, len: usize, id: impl Fn(usize) -> Option<u32>, out: &mut Vec<Damage>) {
        out.clear();
        out.resize(len, (0, 0));
        for &(i, expected, damage) in &self.entries {
            if id(i) == Some(expected)
                && let Some(slot) = out.get_mut(i)
            {
                *slot = damage;
            } else {
                // A roster mutation must also overwrite the prefix restored
                // above. Disappeared units cannot donate credit to newcomers.
                let by_id = self.by_id();
                for (i, slot) in out.iter_mut().enumerate() {
                    *slot = id(i).and_then(|k| by_id.get(&k)).copied().unwrap_or_default();
                }
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BatchDamageCarry;
    #[test]
    fn sparse_damage_follows_identity_even_when_only_the_last_slot_moves() {
        let cache = BatchDamageCarry { entries: vec![(0, 9, (1, 2)), (2, 4, (3, 4)), (3, 7, (0, 3))] };
        let mut out = vec![(99, 99); 10];
        for (ids, expected) in [
            (vec![9, 8, 4, 7], vec![(1, 2), (0, 0), (3, 4), (0, 3)]),
            (vec![9, 8, 4, 5, 7], vec![(1, 2), (0, 0), (3, 4), (0, 0), (0, 3)]),
            (vec![7, 4, 9], vec![(0, 3), (3, 4), (1, 2)]),
            (vec![9, 8], vec![(1, 2), (0, 0)]),
            (vec![], vec![]),
        ] {
            cache.restore_ids(ids.len(), |i| ids.get(i).copied(), &mut out);
            assert_eq!(out, expected);
        }
    }
}
