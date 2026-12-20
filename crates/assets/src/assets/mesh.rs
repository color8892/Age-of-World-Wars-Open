//! Paradox binary assets (`.mesh`): a tree of named objects holding typed
//! property arrays. Layout, as the files show it:
//! - header `@@b@`
//! - a property: `!`, name length (u8), name, then data: type (`i` i32, `f`
//!   f32, `s` strings), count (u32), values (strings: length u32 + bytes)
//! - an object: `[` repeated depth times, then a zero-terminated name
//!
//! A mesh file is `object > shape > mesh(es)` with vertex arrays `p` (xyz),
//! `n` (normal), `u0` (uv), `tri` (indices), an `aabb` and a `material`
//! naming its textures (`diff`, `n`, `spec`).

use std::path::Path;

#[derive(Debug, Clone)]
pub enum Data {
    Int(Vec<i32>),
    Float(Vec<f32>),
    Str(Vec<String>),
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub name: String,
    pub props: Vec<(String, Data)>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn prop(&self, name: &str) -> Option<&Data> {
        self.props.iter().find(|(n, _)| n == name).map(|(_, d)| d)
    }
    pub fn floats(&self, name: &str) -> Option<&[f32]> {
        match self.prop(name)? {
            Data::Float(v) => Some(v),
            _ => None,
        }
    }
    pub fn ints(&self, name: &str) -> Option<&[i32]> {
        match self.prop(name)? {
            Data::Int(v) => Some(v),
            _ => None,
        }
    }
    pub fn string(&self, name: &str) -> Option<&str> {
        match self.prop(name)? {
            Data::Str(v) => v.first().map(|s| s.as_str()),
            _ => None,
        }
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    /// Every descendant (depth first), this node included.
    pub fn walk<'a>(&'a self, out: &mut Vec<&'a Node>) {
        out.push(self);
        for c in &self.children {
            c.walk(out);
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn u8(&mut self) -> Result<u8, String> {
        let v = *self.b.get(self.pos).ok_or("unexpected end of file")?;
        self.pos += 1;
        Ok(v)
    }
    fn u32(&mut self) -> Result<u32, String> {
        let s = self.b.get(self.pos..self.pos + 4).ok_or("unexpected end of file")?;
        self.pos += 4;
        <[u8; 4]>::try_from(s).map(u32::from_le_bytes).map_err(|_| "unexpected end of file".to_owned())
    }
    fn bytes(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self.b.get(self.pos..self.pos + n).ok_or("unexpected end of file")?;
        self.pos += n;
        Ok(s)
    }
    fn data(&mut self) -> Result<Data, String> {
        let kind = self.u8()?;
        let count = self.u32()? as usize;
        Ok(match kind {
            b'i' => {
                Data::Int(self.bytes(count * 4)?.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
            }
            b'f' => Data::Float(
                self.bytes(count * 4)?.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
            ),
            b's' => {
                let mut v = Vec::with_capacity(count);
                for _ in 0..count {
                    let len = self.u32()? as usize;
                    let raw = self.bytes(len)?;
                    let raw = raw.strip_suffix(&[0]).unwrap_or(raw);
                    v.push(String::from_utf8_lossy(raw).into_owned());
                }
                Data::Str(v)
            }
            k => return Err(format!("unknown data type {:?} at {}", k as char, self.pos - 5)),
        })
    }
}

/// Parses a whole asset into a root node named `pdxasset` holding the
/// top-level properties and objects.
pub fn parse(b: &[u8]) -> Result<Node, String> {
    if !b.starts_with(b"@@b@") {
        return Err("not a Paradox binary asset".into());
    }
    let mut r = Reader { b, pos: 4 };
    let mut root = Node { name: "pdxasset".into(), ..Default::default() };
    // Path from the root to the current object, as child indices.
    let mut path: Vec<usize> = Vec::new();
    fn at<'a>(root: &'a mut Node, path: &[usize]) -> Option<&'a mut Node> {
        let mut n = root;
        for &i in path {
            n = n.children.get_mut(i)?;
        }
        Some(n)
    }
    while r.pos < b.len() {
        match r.u8()? {
            b'!' => {
                let len = r.u8()? as usize;
                let name = String::from_utf8_lossy(r.bytes(len)?).into_owned();
                let data = r.data()?;
                if let Some(node) = at(&mut root, &path) {
                    node.props.push((name, data));
                }
            }
            b'[' => {
                let mut depth = 1;
                while r.b.get(r.pos) == Some(&b'[') {
                    depth += 1;
                    r.pos += 1;
                }
                let start = r.pos;
                while r.u8()? != 0 {}
                let name = b.get(start..r.pos - 1).map(|raw| String::from_utf8_lossy(raw).into_owned()).unwrap_or_default();
                path.truncate(depth - 1);
                if let Some(parent) = at(&mut root, &path) {
                    parent.children.push(Node { name, ..Default::default() });
                    path.push(parent.children.len() - 1);
                }
            }
            c => return Err(format!("unexpected byte {c:#x} at {}", r.pos - 1)),
        }
    }
    Ok(root)
}

pub fn load(path: &Path) -> Result<Node, String> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&b).map_err(|e| format!("{}: {e}", path.display()))
}

/// One drawable part of a model: triangles with position, normal and uv, and
/// the material's diffuse texture file name.
#[derive(Debug, Clone)]
pub struct Part {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    #[cfg_attr(not(feature = "gui"), expect(dead_code, reason = "UVs remain decoded mesh data; GUI rendering reads them"))]
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub diffuse: Option<String>,
}

