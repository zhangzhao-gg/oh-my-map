//! [INPUT]: parties.txt、中文名称、图标表和地点分类规则
//! [OUTPUT]: 活动地点、隐藏与禁用记录、编译文件中的精确数字区间
//! [POS]: world 的地点读取和字节保真回写，与 source 共同维护位置
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{ICONS, Inputs, NAMES, PARTIES, Patch, XY, rules::Config};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Town,
    Castle,
    Village,
    Fort,
    Bridge,
    #[default]
    Other,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Town => "城镇",
            Self::Castle => "城堡",
            Self::Village => "村庄",
            Self::Bridge => "桥梁",
            Self::Fort => "据点",
            Self::Other => "地点",
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub original_name: String,
    pub kind: Kind,
    pub at: XY,
    pub yaw: f64,
    pub flags: u64,
    pub icon: String,
    pub faction: i64,
    pub visible: bool,
    pub disabled: bool,
    pub fixed: bool,
    #[serde(skip)]
    positions: Vec<Range<usize>>,
    #[serde(skip)]
    bearing: Option<Range<usize>>,
    #[serde(skip)]
    consistent: bool,
}
// ---- 与 Warband 的 process_parties.py 保持相同的六位小数弧度格式 ----
#[allow(clippy::approx_constant)]
const RAD_PER_DEGREE: f64 = 3.1415926 / 180.;
fn bearing_text(degrees: f64) -> String {
    format!("{:.6}", degrees * RAD_PER_DEGREE)
}
fn degrees(radians: f64) -> f64 {
    let exact = radians / RAD_PER_DEGREE;
    let rounded = (exact * 1000.).round() / 1000.;
    if bearing_text(rounded) == bearing_text(exact) {
        rounded
    } else {
        exact
    }
}
impl Place {
    pub fn set_yaw(&mut self, angle: f64) {
        if bearing_text(angle) != bearing_text(self.yaw) {
            self.yaw = angle
        }
    }
    pub fn matches(&self, q: &str) -> bool {
        [&self.name, &self.id, &self.original_name]
            .iter()
            .any(|s| s.to_lowercase().contains(q))
    }
    pub fn patch(&self, next: &Self) -> Result<Vec<Patch>> {
        ensure!(
            self.fixed && self.visible && !self.disabled,
            "{} 不是启用的固定地点",
            self.id
        );
        ensure!(
            self.consistent,
            "{} 的三组初始坐标不一致，请先核对源码",
            self.id
        );
        let mut edits = vec![];
        if next.at != self.at {
            for (i, range) in self.positions.iter().enumerate() {
                if self.at[i % 2] != next.at[i % 2] {
                    edits.push((range.clone(), format!("{:.6}", next.at[i % 2])))
                }
            }
        }
        if next.yaw != self.yaw {
            let range = self.bearing.clone().context("地点缺少方向记录")?;
            edits.push((range, bearing_text(next.yaw)));
        }
        Ok(edits)
    }
}
fn kind(id: &str, icon: &str, config: &Config) -> Kind {
    if let Some(k) = config.kinds.get(id) {
        return *k;
    }
    let code = id.trim_start_matches("p_").split('_').next().unwrap_or("");
    match code {
        "bridge" => Kind::Bridge,
        "town" => Kind::Town,
        "castle" => Kind::Castle,
        "village" => Kind::Village,
        "fort" => Kind::Fort,
        _ if icon.contains("bridge") => Kind::Bridge,
        _ => Kind::Other,
    }
}
fn icons(raw: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(raw);
    text.lines()
        .skip(2)
        .filter_map(|l| {
            let mut cols = l.split_whitespace();
            let name = cols.next()?;
            if name.parse::<i64>().is_ok() || cols.clone().count() < 4 {
                return None;
            }
            Some(name.to_ascii_lowercase())
        })
        .collect()
}
fn name(id: &str, raw: &str, names: &HashMap<&str, &str>, kind: Kind) -> String {
    let translated = names
        .get(id)
        .map(|s| s.replace(' ', ""))
        .filter(|s| !s.is_empty());
    let text = translated.unwrap_or_else(|| raw.replace('_', " "));
    match text.strip_prefix("{!}") {
        Some(n) if kind == Kind::Bridge => format!("桥 {n}"),
        Some(n) => n.to_owned(),
        None => text,
    }
}
fn read_num(token: &[u8]) -> Result<f64> {
    let n = std::str::from_utf8(token)?.parse::<f64>()?;
    ensure!(n.is_finite() && n.abs() < 1e8, "地点数值无效");
    Ok(n)
}
fn tokens(line: &[u8]) -> Vec<&[u8]> {
    line.split(u8::is_ascii_whitespace)
        .filter(|w| !w.is_empty())
        .collect()
}
fn range(base: &[u8], token: &[u8]) -> Range<usize> {
    let i = token.as_ptr() as usize - base.as_ptr() as usize;
    i..i + token.len()
}
fn record(
    raw: &[u8],
    r: &[&[u8]],
    bearing: Option<&[u8]>,
    labels: &HashMap<&str, &str>,
    icons: &[String],
    config: &Config,
) -> Result<Place> {
    ensure!(r.len() >= 22, "地点字段不完整");
    let id = std::str::from_utf8(r[3])?.to_ascii_lowercase();
    let flags = std::str::from_utf8(r[5])?.parse::<u64>()?;
    let icon = icons
        .get((flags & 255) as usize)
        .cloned()
        .unwrap_or_default();
    let kind = kind(&id, &icon, config);
    let original_name = String::from_utf8_lossy(r[4]).into_owned();
    let name = name(&id, &original_name, labels, kind);
    let at = [read_num(r[18])?, read_num(r[19])?];
    let coords = r[14..20]
        .iter()
        .map(|t| read_num(t))
        .collect::<Result<Vec<_>>>()?;
    let consistent = coords.chunks_exact(2).all(|pair| pair == at);
    let disabled = flags & 0x100 != 0 || r[0] == b"0";
    let fixed = flags & 0x400 != 0;
    let visible = !disabled
        && ((fixed && flags & 0x4000 != 0)
            || kind != Kind::Other
            || config.kinds.contains_key(&id));
    let yaw = degrees(bearing.map(read_num).transpose()?.unwrap_or(0.));
    Ok(Place {
        id,
        name,
        original_name,
        kind,
        at,
        flags,
        icon,
        yaw,
        disabled,
        visible,
        fixed,
        faction: std::str::from_utf8(r[8])?.parse()?,
        consistent,
        positions: r[14..20].iter().map(|s| range(raw, s)).collect(),
        bearing: bearing.map(|b| range(raw, b)),
    })
}
pub fn read(inputs: &Inputs, config: &Config) -> Result<(Vec<Place>, Vec<Place>)> {
    let Some(raw) = inputs.get(PARTIES) else {
        return Ok((vec![], vec![]));
    };
    let cn = String::from_utf8_lossy(inputs.bytes(NAMES));
    let names = cn
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| line.split_once('|'))
        .collect::<HashMap<_, _>>();
    let icons = icons(inputs.bytes(ICONS));
    let lines: Vec<_> = raw
        .split(|b| *b == b'\n')
        .filter(|l| !l.iter().all(u8::is_ascii_whitespace))
        .collect();
    let header = lines.first().context("parties.txt 为空")?;
    ensure!(
        String::from_utf8_lossy(header)
            .trim_start_matches('\u{feff}')
            .trim()
            == "partiesfile version 1",
        "仅支持 partiesfile version 1"
    );
    let count = lines
        .get(1)
        .and_then(|l| tokens(l).first().copied())
        .context("地点数量缺失")?;
    let count = std::str::from_utf8(count)?.parse::<usize>()?;
    let mut places = vec![];
    let mut hidden = vec![];
    let mut seen = HashSet::new();
    let mut iter = lines[2..].iter().peekable();
    while let Some(line) = iter.next() {
        let row = tokens(line);
        if row.len() == 1 && row[0] == b"0" {
            continue;
        }
        let bearing = iter.peek().and_then(|next| {
            let n = tokens(next);
            (n.len() == 1).then(|| n[0])
        });
        if bearing.is_some() {
            iter.next();
        }
        let place = record(raw, &row, bearing, &names, &icons, config)
            .with_context(|| format!("parties.txt 第 {} 条", places.len() + hidden.len()))?;
        ensure!(seen.insert(place.id.clone()), "重复的地点 ID {}", place.id);
        if place.visible {
            places.push(place)
        } else {
            hidden.push(place)
        }
    }
    ensure!(
        count == places.len() + hidden.len(),
        "parties.txt 声明的地点数与记录不符"
    );
    Ok((places, hidden))
}
