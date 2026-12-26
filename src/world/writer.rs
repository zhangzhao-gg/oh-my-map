//! [INPUT]: 已解析的原始文本、变更编号、重建后的三角面和顶点
//! [OUTPUT]: 保留 BOM、行尾、空白、标记和未改动记录的 map.txt
//! [POS]: world 的局部序列化器，不接触磁盘
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{Patch, World, replace};
use anyhow::{Result, ensure};
use std::{fmt::Write, ops::Range};

fn span(raw: &str, word: &str) -> Range<usize> {
    let start = word.as_ptr() as usize - raw.as_ptr() as usize;
    start..start + word.len()
}

fn row<'a>(raw: &'a str, at: usize) -> impl Iterator<Item = Range<usize>> + 'a {
    let start = raw[..at].rfind('\n').map_or(0, |i| i + 1);
    raw[start..]
        .lines()
        .next()
        .unwrap()
        .split_ascii_whitespace()
        .map(|s| span(raw, s))
}

// ---- 新记录插在相应表尾，未改变的数字连原有有效位数一并保留 ----
fn extend(w: &World, next: &World, edits: &mut Vec<Patch>) -> Result<()> {
    let raw = &w.raw;
    let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let end = w.heights.last().unwrap().end;
    if w.points.len() != next.points.len() {
        let n = raw
            .trim_start_matches('\u{feff}')
            .split_ascii_whitespace()
            .next()
            .unwrap();
        edits.push((span(raw, n), next.points.len().to_string()));
        let mut extra = String::new();
        for [x, y, z] in &next.points[w.points.len()..] {
            write!(extra, "{eol}{x} {y} {z}")?;
        }
        edits.push((end..end, extra));
    }
    if w.faces.len() != next.faces.len() {
        let n = raw[end..].split_ascii_whitespace().next().unwrap();
        edits.push((span(raw, n), next.faces.len().to_string()));
        let mut extra = String::new();
        for f in &next.faces[w.faces.len()..] {
            let [a, b, c] = f.ids;
            write!(extra, "{eol}  {} {} 3 {a} {b} {c}", f.terrain, f.flags)?;
        }
        let tail = raw.trim_end().len();
        edits.push((tail..tail, extra));
    }
    Ok(())
}

pub(super) fn encode(
    w: &World,
    next: &World,
    faces: &[usize],
    vertices: &[usize],
) -> Result<Vec<u8>> {
    ensure!(
        next.faces.len() >= w.faces.len() && next.points.len() >= w.points.len(),
        "不能删除外部引用的地图记录"
    );
    let mut edits = Vec::new();
    for &i in vertices.iter().filter(|&&i| i < w.points.len()) {
        let (a, b) = (w.points[i], next.points[i]);
        if a[..2] == b[..2] {
            edits.push((w.heights[i].clone(), b[2].to_string()));
            continue;
        }
        for (j, r) in row(&w.raw, w.heights[i].start).enumerate() {
            if a[j] != b[j] {
                edits.push((r, b[j].to_string()));
            }
        }
    }
    for &i in faces.iter().filter(|&&i| i < w.faces.len()) {
        let (a, b) = (&w.faces[i], &next.faces[i]);
        ensure!(a.flags == b.flags, "面 #{i} 标记发生变化");
        if a.terrain != b.terrain {
            edits.push((w.types[i].clone(), b.terrain.to_string()));
        }
        if a.ids != b.ids {
            for (j, r) in row(&w.raw, w.types[i].start).skip(3).enumerate() {
                if a.ids[j] != b.ids[j] {
                    edits.push((r, b.ids[j].to_string()));
                }
            }
        }
    }
    extend(w, next, &mut edits)?;
    replace(w.raw.as_bytes(), edits)
}
