//! [INPUT]: 地图、JSON 操作和独立草稿名
//! [OUTPUT]: 可比较的地图副本、变更摘要、带备份的确认写入
//! [POS]: 桌面与 Agent 共用的事务边界，只有窗口可以调用 apply
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use crate::world::{World, XY, dist, terrain, xy};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Deserialize, Serialize, Debug)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    Paint {
        at: XY,
        radius: f64,
        from: u32,
        to: u32,
    },
    Raise {
        at: XY,
        radius: f64,
        delta: f64,
    },
    Face {
        id: usize,
        to: u32,
    },
    Height {
        id: usize,
        z: f64,
    },
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub ops: Vec<Op>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    base: String,
    request: Request,
}
pub struct Plan {
    pub world: World,
    pub name: String,
    pub revision: String,
    pub faces: Vec<usize>,
    pub vertices: Vec<usize>,
    pub center: XY,
    pub warnings: Vec<String>,
    pub ops: Vec<Op>,
}
pub fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn valid(t: u32) -> Result<()> {
    ensure!(t < 256 && terrain(t) != "未知", "无效基础地形 {t}");
    Ok(())
}
fn paint(t: &mut u32, to: u32) -> Result<()> {
    // 材质变体依赖原地形，不能推断目标地形有同编号的贴图。
    ensure!(
        *t < 256 && terrain(*t) != "未知",
        "不能覆盖未知地形或 WSE2 变体"
    );
    *t = to;
    Ok(())
}
fn brush(w: &World, at: XY, r: f64) -> Result<()> {
    ensure!(
        r.is_finite() && r > 0. && w.locate(at).is_some(),
        "笔刷中心必须在地图内，半径必须大于零"
    );
    Ok(())
}
fn run(w: &mut World, op: &Op) -> Result<()> {
    match *op {
        Op::Paint {
            at,
            radius,
            from,
            to,
        } => {
            brush(w, at, radius)?;
            valid(from)?;
            valid(to)?;
            for i in 0..w.faces.len() {
                let f = &w.faces[i];
                if f.terrain == from && dist(w.center(f), at) <= radius {
                    paint(&mut w.faces[i].terrain, to)?
                }
            }
        }
        Op::Raise { at, radius, delta } => {
            brush(w, at, radius)?;
            for p in &mut w.points {
                let d = dist(xy(*p), at);
                if d < radius {
                    p[2] += delta * (1. - d / radius)
                }
            }
        }
        Op::Face { id, to } => {
            valid(to)?;
            paint(&mut w.faces.get_mut(id).context("面编号越界")?.terrain, to)?
        }
        Op::Height { id, z } => w.points.get_mut(id).context("顶点编号越界")?[2] = z,
    }
    Ok(())
}
fn create(base: &World, name: &str, record: Record, revision: String) -> Result<Plan> {
    ensure!(
        sha(base.raw.as_bytes()) == record.base,
        "原地图已变，草稿需要重做"
    );
    let ops = record.request.ops;
    ensure!(
        (1..=256).contains(&ops.len()),
        "每份草稿需要 1 至 256 个操作"
    );
    let mut world = base.clone();
    for (i, op) in ops.iter().enumerate() {
        run(&mut world, op).with_context(|| format!("操作 #{}", i + 1))?
    }
    let mut vertices = vec![];
    let mut faces = vec![];
    let mut centers = vec![];
    for (i, p) in world.points.iter().enumerate() {
        if p[2] != base.points[i][2] {
            ensure!(p[2].is_finite() && p[2].abs() <= 1e7, "顶点 #{i} 高度无效");
            vertices.push(i);
            centers.push(xy(*p));
        }
    }
    let mut warnings = vec![];
    for (i, f) in world.faces.iter().enumerate() {
        let old = base.faces[i].terrain;
        if old == f.terrain {
            continue;
        }
        if [old, f.terrain].iter().any(|t| matches!(t, 0 | 1 | 7 | 8)) && warnings.is_empty() {
            warnings.push("涉及水域、山地或桥梁，请在游戏内检查通行。".into())
        }
        faces.push(i);
        centers.push(world.center(f));
    }
    ensure!(!centers.is_empty(), "操作未改变地图，请检查范围与地形编号");
    let center = [0, 1].map(|j| centers.iter().map(|p| p[j]).sum::<f64>() / centers.len() as f64);
    Ok(Plan {
        world,
        name: name.to_owned(),
        revision,
        faces,
        vertices,
        center,
        warnings,
        ops,
    })
}
impl Plan {
    pub fn summary(&self) -> Value {
        json!({"name":self.name,"revision":self.revision,"faces":self.faces.len(),"vertices":self.vertices.len(),"center":self.center,"warnings":self.warnings,"ops":self.ops})
    }
    fn render(&self) -> String {
        let w = &self.world;
        let mut out = String::with_capacity(w.raw.len());
        let mut cursor = 0;
        let heights = self
            .vertices
            .iter()
            .map(|&i| (&w.heights[i], w.points[i][2].to_string()));
        let types = self
            .faces
            .iter()
            .map(|&i| (&w.types[i], w.faces[i].terrain.to_string()));
        for (span, value) in heights.chain(types) {
            out.push_str(&w.raw[cursor..span.start]);
            out.push_str(&value);
            cursor = span.end;
        }
        out.push_str(&w.raw[cursor..]);
        out
    }
}
fn folder(dir: &Path) -> Result<PathBuf> {
    let root = dir.join(".oh-my-map");
    ensure!(!root.is_symlink(), "不支持草稿目录软链接");
    Ok(root)
}
fn path(dir: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        (1..=48).contains(&name.len())
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "草稿名限 1–48 位英文字母、数字、-、_"
    );
    Ok(folder(dir)?.join(format!("draft-{name}.json")))
}
fn lock(dir: &Path) -> Result<File> {
    let root = folder(dir)?;
    fs::create_dir_all(&root)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("lock"))?;
    lock.lock()?;
    Ok(lock)
}
pub fn list(dir: &Path) -> Result<Vec<String>> {
    let mut names = vec![];
    let root = folder(dir)?;
    if root.exists() {
        for f in fs::read_dir(root)? {
            let f = f?;
            let file = f.file_name();
            let file = file.to_string_lossy();
            if let Some(name) = file
                .strip_prefix("draft-")
                .and_then(|s| s.strip_suffix(".json"))
                && f.file_type()?.is_file()
            {
                names.push(name.to_owned())
            }
        }
    }
    names.sort();
    Ok(names)
}
pub fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let f = path(dir, name)?;
    ensure!(
        !f.is_symlink() && f.is_file() && f.metadata()?.len() <= 1024 * 1024,
        "草稿不存在或文件异常"
    );
    Ok(fs::read(f)?)
}
pub fn review(base: &World, name: &str, data: &[u8]) -> Result<Plan> {
    create(base, name, serde_json::from_slice(data)?, sha(data))
}
fn staged(dir: &Path, data: &[u8]) -> Result<NamedTempFile> {
    let mut f = NamedTempFile::new_in(dir)?;
    f.write_all(data)?;
    f.as_file().sync_all()?;
    Ok(f)
}
pub fn save(dir: &Path, name: &str, request: Request, previous: Option<String>) -> Result<Plan> {
    let dest = path(dir, name)?;
    let _lock = lock(dir)?;
    let old = if dest.try_exists()? {
        Some(sha(&read(dir, name)?))
    } else {
        None
    };
    ensure!(
        old == previous,
        "草稿已存在或版本已变，请先 review，再用 --replace 指定所见 revision"
    );
    let base = World::load(dir)?;
    let r = Record {
        base: sha(base.raw.as_bytes()),
        request,
    };
    let data = serde_json::to_vec_pretty(&r)?;
    ensure!(data.len() <= 1024 * 1024, "草稿过大");
    let plan = review(&base, name, &data)?;
    staged(&folder(dir)?, &data)?.persist(dest)?;
    Ok(plan)
}
pub fn apply(dir: &Path, seen: &Plan) -> Result<PathBuf> {
    let _lock = lock(dir)?;
    let target = dir.join("map.txt");
    ensure!(!target.is_symlink(), "不直接修改软链接");
    let data = read(dir, &seen.name)?;
    ensure!(sha(&data) == seen.revision, "草稿已更新，请重新验收");
    let base = World::load(dir)?;
    let plan = review(&base, &seen.name, &data)?;
    let out = plan.render();
    World::parse(out.clone())?;
    let next = staged(dir, out.as_bytes())?;
    next.as_file()
        .set_permissions(target.metadata()?.permissions())?;
    let backup = folder(dir)?.join(format!("backup-{}.txt", sha(base.raw.as_bytes())));
    if !backup.try_exists()? {
        staged(&folder(dir)?, base.raw.as_bytes())?.persist_noclobber(&backup)?;
    }
    ensure!(
        !backup.is_symlink() && fs::read(&backup)? == base.raw.as_bytes(),
        "备份校验失败"
    );
    ensure!(
        fs::read(&target)? == base.raw.as_bytes(),
        "地图在验收过程中发生变化"
    );
    next.persist(&target)?;
    Ok(backup)
}
