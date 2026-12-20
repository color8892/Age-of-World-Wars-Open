use super::*;

const MAGIC: &[u8; 8] = b"GLM2NAVY";

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(out: &mut Vec<u8>, v: u64) {
    out.extend_from_slice(&v.to_le_bytes());
}
fn put_str(out: &mut Vec<u8>, s: &str) {
    put_u32(out, aoww_types::cast::to_u32(s.len()));
    out.extend_from_slice(s.as_bytes());
}
fn put_opt_u32(out: &mut Vec<u8>, v: Option<u32>) {
    match v {
        Some(v) => {
            out.push(1);
            put_u32(out, v);
        }
        None => out.push(0),
    }
}
fn put_opt_u64(out: &mut Vec<u8>, v: Option<u64>) {
    match v {
        Some(v) => {
            out.push(1);
            put_u64(out, v);
        }
        None => out.push(0),
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize, field: &'static str) -> Result<&'a [u8], RestoreError> {
        let Some(s) = self.data.get(self.pos..self.pos + n) else {
            return Err(RestoreError::Truncated { field });
        };
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self, field: &'static str) -> Result<u8, RestoreError> {
        self.take(1, field)?.first().copied().ok_or(RestoreError::Truncated { field })
    }
    fn array<const N: usize>(&mut self, field: &'static str) -> Result<[u8; N], RestoreError> {
        self.take(N, field)?.try_into().map_err(|_| RestoreError::Truncated { field })
    }
    fn u32(&mut self, field: &'static str) -> Result<u32, RestoreError> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }
    fn u64(&mut self, field: &'static str) -> Result<u64, RestoreError> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }
    fn f32(&mut self, field: &'static str) -> Result<f32, RestoreError> {
        Ok(f32::from_le_bytes(self.array(field)?))
    }
    fn str(&mut self, field: &'static str) -> Result<String, RestoreError> {
        let n = self.u32(field)? as usize;
        Ok(String::from_utf8_lossy(self.take(n, field)?).into_owned())
    }
    fn opt_u32(&mut self, field: &'static str) -> Result<Option<u32>, RestoreError> {
        match self.u8(field)? {
            0 => Ok(None),
            1 => Ok(Some(self.u32(field)?)),
            _ => Err(RestoreError::Truncated { field }),
        }
    }
    fn opt_u64(&mut self, field: &'static str) -> Result<Option<u64>, RestoreError> {
        match self.u8(field)? {
            0 => Ok(None),
            1 => Ok(Some(self.u64(field)?)),
            _ => Err(RestoreError::Truncated { field }),
        }
    }
}

pub(super) fn encode(rt: &ShipRuntime) -> ShipRuntimeSnapshot {
    let mut b = Vec::new();
    b.extend_from_slice(MAGIC);
    put_u32(&mut b, SNAPSHOT_FORMAT);
    put_u64(&mut b, rt.next_ship_id);
    put_u64(&mut b, rt.next_fleet_id);
    put_u64(&mut b, rt.ships.len() as u64);
    for s in rt.ships.values() {
        put_u64(&mut b, s.id.0);
        put_u32(&mut b, s.owner as u32);
        put_str(&mut b, &s.class);
        put_u32(
            &mut b,
            match s.role {
                ShipRole::Capital => 0,
                ShipRole::Screen => 1,
                ShipRole::Submarine => 2,
                ShipRole::Other => 3,
            },
        );
        put_str(&mut b, &s.hull);
        match &s.variant {
            Some((o, v)) => {
                b.push(1);
                put_str(&mut b, o);
                put_str(&mut b, v);
            }
            None => b.push(0),
        }
        put_str(&mut b, &s.name);
        put_opt_u64(&mut b, s.fleet.map(|f| f.0));
        put_opt_u32(&mut b, s.home_port);
        b.extend_from_slice(&s.hp.to_le_bytes());
        b.extend_from_slice(&s.hp_max.to_le_bytes());
        put_u32(
            &mut b,
            match s.status {
                ShipStatus::Available => 0,
                ShipStatus::Repairing => 1,
                ShipStatus::Sunk => 2,
            },
        );
        b.extend_from_slice(&s.experience.to_le_bytes());
        b.push(s.pride as u8);
        put_opt_u32(&mut b, s.sunk_day);
    }
    put_u64(&mut b, rt.fleets.len() as u64);
    for f in rt.fleets.values() {
        put_u64(&mut b, f.id.0);
        put_u32(&mut b, f.owner as u32);
        put_str(&mut b, &f.name);
        put_opt_u32(&mut b, f.base_prov);
        put_u64(&mut b, f.members.len() as u64);
        for &m in &f.members {
            put_u64(&mut b, m);
        }
    }
    ShipRuntimeSnapshot { bytes: b }
}

pub(super) fn decode(bytes: &[u8]) -> Result<ShipRuntime, RestoreError> {
    let mut r = Reader { data: bytes, pos: 0 };
    if r.take(8, "magic")? != MAGIC {
        return Err(RestoreError::BadMagic);
    }
    let format = r.u32("format")?;
    if format != SNAPSHOT_FORMAT {
        return Err(RestoreError::UnsupportedFormat(format));
    }
    let next_ship_id = r.u64("next_ship_id")?;
    let next_fleet_id = r.u64("next_fleet_id")?;
    let ship_count = r.u64("ship_count")?;
    let mut rt = ShipRuntime::new();
    for _ in 0..ship_count {
        let id = ShipId(r.u64("ship id")?);
        let owner = aoww_types::cast::to_u16(r.u32("ship owner")?);
        let class = r.str("ship class")?;
        let role = match r.u32("ship role")? {
            0 => ShipRole::Capital,
            1 => ShipRole::Screen,
            2 => ShipRole::Submarine,
            3 => ShipRole::Other,
            _ => return Err(RestoreError::Truncated { field: "ship role" }),
        };
        let hull = r.str("ship hull")?;
        let variant = match r.u8("ship variant")? {
            0 => None,
            1 => Some((r.str("variant owner")?, r.str("variant name")?)),
            _ => return Err(RestoreError::Truncated { field: "ship variant" }),
        };
        let name = r.str("ship name")?;
        let fleet = r.opt_u64("ship fleet")?.map(FleetId);
        let home_port = r.opt_u32("ship port")?;
        let hp = r.f32("ship hp")?;
        let hp_max = r.f32("ship hp_max")?;
        let status = match r.u32("ship status")? {
            0 => ShipStatus::Available,
            1 => ShipStatus::Repairing,
            2 => ShipStatus::Sunk,
            _ => return Err(RestoreError::Truncated { field: "ship status" }),
        };
        let experience = r.f32("ship experience")?;
        let pride = r.u8("ship pride")? == 1;
        let sunk_day = r.opt_u32("ship sunk day")?;
        if rt
            .ships
            .insert(
                id.0,
                ShipInstance {
                    id,
                    owner,
                    class,
                    role,
                    hull,
                    variant,
                    name,
                    fleet,
                    home_port,
                    hp,
                    hp_max,
                    status,
                    experience,
                    pride,
                    sunk_day,
                },
            )
            .is_some()
        {
            return Err(RestoreError::DuplicateShip(id));
        }
    }
    let fleet_count = r.u64("fleet_count")?;
    for _ in 0..fleet_count {
        let id = FleetId(r.u64("fleet id")?);
        let owner = aoww_types::cast::to_u16(r.u32("fleet owner")?);
        let name = r.str("fleet name")?;
        let base_prov = r.opt_u32("fleet base")?;
        let n = r.u64("fleet member count")?;
        let mut members = BTreeSet::new();
        for _ in 0..n {
            if !members.insert(r.u64("fleet member")?) {
                return Err(RestoreError::DuplicateFleet(id));
            }
        }
        if rt.fleets.insert(id.0, FleetRecord { id, owner, name, base_prov, members }).is_some() {
            return Err(RestoreError::DuplicateFleet(id));
        }
    }
    rt.next_ship_id = next_ship_id;
    rt.next_fleet_id = next_fleet_id;
    if r.pos < r.data.len() {
        return Err(RestoreError::TrailingBytes(r.data.len() - r.pos));
    }
    // Refuse the whole snapshot on any structural violation.
    match rt.validate().first() {
        None => Ok(rt),
        Some(v) => Err(RestoreError::Invalid(v.clone())),
    }
}
