//! [INPUT]: MOD 地图、地点、源码与自定义规则
//! [OUTPUT]: 地图与静态模型索引、查询、候选源码、指纹及精确变更集
//! [POS]: CLI 和窗口的只读原件，拓扑变动后重建空间索引
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
pub mod assets;
pub mod grid;
pub mod rules;
mod sites;
mod source;
mod writer;
use anyhow::{Context, Result, ensure};
use grid::Grid;
pub use rules::Role;
use rules::{Config, Rules};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
pub use sites::{Kind, Place};
use std::{collections::BTreeMap, fs, ops::Range, path::Path};
use std::{io::ErrorKind, sync::Arc};

pub type XY = [f64; 2];
pub type Point = [f64; 3];
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub flags: i32,
    pub terrain: u32,
    pub ids: [usize; 3],
}

pub const MAP: &str = "map.txt";
const PARTIES: &str = "parties.txt";
const ICONS: &str = "map_icons.txt";
const NAMES: &str = "languages/cns/parties.csv";
const SCENES: &str = "scenes.txt";
const CONFIG: &str = "oh-my-map.json";
const INI: &str = "module.ini";
const SOURCES: [&str; 4] = [
    "Module_system/module_parties.py",
    "ModuleSystem/module_parties.py",
    "module_parties.py",
    "module_system/module_parties.py",
];
type Patch = (Range<usize>, String);
#[derive(Default)]
pub struct Inputs {
    files: BTreeMap<&'static str, Vec<u8>>,
    sources: Vec<&'static str>,
}
impl Inputs {
    fn load(dir: &Path) -> Result<Self> {
        let mut files = BTreeMap::new();
        let mut sources = Vec::new();
        let mut unique = std::collections::BTreeSet::new();
        for key in [PARTIES, ICONS, NAMES, SCENES, CONFIG, INI]
            .into_iter()
            .chain(SOURCES)
        {
            match fs::read(dir.join(key)) {
                Ok(data) => {
                    // ---- macOS 和 Windows 上大小写不同的路径可能指向同一份文件 ----
                    if SOURCES.contains(&key) && unique.insert(dir.join(key).canonicalize()?) {
                        sources.push(key);
                    }
                    files.insert(key, data);
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e).with_context(|| format!("无法读取 {key}")),
            }
        }
        Ok(Self { files, sources })
    }
    pub fn get(&self, key: &str) -> Option<&[u8]> {
        self.files.get(key).map(|data| data.as_slice())
    }
    pub fn bytes(&self, key: &str) -> &[u8] {
        self.get(key).unwrap_or_default()
    }
    fn source(&self) -> Option<&'static str> {
        match self.sources.as_slice() {
            [path] => Some(path),
            _ => None,
        }
    }
}
pub struct Change<'a> {
    pub path: &'static str,
    pub old: &'a [u8],
    pub new: Vec<u8>,
}
fn replace(raw: &[u8], mut edits: Vec<Patch>) -> Result<Vec<u8>> {
    edits.sort_by_key(|(span, _)| span.start);
    let mut out = Vec::with_capacity(raw.len());
    let mut cursor = 0;
    for (span, text) in edits {
        ensure!(
            span.start >= cursor && span.end <= raw.len(),
            "变更范围冲突"
        );
        out.extend(&raw[cursor..span.start]);
        out.extend(text.as_bytes());
        cursor = span.end;
    }
    out.extend(&raw[cursor..]);
    Ok(out)
}
#[derive(Clone)]
pub struct World {
    pub points: Vec<Point>,
    pub faces: Vec<Face>,
    pub places: Vec<Place>,
    pub hidden: Vec<Place>,
    pub rules: Rules,
    pub grid: Arc<Grid>,
    pub bridge: Vec<Option<usize>>,
    pub inputs: Arc<Inputs>,
    pub bounds: [XY; 2],
    pub raw: String,
    pub heights: Vec<Range<usize>>,
    pub types: Vec<Range<usize>>,
}
pub const TYPES: [&str; 14] = [
    "水域",
    "山地",
    "草原",
    "平原",
    "雪地",
    "沙漠",
    "未知",
    "桥梁",
    "河流",
    "山林",
    "草原林",
    "森林",
    "雪林",
    "沙漠林",
];
pub fn terrain(t: u32) -> &'static str {
    TYPES.get((t % 256) as usize).copied().unwrap_or("未知")
}
pub fn dist(a: XY, b: XY) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
pub fn xy([x, y, _]: Point) -> XY {
    [x, y]
}
fn fields<'a, const N: usize>(lines: &mut impl Iterator<Item = &'a str>) -> Result<[&'a str; N]> {
    let mut words = lines
        .next()
        .context("地图意外结束")?
        .split_ascii_whitespace();
    let row = std::array::from_fn(|_| words.next().unwrap_or(""));
    ensure!(
        !row[N - 1].is_empty() && words.next().is_none(),
        "地图行应含 {N} 列"
    );
    Ok(row)
}
fn count<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Result<usize> {
    let [n] = fields(lines)?;
    let n = n.parse()?;
    ensure!((1..=2_000_000).contains(&n), "地图记录数超出范围");
    Ok(n)
}
pub type DiskStamp = Vec<Option<(u64, std::time::SystemTime)>>;
impl World {
    pub fn disk_stamp(dir: &Path) -> DiskStamp {
        [MAP, PARTIES, ICONS, NAMES, SCENES, CONFIG, INI]
            .into_iter()
            .chain(SOURCES)
            .map(|k| {
                let stat = fs::metadata(dir.join(k)).ok()?;
                Some((stat.len(), stat.modified().ok()?))
            })
            .collect()
    }
    pub fn load(dir: &Path) -> Result<Self> {
        let mut w =
            Self::parse(fs::read_to_string(dir.join("map.txt")).context("无法读取 map.txt")?)?;
        w.inputs = Arc::new(Inputs::load(dir)?);
        let cfg = Config::load(&w.inputs)?;
        (w.places, w.hidden) = sites::read(&w.inputs, &cfg)?;
        w.rules = Rules::parse(&w.inputs, cfg)?;
        w.index_bridges();
        Ok(w)
    }
    pub fn parse(raw: String) -> Result<Self> {
        let mut lines = raw
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|s| !s.trim().is_empty());
        let span = |s: &str| {
            let start = s.as_ptr() as usize - raw.as_ptr() as usize;
            start..start + s.len()
        };
        let mut points = vec![];
        let mut heights = vec![];
        let mut bounds = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
        let n = count(&mut lines)?;
        for i in 0..n {
            let [x, y, z] = fields(&mut lines).with_context(|| format!("顶点 #{i}"))?;
            let p: Point = [x.parse()?, y.parse()?, z.parse()?];
            ensure!(
                p.iter().all(|v| v.is_finite() && v.abs() <= 1e7),
                "顶点 #{i} 坐标无效"
            );
            for (j, &v) in p[..2].iter().enumerate() {
                bounds[0][j] = bounds[0][j].min(v);
                bounds[1][j] = bounds[1][j].max(v)
            }
            heights.push(span(z));
            points.push(p);
        }
        ensure!(
            (0..2).all(|j| bounds[1][j] - bounds[0][j] > 1e-6),
            "地图缺少有效范围"
        );
        let m = count(&mut lines)?;
        let mut faces = vec![];
        let mut types = vec![];
        for i in 0..m {
            let [t, flags, k, a, b, c] = fields(&mut lines).with_context(|| format!("面 #{i}"))?;
            let flags = flags.parse::<i32>()?;
            ensure!(k == "3", "面 #{i} 不是三角形");
            let ids = [a.parse()?, b.parse()?, c.parse()?];
            ensure!(ids.iter().all(|&j| j < n), "面 #{i} 顶点索引越界");
            types.push(span(t));
            faces.push(Face {
                flags,
                terrain: t.parse()?,
                ids,
            });
        }
        ensure!(lines.next().is_none(), "地图尾部存在额外记录");
        Ok(Self {
            grid: Arc::new(Grid::new(&points, &faces, bounds)),
            inputs: Arc::default(),
            rules: Rules::parse(&Inputs::default(), Config::default())?,
            bridge: vec![None; m],
            hidden: vec![],
            points,
            faces,
            places: vec![],
            bounds,
            raw,
            heights,
            types,
        })
    }
    pub fn rebuild(&mut self) {
        self.grid = Arc::new(Grid::new(&self.points, &self.faces, self.bounds));
        self.bridge.resize(self.faces.len(), None);
        self.index_bridges();
    }
    pub fn locate(&self, p: XY) -> Option<usize> {
        self.grid.locate(p, &self.points, &self.faces)
    }
    pub fn point(&self, q: &str) -> Result<XY> {
        if let Some((a, b)) = q.split_once(',') {
            let xy = [a.trim().parse()?, b.trim().parse()?];
            ensure!(self.locate(xy).is_some(), "坐标在地图外");
            return Ok(xy);
        }
        Ok(self.places[self.resolve(q)?].at)
    }
    pub fn display<'a>(&'a self, s: &'a str) -> &'a str {
        self.resolve(s).ok().map_or(s, |i| &self.places[i].name)
    }
    pub fn resolve(&self, s: &str) -> Result<usize> {
        if let Some(i) = self
            .places
            .iter()
            .position(|p| p.id.eq_ignore_ascii_case(s))
        {
            return Ok(i);
        }
        let mut matches = self
            .places
            .iter()
            .enumerate()
            .filter(|(_, p)| p.name == s || p.original_name.eq_ignore_ascii_case(s));
        let (i, _) = matches
            .next()
            .with_context(|| format!("未找到地点 {s}，请用 find 核对"))?;
        ensure!(
            matches.next().is_none(),
            "存在同名地点，请改用 p_ 开头的 ID"
        );
        Ok(i)
    }
    pub fn fingerprint(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.raw.len().to_le_bytes());
        hash.update(&self.raw);
        for (key, raw) in &self.inputs.files {
            hash.update(key);
            hash.update(raw.len().to_le_bytes());
            hash.update(raw);
        }
        hex::encode(hash.finalize())
    }
    pub fn inspect(&self) -> Value {
        let mut counts = BTreeMap::<_, (usize, usize)>::new();
        for (i, f) in self.faces.iter().enumerate() {
            let tally = counts.entry(f.terrain).or_default();
            tally.0 += 1;
            tally.1 += usize::from(self.role(i) == Role::Bridge);
        }
        let kinds:Vec<_>=counts.into_iter().map(|(t,(n,bridges))|{
            let all=bridges==n;
            json!({"terrain":t,"native":terrain(t),"name":if all{"桥面"}else{self.rules.name(t)},
                "role":if all{Role::Bridge}else{self.rules.role(t)},"faces":n,"bridge_faces":bridges})
        }).collect();
        let mut sites = BTreeMap::<_, usize>::new();
        for p in &self.places {
            *sites.entry(p.kind.label()).or_default() += 1;
        }
        json!({"vertices":self.points.len(),"faces":self.faces.len(),"bounds":self.bounds,"places":self.places.len(),
            "hidden_or_dynamic":self.hidden.len(),"place_types":sites,"types":kinds,"rules":self.rules,
            "source":self.inputs.source(),"sources":self.inputs.sources,"version":self.fingerprint()})
    }
    pub fn describe(&self, p: &Place) -> Value {
        let mut result = json!(p);
        if let Some(id) = self.locate(p.at) {
            result["face"] = json!(id);
            result["height"] = json!(self.height(p.at));
            result["slope_degrees"] = json!(grid::slope(self, id));
            result["land_passable"] = json!(self.passable(id, true));
            result["terrain"] = json!(self.faces[id].terrain);
            result["surface"] = json!(self.label(id));
            result["role"] = json!(self.role(id));
        }
        result
    }
    pub fn region(&self, at: XY, radius: f64, offset: usize, limit: usize) -> Result<Value> {
        ensure!(
            at.iter().all(|v| v.is_finite()) && radius.is_finite() && radius > 0.,
            "无效坐标或半径"
        );
        ensure!((1..=5000).contains(&limit), "limit 范围为 1–5000");
        let hit = self.locate(at);
        let mut found: Vec<_> = self
            .grid
            .centers
            .iter()
            .enumerate()
            .filter_map(|(id, &c)| {
                let d = dist(c, at);
                (Some(id) == hit || d <= radius).then_some((id, d))
            })
            .collect();
        found.sort_by(|a, b| {
            (Some(a.0) != hit)
                .cmp(&(Some(b.0) != hit))
                .then_with(|| a.1.total_cmp(&b.1))
        });
        let mut counts = BTreeMap::new();
        for &(id, _) in &found {
            *counts.entry(self.label(id)).or_insert(0) += 1
        }
        let faces:Vec<_>=found.iter().skip(offset).take(limit).map(|&(id,_)|{
            let f=&self.faces[id];
            json!({"id":id,"terrain":f.terrain,"native":terrain(f.terrain),"name":self.label(id),"role":self.role(id),
               "passable":self.passable(id,false),"land_passable":self.passable(id,true),
               "slope_degrees":grid::slope(self,id),"center":self.grid.centers[id],"vertices":f.ids,"xyz":f.ids.map(|i|self.points[i]),"adjacent":self.grid.neighbors[id]})
        }).collect();
        let places: Vec<_> = self
            .places
            .iter()
            .filter(|p| dist(p.at, at) <= radius)
            .map(|p| self.describe(p))
            .collect();
        let end = offset + faces.len();
        Ok(
            json!({"at":at,"height":self.height(at),"hit":hit,"places":places,"faces":faces,"total":found.len(),"types":counts,"offset":offset,
            "next_offset":(end<found.len()).then_some(end),"truncated":end<found.len()}),
        )
    }
    pub fn changes<'a>(
        &'a self,
        next: &Self,
        faces: &[usize],
        vertices: &[usize],
        sites: &[usize],
    ) -> Result<Vec<Change<'a>>> {
        let mut files = vec![];
        if !faces.is_empty() || !vertices.is_empty() {
            let old = self.raw.as_bytes();
            files.push(Change {
                path: MAP,
                old,
                new: writer::encode(self, next, faces, vertices)?,
            });
        }
        if sites.is_empty() {
            return Ok(files);
        }
        let moved: Vec<_> = sites
            .iter()
            .map(|&i| (&self.places[i], &next.places[i]))
            .collect();
        let mut patches = vec![];
        for &(p, q) in &moved {
            patches.extend(p.patch(q)?)
        }
        let raw = self.inputs.bytes(PARTIES);
        files.push(Change {
            path: PARTIES,
            old: raw,
            new: replace(raw, patches)?,
        });
        ensure!(
            self.inputs.sources.len() <= 1,
            "找到多份 module_parties.py，无法确定应更新哪份源码。请核对 inspect 的 sources"
        );
        if let Some(path) = self.inputs.source() {
            let raw = self.inputs.bytes(path);
            let edits = source::patches(raw, &moved)?;
            files.push(Change {
                path,
                old: raw,
                new: replace(raw, edits)?,
            });
        }
        Ok(files)
    }
}
