//! [INPUT]: 控制线上的绝对高程、坡面宽度、河道分段宽度、局部基面与拼接边
//! [OUTPUT]: 随山脊和谷底变化的高度场、河道水面高程、三角面地形号
//! [POS]: 只改变 Z 和明确要求重算的地表，不自行决定通行规则
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{sample::Layout, *};

fn nearest(p: XY, a: Point, b: Point) -> (f64, f64, f64) {
    let (u, v) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * u + (p[1] - a[1]) * v) / (u * u + v * v)).clamp(0., 1.);
    (
        dist(p, [a[0] + t * u, a[1] + t * v]),
        a[2] + t * (b[2] - a[2]),
        t,
    )
}
fn influence(p: XY, line: &Line) -> (f64, f64, Option<f64>) {
    let (i, (d, h, t)) = line
        .path
        .windows(2)
        .map(|seg| nearest(p, seg[0], seg[1]))
        .enumerate()
        .min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0))
        .unwrap();
    let width = line
        .width
        .as_ref()
        .map(|w| w.at(i) + (w.at(i + 1) - w.at(i)) * t);
    (d, h, width)
}

// ---- 山脊保留折面，谷底平缓；两条线之间按相对距离加权 ----
fn surface(s: &Spec, p: XY, old: f64, border: f64) -> f64 {
    let base = s.base.unwrap_or(old);
    let mut weighted = 0.2 * base;
    let mut total = 0.2;
    let mut nearest = f64::INFINITY;
    for line in &s.lines {
        if line.kind == Kind::Edge {
            continue;
        }
        let (d, h, width) = influence(p, line);
        let u = if line.kind == Kind::River {
            (d - 0.5 * width.unwrap()).max(0.) / (2. * s.spacing)
        } else {
            d / width.unwrap_or(5. * s.spacing)
        };
        if u >= 1. {
            continue;
        }
        nearest = nearest.min(d);
        let weight = ((1. - u) / u.max(1e-8)).powi(2);
        let target = match line.kind {
            Kind::Ridge => h + (base - h) * u,
            Kind::Valley | Kind::River => h,
            Kind::Edge => unreachable!(),
        };
        weighted += weight * target;
        total += weight;
    }
    if total == 0.2 && s.base.is_none() {
        return old;
    }
    let fade = s.blend.unwrap_or(2. * s.spacing).min(border + nearest);
    old + (weighted / total - old) * (1. - geo::weight(border, fade))
}

pub(super) fn sculpt(
    w: &World,
    s: &Spec,
    p: &Patch,
    m: &mut Layout,
    channels: &[Channel],
) -> Result<()> {
    for &id in &m.nodes {
        let v = &mut m.points[id];
        if let Some(level) = channels.iter().find_map(|c| c.level(xy(*v))) {
            ensure!(
                m.pins.get(&id).is_none_or(|&z| (z - level).abs() < 1e-6),
                "河道与控制点 {:?} 高度冲突",
                xy(*v)
            );
            v[2] = level;
            continue;
        }
        if let Some(&z) = m.pins.get(&id) {
            v[2] = z;
            continue;
        }
        let at = xy(*v);
        let value = surface(s, at, v[2], p.distance(w, at));
        ensure!(value.abs() <= 1e7, "顶点 #{id} 高度超出范围");
        v[2] = value;
    }
    Ok(())
}

pub(super) fn cover(s: &Spec, old: u32, z: f64) -> u32 {
    let Some(c) = &s.cover else { return old };
    c.bands
        .iter()
        .rev()
        .find(|b| z >= b.above)
        .map_or(c.ground, |b| b.terrain)
}
