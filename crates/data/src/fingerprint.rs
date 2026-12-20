//! Shared source-content SHA-256 fingerprinting.

/// Hex SHA-256 of `data`, through the same streaming implementation as [`PortableSha256`].
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hash = PortableSha256::new();
    hash.update(data);
    hash.hex()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackFingerprint {
    pub name: String,
    pub enabled: bool,
    pub descriptor_digest: String,
    pub content_digest: String,
    pub affects_checksum: bool,
    pub affects_compatibility: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataFingerprint {
    pub schema: u32,
    pub simulation_digest: String,
    pub cosmetic_digest: String,
    pub configuration_digest: String,
    pub enabled_dlcs: Vec<String>,
    pub packs: Vec<PackFingerprint>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Compatibility {
    Exact,
    CosmeticOnly { changes: Vec<String> },
}

fn digest_valid(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

impl DataFingerprint {
    pub fn validate(&self) -> Result<(), String> {
        // Empty manifests identify deliberate synthetic fixtures, never an installed game.
        if self == &Self::default() {
            return Ok(());
        }
        if self.schema != 1 {
            return Err(format!("unsupported data fingerprint schema {}", self.schema));
        }
        if ![&self.simulation_digest, &self.cosmetic_digest, &self.configuration_digest].into_iter().all(|s| digest_valid(s)) {
            return Err("invalid data fingerprint digest".into());
        }
        if self.enabled_dlcs.iter().any(|s| s.trim().is_empty()) || self.enabled_dlcs.windows(2).any(|s| matches!(s, [a, b] if a >= b)) {
            return Err("data fingerprint DLC names must be unique and sorted".into());
        }
        let mut seen = std::collections::HashSet::new();
        for pack in &self.packs {
            if pack.name.trim().is_empty()
                || !seen.insert(pack.name.as_str())
                || !digest_valid(&pack.descriptor_digest)
                || (pack.enabled && !digest_valid(&pack.content_digest))
                || (!pack.enabled && !pack.content_digest.is_empty())
            {
                return Err("invalid data fingerprint DLC manifest".into());
            }
        }
        let mut active: Vec<_> = self.packs.iter().filter(|p| p.enabled).map(|p| p.name.clone()).collect();
        active.sort();
        if active != self.enabled_dlcs {
            return Err("data fingerprint DLC manifest disagrees with enabled names".into());
        }
        if configuration_digest(&active) != self.configuration_digest {
            return Err("data fingerprint configuration digest disagrees with enabled names".into());
        }
        Ok(())
    }

    /// This is the engine's compatibility policy, not the native game's undocumented save rule.
    /// Qualification names can occur in arbitrary `has_dlc` scripts, even in cosmetic descriptors.
    pub fn compare(&self, saved: &Self) -> Result<Compatibility, String> {
        self.validate()?;
        saved.validate()?;
        if self == saved {
            return Ok(Compatibility::Exact);
        }
        if self.schema != saved.schema {
            return Err("存档资料指纹类型不同（真实资料／合成夹具或指纹版本）".into());
        }
        let mut incompatible = Vec::new();
        if self.configuration_digest != saved.configuration_digest {
            let removed: Vec<_> = saved.enabled_dlcs.iter().filter(|n| !self.enabled_dlcs.contains(n)).cloned().collect();
            let added: Vec<_> = self.enabled_dlcs.iter().filter(|n| !saved.enabled_dlcs.contains(n)).cloned().collect();
            incompatible.push(format!("DLC 啟用資格改變：關閉 [{}]；啟用 [{}]", removed.join(", "), added.join(", ")));
        }
        if self.simulation_digest != saved.simulation_digest {
            incompatible.push("实际模拟资料内容改变（common/history/events/map 等）".into());
        }
        let changes = self.changed_packs(saved);
        if !incompatible.is_empty() {
            incompatible.extend(changes);
            return Err(format!("存檔配置不相容：{}", incompatible.join("；")));
        }
        // Registry-only differences, disabled content or moved roots do not alter resolved data.
        if self.cosmetic_digest == saved.cosmetic_digest {
            return Ok(Compatibility::Exact);
        }
        let mut changes = changes;
        if changes.is_empty() {
            changes.push("本体素材内容改变".into());
        }
        Ok(Compatibility::CosmeticOnly { changes })
    }

    fn changed_packs(&self, saved: &Self) -> Vec<String> {
        let mut changes = Vec::new();
        for old in saved.packs.iter().filter(|p| p.enabled) {
            if let Some(new) = self.packs.iter().find(|p| p.enabled && p.name == old.name)
                && new.content_digest != old.content_digest
            {
                changes.push(format!("DLC 內容改變：{}", old.name));
            }
        }
        let old_order: Vec<_> = saved.packs.iter().filter(|p| p.enabled).map(|p| &p.name).collect();
        let new_order: Vec<_> = self.packs.iter().filter(|p| p.enabled).map(|p| &p.name).collect();
        if old_order != new_order && self.enabled_dlcs == saved.enabled_dlcs {
            changes.push("启用 DLC 的覆盖顺序改变".into());
        }
        changes
    }
}

/// Identity of the enabled DLC qualification set; `names` sorted, as in `enabled_dlcs`.
pub fn configuration_digest(names: &[String]) -> String {
    let mut configuration = PortableSha256::new();
    configuration.field(b"aoww-dlc-configuration-v1");
    for name in names {
        configuration.field(name.as_bytes());
    }
    configuration.hex()
}

/// Streaming SHA-256.
pub struct PortableSha256 {
    state: [u32; 8],
    block: [u8; 64],
    used: usize,
    bytes: u64,
}

impl Default for PortableSha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl PortableSha256 {
    pub fn new() -> Self {
        Self {
            state: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19],
            block: [0; 64],
            used: 0,
            bytes: 0,
        }
    }
    pub fn update(&mut self, mut data: &[u8]) {
        self.bytes = self.bytes.saturating_add(data.len() as u64);
        while !data.is_empty() {
            let n = (64 - self.used).min(data.len());
            let Some((head, tail)) = data.split_at_checked(n) else {
                break;
            };
            if let Some(dst) = self.block.get_mut(self.used..self.used + n) {
                dst.copy_from_slice(head);
            }
            self.used += n;
            data = tail;
            if self.used == 64 {
                let block = self.block;
                self.compress(&block);
                self.used = 0;
            }
        }
    }
    pub fn field(&mut self, data: &[u8]) {
        self.update(&(data.len() as u64).to_le_bytes());
        self.update(data);
    }
    pub fn hex(self) -> String {
        self.finish().into_iter().map(|x| format!("{x:08x}")).collect()
    }

    /// First eight bytes of the standard big-endian SHA-256 digest.
    pub fn prefix64(self) -> u64 {
        let [high, low, ..] = self.finish();
        (u64::from(high) << 32) | u64::from(low)
    }

    fn finish(mut self) -> [u32; 8] {
        let bits = self.bytes.wrapping_mul(8);
        self.update(&[0x80]);
        while self.used != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        self.state
    }
    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
            0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
            0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
            0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
            0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
            0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for (dst, &[b0, b1, b2, b3]) in w.iter_mut().take(16).zip(block.as_chunks::<4>().0) {
            *dst = u32::from_be_bytes([b0, b1, b2, b3]);
        }
        for i in 16..64 {
            let (Some(&w15), Some(&w2), Some(&w16), Some(&w7)) = (w.get(i - 15), w.get(i - 2), w.get(i - 16), w.get(i - 7)) else {
                continue;
            };
            let a = w15.rotate_right(7) ^ w15.rotate_right(18) ^ (w15 >> 3);
            let b = w2.rotate_right(17) ^ w2.rotate_right(19) ^ (w2 >> 10);
            if let Some(slot) = w.get_mut(i) {
                *slot = w16.wrapping_add(a).wrapping_add(w7).wrapping_add(b);
            }
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (&k_i, &w_i) in K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let t1 = h.wrapping_add(s1).wrapping_add((e & f) ^ (!e & g)).wrapping_add(k_i).wrapping_add(w_i);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (v, x) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *v = v.wrapping_add(x);
        }
    }
}

#[cfg(test)]
#[path = "fingerprint_unit_tests.rs"]
mod tests;
