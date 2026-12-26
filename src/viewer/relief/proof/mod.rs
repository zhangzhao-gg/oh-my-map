//! [INPUT]: 原图、一份候选或已保存草稿，以及出图范围
//! [OUTPUT]: 三组同机位 PNG、本地拖动对照页和机器可读的改动及检查结果
//! [POS]: 只读验收，独占新目录发布，出图不会改写草稿或 MOD
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod details;
#[cfg(test)]
mod tests;
use super::{
    export::{Options, Session, parent, stage_png},
    render::View,
};
use crate::{
    analysis::{self, risk},
    draft::{self, Plan},
    world::World,
};
use anyhow::{Context, Result, ensure};
use eframe::egui::ColorImage;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(clap::Args)]
pub struct Proof {
    /// 试算独立请求，不保存到当前草稿
    #[arg(long, conflicts_with = "draft")]
    request: Option<String>,
    #[command(flatten)]
    options: Options,
    /// 新目录，写入对照页、六张 PNG 和 report.json
    #[arg(long)]
    out: PathBuf,
}
impl Proof {
    pub fn run(&self, dir: &Path, base: &World, saved: bool) -> Result<Value> {
        ensure!(
            saved != self.request.is_some(),
            "请指定 --draft 或 --request，二选一"
        );
        ensure!(!self.out.try_exists()?, "--out 需要尚不存在的新目录");
        let folder = parent(&self.out);
        ensure!(folder.is_dir(), "--out 的上级目录不存在");
        let plan = match &self.request {
            Some(r) => draft::preview(base, &crate::request_text(r)?)?,
            None => draft::current(dir, base)?,
        };
        let mut report = plan.summary();
        report["source"] = json!(if saved { "draft" } else { "proposal" });
        report["out"] = json!(self.out);
        report["index"] = json!(self.out.join("index.html"));
        report["report"] = json!(self.out.join("report.json"));
        report["checks"] = checks(base, &plan)?;
        report["writes_module"] = json!(false);
        let mut batch = Batch::default();
        self.compare(dir, base, &plan, &mut batch, &mut report)?;
        let html = comparison_page(&report);
        batch.text(folder, "report.json", &serde_json::to_vec_pretty(&report)?)?;
        batch.text(folder, "index.html", html.as_bytes())?;
        batch.publish(&self.out)?;
        // ---- 终端留给 Agent 紧凑的决策信息，完整请求和原图问题留在报告里 ----
        report.as_object_mut().unwrap().remove("request");
        report["checks"].as_object_mut().unwrap().remove("baseline");
        Ok(report)
    }

    fn compare(
        &self,
        dir: &Path,
        base: &World,
        plan: &Plan,
        batch: &mut Batch,
        report: &mut Value,
    ) -> Result<()> {
        let view = self.options.view(base, Some(plan))?;
        let top = View {
            yaw: 0.,
            tilt: 0.,
            ..view
        };
        let wire = View {
            wire: true,
            terrain_only: true,
            ..top
        };
        let cameras = [("perspective", view), ("top", top), ("wire", wire)];
        let folder = parent(&self.out);
        let mut session = Session::new(dir, crate::game_dir(), base, view, self.options.backend)?;
        let mut original = session.prepare(base);
        let mut images = Vec::new();
        for (key, camera) in cameras {
            let (image, _) = original.draw(camera)?;
            batch.png(folder, format!("{key}-before.png"), &image)?;
            images.push(image);
        }
        report["rendering"]["before"] = original.info;
        let mut candidate = session.prepare(&plan.world);
        let mut pairs = Vec::new();
        for ((key, camera), before) in cameras.into_iter().zip(images) {
            let (after, _) = candidate.draw(camera)?;
            batch.png(folder, format!("{key}-after.png"), &after)?;
            let changed = changed_pixels(&before, &after);
            pairs.push(
                json!({"kind":key,"view":camera,"before":format!("{key}-before.png"),
                "after":format!("{key}-after.png"),"pixels_changed":changed,
                "pixels_total":before.pixels.len(),"threshold_rgb":8}),
            );
        }
        report["rendering"]["after"] = candidate.info;
        report["images"] = json!(pairs);
        Ok(())
    }
}

