//! [INPUT]: MOD Resource 中未注册的独立材质 BRF
//! [OUTPUT]: 唯一匹配的材质名、底色、渲染标志和来源文件
//! [POS]: 注册材质始终优先。不能完整验证的包不参与预览补全
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use openbrf_studio::Catalog;
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Default)]
pub(super) struct Loose(BTreeMap<String, Option<Material>>);

pub(super) struct Material {
    pub texture: String,
    pub file: String,
    pub flags: u32,
}

fn number(data: &mut &[u8]) -> Option<u32> {
    let (n, rest) = data.split_at_checked(4)?;
    *data = rest;
    Some(u32::from_le_bytes(n.try_into().ok()?))
}

fn text<'a>(data: &mut &'a [u8]) -> Option<&'a str> {
    let n = number(data)? as usize;
    let (value, rest) = data.split_at_checked(n)?;
    *data = rest;
    std::str::from_utf8(value).ok()
}

// ---- 仅接受完整的 material 区段，忽略混合档案，不猜测贴图文件名 ----
fn materials(mut data: &[u8]) -> Option<Vec<(&str, &str, u32)>> {
    let mut first = text(&mut data)?.trim();
    if first == "rfver" && number(&mut data)? == 1 {
        first = text(&mut data)?.trim();
    }
    if first != "material" {
        return None;
    }
    let mut result = vec![];
    for _ in 0..number(&mut data)? {
        let name = text(&mut data)?;
        let flags = number(&mut data)?;
        text(&mut data)?;
        let color = text(&mut data)?;
        for _ in 0..4 {
            text(&mut data)?;
        }
        data = data.get(16..)?;
        result.push((name, color, flags));
    }
    (text(&mut data)? == "end" && data.is_empty()).then_some(result)
}

impl Loose {
    pub fn read(dir: &Path, cat: &Catalog) -> Self {
        let mut found = Self::default();
        let Ok(files) = fs::read_dir(dir.join("Resource")) else {
            return found;
        };
        for entry in files.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            let key = file.to_ascii_lowercase();
            if !key.ends_with(".brf")
                || !key.contains("mater")
                || cat
                    .summary
                    .archives
                    .iter()
                    .any(|a| a.origin == "mod" && a.file.eq_ignore_ascii_case(&file))
                || !entry.file_type().is_ok_and(|t| t.is_file())
                || !entry.metadata().is_ok_and(|m| m.len() <= 8 * 1024 * 1024)
            {
                continue;
            }
            let Ok(bytes) = fs::read(entry.path()) else {
                continue;
            };
            let Some(pairs) = materials(&bytes) else {
                continue;
            };
            for (name, texture, flags) in pairs {
                found
                    .0
                    .entry(name.to_ascii_lowercase())
                    .and_modify(|it| *it = None)
                    .or_insert_with(|| {
                        Some(Material {
                            texture: texture.to_owned(),
                            file: file.clone(),
                            flags,
                        })
                    });
            }
        }
        found
    }

    pub fn get(&self, name: &str) -> Option<&Material> {
        self.0.get(&name.to_ascii_lowercase())?.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_standalone_material_archives_are_used() {
        let mut bytes = b"\x08\0\0\0material\x01\0\0\0\x03\0\0\0oak".to_vec();
        bytes.extend([0; 8]);
        bytes.extend(b"\x05\0\0\0barks");
        bytes.extend([0; 32]);
        bytes.extend(b"\x03\0\0\0end");
        assert_eq!(materials(&bytes).unwrap(), [("oak", "barks", 0)]);
        for i in 0..bytes.len() {
            assert!(materials(&bytes[..i]).is_none());
        }
        bytes.push(0);
        assert!(materials(&bytes).is_none());
    }
}
