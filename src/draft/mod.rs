//! [INPUT]: 原图、Agent 的 JSON 操作、山脊和河道特征线以及验收时看到的版本
//! [OUTPUT]: 草稿历史、版本恢复、只读候选预演、当前草稿的计划与容量、网格报告、具体差异和备份路径
//! [POS]: CLI 和桌面共用的预演入口，只有桌面确认后才调用 apply
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod capacity;
mod channel;
mod edit;
mod geometry;
mod mesh;
mod storage;
use crate::{
    analysis::risk::{self, Report},
    world::{World, XY, xy},
};
use anyhow::{Context, Result, ensure};
use capacity::Capacity;
pub(crate) use capacity::check_size;
pub use edit::survey;
use edit::{Request, Skipped};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
pub use storage::{has_draft, read};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    base: String,
    request: Request,
}
pub struct Plan {
    pub world: World,
    pub revision: String,
    pub capacity: Capacity,
    pub request: Request,
    pub skipped: Skipped,
    pub meshes: Vec<mesh::Report>,
    pub faces: Vec<usize>,
    pub vertices: Vec<usize>,
    pub sites: Vec<usize>,
    pub bounds: [XY; 2],
    pub risk: Report,
    pub files: Vec<&'static str>,
}
pub fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
impl Plan {
    pub fn center(&self) -> XY {
        let [a, b] = self.bounds;
        [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
    }
    pub fn summary(&self) -> Value {
        let locations: Vec<_> = self
            .sites
            .iter()
            .map(|&i| self.world.describe(&self.world.places[i]))
            .collect();
        let constraints: Vec<_> = self
            .risk
            .routes
            .iter()
            .map(|r| {
                json!({
                    "query":r.query,"reachable":r.reachable,"reason":r.reason,"length":r.length,
                    "sea_faces":r.sea_faces,"sea_distance":r.sea_distance,"bridges":r.bridges
                })
            })
            .collect();
        json!({"revision":self.revision,"base":self.world.fingerprint(),"bounds":self.bounds,"center":self.center(),
            "faces":self.faces.len(),"vertices":self.vertices.len(),"places":locations,"files":self.files,
            "capacity":self.capacity,"request":self.request,"skipped":self.skipped,"blocked":self.risk.blocked(),"findings":self.risk.findings,
            "routes":constraints,"meshes":self.meshes})
    }
    pub fn diff(&self, base: &World) -> Value {
        let faces:Vec<_>=self.faces.iter().map(|&i|json!({
            "id":i,"at":self.world.grid.centers[i],"from":base.faces.get(i).map(|f|f.terrain),"to":self.world.faces[i].terrain,
            "before":base.faces.get(i).map(|_|base.label(i)),"after":self.world.label(i),
            "old_ids":base.faces.get(i).map(|f|f.ids),"ids":self.world.faces[i].ids
        })).collect();
        let heights:Vec<_>=self.vertices.iter().map(|&i|json!({
            "id":i,"at":xy(self.world.points[i]),"old_at":base.points.get(i).copied().map(xy),
            "from":base.points.get(i).map(|p|p[2]),"to":self.world.points[i][2]
        })).collect();
        let sites:Vec<_>=self.sites.iter().map(|&i|json!({
            "id":base.places[i].id,"from":base.describe(&base.places[i]),"to":self.world.describe(&self.world.places[i])
        })).collect();
        json!({"revision":self.revision,"faces":faces,"vertices":heights,"places":sites,"files":self.files})
    }
}
fn changes(n: usize, different: impl Fn(usize) -> bool) -> Vec<usize> {
    (0..n).filter(|&i| different(i)).collect()
}
fn bounds(points: impl Iterator<Item = XY>) -> [XY; 2] {
    let mut b = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for p in points {
        for (i, v) in p.into_iter().enumerate() {
            b[0][i] = b[0][i].min(v);
            b[1][i] = b[1][i].max(v)
        }
    }
    b
}
// ---- 只数草稿，不重放地图。损坏的草稿仍保留版本号，不误报为空草稿。 ----
pub fn stored_capacity(data: Option<&[u8]>) -> Option<Capacity> {
    let Some(data) = data else {
        return Some(Capacity::measure(&Request::default(), 0));
    };
    let record: Record = serde_json::from_slice(data).ok()?;
    Some(Capacity::measure(&record.request, data.len()))
}
fn decode(base: &World, data: &[u8]) -> Result<(Request, Capacity)> {
    check_size("草稿", data.len() as u64)?;
    let record: Record = serde_json::from_slice(data).context("无法读取当前草稿")?;
    ensure!(
        record.base == base.fingerprint(),
        "原图、地点或规则已经变化，请核对后重做草稿"
    );
    let capacity = Capacity::measure(&record.request, data.len());
    capacity.check()?;
    Ok((record.request, capacity))
}
pub fn review(base: &World, data: &[u8]) -> Result<Plan> {
    let (request, capacity) = decode(base, data)?;
    let mut world = base.clone();
    let (skipped, meshes) = edit::execute(base, &mut world, &request)?;
    let faces = changes(world.faces.len(), |i| {
        base.faces.get(i) != Some(&world.faces[i])
    });
    let vertices = changes(world.points.len(), |i| {
        base.points.get(i) != Some(&world.points[i])
    });
    let sites = changes(base.places.len(), |i| {
        let (p, q) = (&base.places[i], &world.places[i]);
        p.at != q.at || p.yaw != q.yaw
    });
    ensure!(
        !faces.is_empty() || !vertices.is_empty() || !sites.is_empty(),
        "没有实际变化，请核对选区、条件和保护范围。跳过 {} 个面、{} 个顶点，原因 {:?}",
        skipped.faces,
        skipped.vertices,
        skipped.reasons
    );
    let bounds = bounds(
        faces
            .iter()
            .flat_map(|&i| world.faces[i].ids.map(|v| xy(world.points[v])))
            .chain(vertices.iter().map(|&i| xy(world.points[i])))
            .chain(
                vertices
                    .iter()
                    .filter_map(|&i| base.points.get(i).copied().map(xy)),
            )
            .chain(
                sites
                    .iter()
                    .flat_map(|&i| [base.places[i].at, world.places[i].at]),
            ),
    );
    let files: Vec<_> = base
        .changes(&world, &faces, &vertices, &sites)?
        .into_iter()
        .map(|f| f.path)
        .collect();
    let mut risk = risk::compare(base, &world, &request.routes)?;
    if !sites.is_empty() && !files.iter().any(|file| file.ends_with(".py")) {
        risk.note(
            "compiled_only",
            false,
            "未找到位置源码，只更新 parties.txt。重新编译可能覆盖改动".into(),
            None,
            vec![],
        );
    }
    Ok(Plan {
        world,
        revision: sha(data),
        capacity,
        request,
        skipped,
        meshes,
        faces,
        vertices,
        sites,
        bounds,
        risk,
        files,
    })
}
pub fn current(dir: &Path, w: &World) -> Result<Plan> {
    review(w, &read(dir)?.context("当前没有草稿")?)
}
fn parse(input: &str, base: &World) -> Result<Request> {
    check_size("请求", input.len() as u64)?;
    let value: Value = serde_json::from_str(input)?;
    if value.get("base").is_none() {
        return Ok(serde_json::from_value(value)?);
    }
    // ---- 明确指定旧草稿文件时只读取操作，按当前保护规则重新预演 ----
    let record: Record = serde_json::from_value(value)?;
    ensure!(
        record.base == base.fingerprint() || record.base == sha(base.raw.as_bytes()),
        "导入的草稿不属于当前地图版本"
    );
    Ok(record.request)
}
fn encode(base: &World, request: Request) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(&Record {
        base: base.fingerprint(),
        request,
    })?)
}
pub fn preview(base: &World, input: &str) -> Result<Plan> {
    review(base, &encode(base, parse(input, base)?)?)
}
pub fn submit(
    dir: &Path,
    input: &str,
    previous: Option<&str>,
    append: bool,
    dry: bool,
) -> Result<Plan> {
    let _lock = if dry { None } else { Some(storage::lock(dir)?) };
    let base = World::load(dir)?;
    let old = read(dir)?;
    let mut request = parse(input, &base)?;
    if !dry || append || previous.is_some() {
        ensure!(
            old.as_deref().map(sha).as_deref() == previous,
            "草稿已存在或版本已变。先 review，用 --replace 或 --append 指定所见 revision"
        );
    }
    if append {
        // ---- 先核对原稿版本和保护参数，合并后从原图完整预演一次 ----
        let (mut existing, _) = decode(&base, old.as_deref().context("没有可追加的草稿")?)?;
        ensure!(
            request.allow_protected == existing.allow_protected,
            "追加需显式沿用原方案的 allow_protected，不能改变保护规则"
        );
        ensure!(
            request.clearance == 0. || request.clearance == existing.clearance,
            "追加不能改变原草稿的保护距离"
        );
        existing.ops.append(&mut request.ops);
        existing.routes.append(&mut request.routes);
        request = existing;
    }
    let data = encode(&base, request)?;
    let plan = review(&base, &data)?;
    if !dry {
        storage::store(dir, &data, old.as_deref())?
    }
    Ok(plan)
}
// ---- 历史列表按需读取一页，不对每个版本重新生成整张地图 ----
#[derive(Serialize)]
pub struct Version {
    pub revision: String,
    pub archived_at: String,
    pub ops: usize,
    pub routes: usize,
    pub remesh: usize,
    pub last: String,
}
#[derive(Serialize)]
pub struct History {
    pub current: Option<String>,
    pub versions: Vec<Version>,
    pub next_offset: Option<usize>,
    pub unreadable: usize,
}
pub const HISTORY_PAGE: usize = 20;
pub fn history(dir: &Path, base: &World, offset: usize) -> Result<History> {
    let current = read(dir)?.as_deref().map(sha);
    let fingerprint = base.fingerprint();
    let mut entries = storage::versions(dir, &fingerprint)?;
    entries.retain(|(_, id)| Some(id) != current.as_ref());
    let next = offset.saturating_add(HISTORY_PAGE);
    let mut versions = Vec::new();
    let mut unreadable = 0;
    for (when, id) in entries.iter().skip(offset).take(HISTORY_PAGE) {
        let entry = storage::snapshot(dir, &fingerprint, id).and_then(|raw| decode(base, &raw));
        let Ok((q, capacity)) = entry else {
            unreadable += 1;
            continue;
        };
        versions.push(Version {
            revision: id.clone(),
            archived_at: chrono::DateTime::<chrono::Local>::from(*when)
                .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            ops: q.ops.len(),
            routes: q.routes.len(),
            remesh: capacity.patches(),
            last: q.ops.last().unwrap().label(base),
        });
    }
    Ok(History {
        current,
        versions,
        next_offset: (next < entries.len()).then_some(next),
        unreadable,
    })
}
pub fn historical(dir: &Path, base: &World, id: &str) -> Result<Plan> {
    review(base, &storage::snapshot(dir, &base.fingerprint(), id)?)
}
// ---- 未传当前版本只做预览。回退和追加持有同一把锁，绝不触碰游戏文件 ----
pub fn restore(dir: &Path, id: &str, replace: Option<&str>) -> Result<Plan> {
    let _guard = replace.map(|_| storage::lock(dir)).transpose()?;
    let base = World::load(dir)?;
    let data = storage::snapshot(dir, &base.fingerprint(), id)?;
    let plan = review(&base, &data)?;
    if let Some(expected) = replace {
        let old = read(dir)?.context("当前没有可替换的草稿")?;
        ensure!(sha(&old) == expected, "草稿已更新，请重新验收");
        ensure!(expected != id, "已经是当前版本");
        ensure!(
            World::load(dir)?.fingerprint() == base.fingerprint(),
            "原图已变化，请重新验收"
        );
        storage::store(dir, &data, Some(&old))?;
    }
    Ok(plan)
}
pub fn apply(dir: &Path, seen: &Plan) -> Result<PathBuf> {
    let _lock = storage::lock(dir)?;
    let data = read(dir)?.context("当前草稿已移除")?;
    ensure!(sha(&data) == seen.revision, "草稿已更新，请重新验收");
    let base = World::load(dir)?;
    let plan = review(&base, &data)?;
    ensure!(!plan.risk.blocked(), "草稿包含需要先解决的问题");
    let files = base.changes(&plan.world, &plan.faces, &plan.vertices, &plan.sites)?;
    if !plan.meshes.is_empty() {
        ensure!(
            plan.world.points == seen.world.points && plan.world.faces == seen.world.faces,
            "重建结果与验收时不一致，请重新预览"
        );
        if let Some(map) = files.iter().find(|f| f.path == crate::world::MAP) {
            let decoded = World::parse(String::from_utf8(map.new.clone())?)?;
            ensure!(
                decoded.points == plan.world.points && decoded.faces == plan.world.faces,
                "写回网格与预览不一致"
            );
        }
    }
    storage::commit(dir, &base, &files, &data)
}