fn changed_pixels(before: &ColorImage, after: &ColorImage) -> usize {
    before
        .pixels
        .iter()
        .zip(&after.pixels)
        .filter(|(a, b)| {
            a.to_array()[..3]
                .iter()
                .zip(b.to_array())
                .any(|(&x, y)| x.abs_diff(y) >= 8)
        })
        .count()
}

// ---- 与正式写入使用相同的风险判断，补充原路线长度和变化区域最大坡度 ----
fn checks(base: &World, plan: &Plan) -> Result<Value> {
    let mut routes = Vec::new();
    for after in &plan.risk.routes {
        let before = after.query.compute(base)?;
        let delta = (before.reachable && after.reachable).then_some(after.length - before.length);
        routes.push(
            json!({"query":after.query,"reachable_before":before.reachable,
            "reachable_after":after.reachable,"distance_delta":delta,
            "distance_before":before.reachable.then_some(before.length),
            "distance_after":after.reachable.then_some(after.length)}),
        );
    }
    let w = &plan.world;
    let mut affected = 0;
    let mut steep = 0;
    let mut peak = None::<(usize, f64)>;
    for (i, f) in w.faces.iter().enumerate() {
        if base.faces.get(i) == Some(f)
            && f.ids
                .iter()
                .all(|&j| base.points.get(j) == Some(&w.points[j]))
        {
            continue;
        }
        let grade = analysis::slope(w, i);
        affected += 1;
        steep += usize::from(grade > 45.);
        if peak.is_none_or(|(_, g)| grade > g) {
            peak = Some((i, grade));
        }
    }
    Ok(
        json!({"baseline":risk::validate(base),"route_comparison":routes,"model":analysis::MODEL,
        "affected_faces":affected,"over_45_degrees":steep,
        "steepest":peak.map(|(i,g)|json!({"id":i,"at":w.grid.centers[i],"degrees":g})),
        "blocking":plan.risk.findings.iter().filter(|f|f.blocking).count()}),
    )
}

fn comparison_page(report: &Value) -> String {
    let version = report["revision"].as_str().unwrap_or_default();
    let n = report["findings"].as_array().map_or(0, Vec::len);
    let status = if report["blocked"] == true {
        "有阻断项，需修改"
    } else {
        "未发现阻断项"
    };
    let label = if report["source"] == "draft" {
        "草稿"
    } else {
        "候选"
    };
    let device = if report["rendering"]["after"]["backend"] == "gpu" {
        "GPU"
    } else {
        "软件地形"
    };
    let trees = report["rendering"]["after"]["assets"]["forest"]["instances"]
        .as_u64()
        .unwrap_or_default();
    let detail = if trees > 0 {
        format!(" · 树木约 {trees} 棵")
    } else {
        String::new()
    };
    include_str!("compare.html")
        .replace("{{label}}", label)
        .replace("{{status}}", status)
        .replace("{{version}}", &version.chars().take(10).collect::<String>())
        .replace("{{device}}", &format!("{device}{detail}"))
        .replace("{{count}}", &n.to_string())
        .replace("{{vertices}}", &report["vertices"].to_string())
        .replace("{{faces}}", &report["faces"].to_string())
        .replace(
            "{{sites}}",
            &report["places"].as_array().map_or(0, Vec::len).to_string(),
        )
        .replace("{{details}}", &details::render(report))
}

// ---- 图片和报告先独立完成，用户已有的目录、同名文件和草稿全部保留 ----
#[derive(Default)]
struct Batch(Vec<(String, NamedTempFile)>);
impl Batch {
    fn png(&mut self, folder: &Path, name: String, image: &ColorImage) -> Result<()> {
        self.0.push((name, stage_png(folder, image)?));
        Ok(())
    }
    fn text(&mut self, folder: &Path, name: &str, data: &[u8]) -> Result<()> {
        let mut file = NamedTempFile::new_in(folder)?;
        file.write_all(data)?;
        self.0.push((name.to_owned(), file));
        Ok(())
    }
    fn publish(self, dir: &Path) -> Result<()> {
        fs::create_dir(dir).context("创建验收目录失败，请指定未占用的新路径")?;
        let mut paths = vec![];
        for (name, file) in self.0 {
            let path = dir.join(name);
            if let Err(e) = file.persist_noclobber(&path) {
                for path in paths {
                    let _ = fs::remove_file(path);
                }
                let _ = fs::remove_dir(dir);
                return Err(e).context("验收文件未能全部保存");
            }
            paths.push(path);
        }
        Ok(())
    }
}