/// Skinned meshes posed by an animation's base pose (its `info` block holds
/// every joint's local translation, rotation (x, y, z, w) and scale), so an
/// animated model can be drawn as a static figure in a natural stance
/// instead of its T-shaped bind pose. Returns the parts unchanged when the
/// mesh has no skeleton or `anim` is `None`.
pub fn posed_parts(root: &Node, anim: Option<&Node>) -> Vec<Part> {
    use glam::{Affine3A, Quat, Vec3, Vec3A};
    let mut parts = parts(root);
    let Some(info) = anim.and_then(|a| a.child("info")) else { return parts };
    let mut all = Vec::new();
    root.walk(&mut all);
    let Some(skeleton) = all.iter().find(|n| n.name == "skeleton") else { return parts };
    // Joints by index: (name, parent, inverse bind).
    let mut joints: Vec<(String, i32, Affine3A)> = Vec::new();
    for j in &skeleton.children {
        let ix = j.ints("ix").and_then(|v| v.first().copied()).unwrap_or(-1);
        let pa = j.ints("pa").and_then(|v| v.first().copied()).unwrap_or(-1);
        let tx = j.floats("tx").unwrap_or(&[]);
        let inv = match tx.split_first_chunk::<9>() {
            Some((matrix, &[x, y, z])) => Affine3A::from_mat3_translation(glam::Mat3::from_cols_slice(matrix), Vec3::new(x, y, z)),
            _ => Affine3A::IDENTITY,
        };
        if ix >= 0 {
            let i = aoww_types::cast::to_usize(ix);
            if joints.len() <= i {
                joints.resize(i + 1, (String::new(), -1, Affine3A::IDENTITY));
            }
            if let Some(slot) = joints.get_mut(i) {
                *slot = (j.name.clone(), pa, inv);
            }
        }
    }
    // World transform of every joint in the pose (parents come first by index).
    let mut world: Vec<Affine3A> = Vec::with_capacity(joints.len());
    for (i, (name, pa, inv_bind)) in joints.iter().enumerate() {
        let pose = match info.child(name) {
            Some(j) => {
                let t = j.floats("t").filter(|v| v.len() == 3).map_or(Vec3::ZERO, Vec3::from_slice);
                let q = j
                    .floats("q")
                    .and_then(|q| match q {
                        &[x, y, z, w] => Some(Quat::from_xyzw(x, y, z, w).normalize()),
                        _ => None,
                    })
                    .unwrap_or(Quat::IDENTITY);
                let s = j.floats("s").and_then(|v| v.first().copied()).unwrap_or(1.0);
                let local = Affine3A::from_scale_rotation_translation(Vec3::splat(s), q, t);
                match usize::try_from(*pa).ok().filter(|&parent| parent < i).and_then(|parent| world.get(parent)) {
                    Some(parent) => *parent * local,
                    None => local,
                }
            }
            // A joint the animation does not move keeps its bind pose.
            None => inv_bind.inverse(),
        };
        world.push(pose);
    }
    let skin: Vec<Affine3A> = world.iter().zip(&joints).map(|(w, j)| *w * j.2).collect();

    let meshes: Vec<&&Node> = all.iter().filter(|n| n.name == "mesh").collect();
    for (part, m) in parts.iter_mut().zip(meshes) {
        let Some(sk) = m.child("skin") else { continue };
        let (Some(ix), Some(w)) = (sk.ints("ix"), sk.floats("w")) else { continue };
        let per = aoww_types::cast::to_usize(sk.ints("bones").and_then(|b| b.first().copied()).unwrap_or(4).max(1));
        for (v, (position, normal)) in part.positions.iter_mut().zip(part.normals.iter_mut()).enumerate() {
            let (mut p, mut n) = (Vec3A::ZERO, Vec3A::ZERO);
            let (p0, n0) = (Vec3A::from(*position), Vec3A::from(*normal));
            let mut total = 0.0;
            for k in 0..per {
                let (Some(&b), Some(&wt)) = (ix.get(v * per + k), w.get(v * per + k)) else { break };
                if b < 0 || wt <= 0.0 {
                    continue;
                }
                let Some(&m) = skin.get(aoww_types::cast::to_usize(b)) else {
                    continue;
                };
                p += m.transform_point3a(p0) * wt;
                n += (m.matrix3 * n0) * wt;
                total += wt;
            }
            if total > 0.0 {
                *position = (p / total).into();
                *normal = n.normalize_or_zero().into();
            }
        }
    }
    parts
}

/// The static geometry of a mesh file (skinning data ignored).
pub fn parts(root: &Node) -> Vec<Part> {
    let mut all = Vec::new();
    root.walk(&mut all);
    all.into_iter()
        .filter(|n| n.name == "mesh")
        .filter_map(|m| {
            let p = m.floats("p")?;
            let tri = m.ints("tri")?;
            let count = p.len() / 3;
            let normals = m
                .floats("n")
                .map_or_else(|| vec![[0.0, 1.0, 0.0]; count], |n| n.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect());
            let uvs =
                m.floats("u0").map_or_else(|| vec![[0.0, 0.0]; count], |u| u.as_chunks::<2>().0.iter().map(|c| [c[0], c[1]]).collect());
            let mat = m.child("material");
            Some(Part {
                positions: p.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect(),
                normals,
                uvs,
                indices: tri.iter().map(|&i| aoww_types::cast::to_u32(i)).collect(),
                diffuse: mat.and_then(|m| m.string("diff")).map(str::to_owned),
            })
        })
        .collect()
}
