//! [INPUT]: module_parties.py 原始字节、战团地点标识转换规则、原始和目标地点
//! [OUTPUT]: 静态坐标和角度的局部替换，保留注释、编码和换行
//! [POS]: 只解析 parties 列表的数字字面量，不导入 Python 模块
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{Patch, Place};
use anyhow::{Context, Result, bail, ensure};
use std::{collections::BTreeMap, ops::Range};

type Span = Range<usize>;
fn quote(src: &[u8], start: usize) -> Result<usize> {
    let q = src[start];
    let count = if src[start..].starts_with(&[q; 3]) {
        3
    } else {
        1
    };
    let mut i = start + count;
    while i < src.len() {
        if src[i] == b'\\' {
            i += 2;
            continue;
        }
        if src[i..].starts_with(&src[start..start + count]) {
            return Ok(i + count);
        }
        i += 1
    }
    bail!("源码字符串未闭合")
}
fn tokens(src: &[u8]) -> Result<Vec<Span>> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let start = i;
        match src[i] {
            b'#' => {
                while i < src.len() && src[i] != b'\n' {
                    i += 1
                }
                continue;
            }
            b if b.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'\'' | b'"' => i = quote(src, i)?,
            b if word(b) => {
                while i < src.len() && word(src[i]) {
                    i += 1
                }
            }
            _ => i += 1,
        }
        result.push(start..i)
    }
    Ok(result)
}
fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.')
}
fn fields<'a>(src: &[u8], tokens: &'a [Span], close: u8) -> Result<Vec<&'a [Span]>> {
    let mut depth = 0;
    let mut start = 0;
    let mut result = vec![];
    for (i, t) in tokens.iter().enumerate() {
        let b = src[t.start];
        if depth == 0 && (b == b',' || b == close) {
            if start < i {
                result.push(&tokens[start..i]);
            }
            if b == close {
                return Ok(result);
            }
            start = i + 1;
        }
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                ensure!(depth > 0, "源码括号不匹配");
                depth -= 1
            }
            _ => {}
        }
    }
    bail!("源码列表未闭合")
}
fn row_id<'a>(src: &'a [u8], row: &[Span]) -> Option<&'a str> {
    if row.len() < 3 || src[row[0].start] != b'(' || src[row[2].start] != b',' {
        return None;
    }
    let id = &src[row[1].clone()];
    if id.len() < 2 || !matches!(id[0], b'\'' | b'"') {
        return None;
    }
    std::str::from_utf8(&id[1..id.len() - 1]).ok()
}
// ---- 对齐 process_common.py 中 convert_to_identifier 的 ASCII 转换 ----
fn identifier(id: &str) -> String {
    id.chars()
        .filter_map(|c| match c {
            ',' | '|' => None,
            ' ' | '\'' | '`' | '(' | ')' | '-' | '\t' => Some('_'),
            _ => Some(c.to_ascii_lowercase()),
        })
        .collect()
}
fn literal(src: &[u8], t: &[Span]) -> Result<(Span, f64)> {
    let (sign, n) = match t {
        [n] => (1., n),
        [s, n] if src[s.start] == b'-' => (-1., n),
        [s, n] if src[s.start] == b'+' => (1., n),
        _ => bail!("坐标或朝向使用了表达式，无法安全改写"),
    };
    let n = std::str::from_utf8(&src[n.clone()])?;
    ensure!(
        !(n.len() > 1 && n.starts_with('0') && n.bytes().all(|c| c.is_ascii_digit())),
        "不改写可能为八进制的整数"
    );
    let span = t[0].start..t.last().unwrap().end;
    ensure!(!src[span.clone()].contains(&b'#'), "不能替换含注释的数字");
    Ok((span, sign * n.parse::<f64>()?))
}
fn tuple<'a>(src: &[u8], row: &'a [Span]) -> Result<Vec<&'a [Span]>> {
    ensure!(
        row.len() >= 2 && src[row[0].start] == b'(' && src[row.last().unwrap().start] == b')',
        "仅支持静态元组"
    );
    let mut depth = 0;
    for t in &row[..row.len() - 1] {
        match src[t.start] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ => {}
        }
        ensure!(depth > 0, "不改写拼接或动态元组");
    }
    fields(src, &row[1..], b')')
}
fn patch(src: &[u8], row: &[Span], old: &Place, new: &Place) -> Result<Vec<Patch>> {
    let f = tuple(src, row)?;
    ensure!(
        (11..=12).contains(&f.len()) && src[row.last().unwrap().start] == b')',
        "地点格式无法静态识别"
    );
    let pos = f[9];
    ensure!(
        pos.len() >= 5 && src[pos[0].start] == b'(' && src[pos.last().unwrap().start] == b')',
        "仅支持静态坐标对"
    );
    let coords = tuple(src, pos)?;
    ensure!(coords.len() == 2, "需要一对坐标");
    let mut out = vec![];
    for (i, c) in coords.into_iter().enumerate() {
        let (range, value) = literal(src, c)?;
        ensure!(
            (value - old.at[i]).abs() < 1e-6,
            "源码与 parties.txt 坐标不一致，请先核对"
        );
        if old.at[i] != new.at[i] {
            out.push((range, new.at[i].to_string()))
        }
    }
    let angle = if f.len() == 12 {
        Some(literal(src, f[11])?)
    } else {
        None
    };
    let before = angle.as_ref().map_or(0., |a| a.1);
    ensure!(
        (before - old.yaw).abs() < 0.001,
        "源码与 parties.txt 朝向不一致，请先核对"
    );
    if old.yaw != new.yaw {
        match angle {
            Some((range, _)) => out.push((range, new.yaw.to_string())),
            None => {
                let i = f[10].last().context("地点成员字段缺失")?.end;
                out.push((i..i, format!(", {}", new.yaw)))
            }
        }
    }
    Ok(out)
}
pub fn patches(src: &[u8], moved: &[(&Place, &Place)]) -> Result<Vec<Patch>> {
    let ts = tokens(src)?;
    let mut starts = ts.windows(3).enumerate().filter(|(_, t)| {
        &src[t[0].clone()] == b"parties" && &src[t[1].clone()] == b"=" && &src[t[2].clone()] == b"["
    });
    let (i, _) = starts.next().context("未找到静态 parties 列表")?;
    ensure!(starts.next().is_none(), "存在多个 parties 列表");
    let rows = fields(src, &ts[i + 3..], b']')?;
    let mut index = BTreeMap::<_, Vec<_>>::new();
    for row in rows {
        if let Some(id) = row_id(src, row) {
            index.entry(identifier(id)).or_default().push(row);
        }
    }
    let mut edits = vec![];
    for &(old, new) in moved {
        let id = old
            .id
            .strip_prefix("p_")
            .unwrap_or(&old.id)
            .to_ascii_lowercase();
        let rows = index
            .get(&id)
            .with_context(|| format!("未在源码找到 {}", old.id))?;
        let [row] = rows.as_slice() else {
            bail!("源码地点 {} 不唯一", old.id)
        };
        edits.extend(
            patch(src, row, old, new).with_context(|| format!("核对 {} 的源码失败", old.id))?,
        );
    }
    Ok(edits)
}
