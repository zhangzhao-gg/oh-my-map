//! [INPUT]: 已复核的草稿字节、原始文件及其替换内容
//! [OUTPUT]: 当前草稿、按原图分组的历史快照、读取、写入前备份和失败时的恢复
//! [POS]: 唯一允许落盘的地图模块，逐个文件在同目录原子替换
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use crate::world::{Change, World};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const DRAFT: &str = "draft.json";

fn root(dir: &Path) -> Result<PathBuf> {
    let p = dir.join(".oh-my-map");
    ensure!(!p.is_symlink(), "不支持草稿目录软链接");
    Ok(p)
}
fn pending(dir: &Path) -> Result<Option<PathBuf>> {
    let p = root(dir)?.join(DRAFT);
    ensure!(!p.is_symlink(), "不支持草稿软链接");
    if !p.try_exists()? {
        return Ok(None);
    }
    let meta = p.metadata()?;
    ensure!(meta.is_file(), "草稿路径应为普通文件");
    super::check_size("草稿", meta.len())?;
    Ok(Some(p))
}
pub fn has_draft(dir: &Path) -> Result<bool> {
    Ok(pending(dir)?.is_some())
}
pub fn read(dir: &Path) -> Result<Option<Vec<u8>>> {
    Ok(pending(dir)?.map(fs::read).transpose()?)
}
pub(super) fn lock(dir: &Path) -> Result<File> {
    let root = root(dir)?;
    fs::create_dir_all(&root)?;
    let path = root.join("lock");
    ensure!(!path.is_symlink(), "不支持锁文件软链接");
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.try_lock().context("正在保存或应用，请稍后重试")?;
    Ok(file)
}
fn stage(path: &Path, data: &[u8]) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(path.parent().context("缺少上级目录")?)?;
    file.write_all(data)?;
    if path.try_exists()? {
        file.as_file()
            .set_permissions(path.metadata()?.permissions())?
    }
    file.as_file().sync_all()?;
    Ok(file)
}
pub(super) fn store(dir: &Path, data: &[u8], old: Option<&[u8]>) -> Result<()> {
    let path = root(dir)?.join(DRAFT);
    let temp = stage(&path, data)?;
    ensure!(
        read(dir)?.as_deref() == old,
        "当前草稿已有变化，请重新 review"
    );

    if let Some(previous) = old.filter(|bytes| *bytes != data) {
        archive(dir, previous)?;
        ensure!(
            read(dir)?.as_deref() == old,
            "归档期间草稿已变化，请重新 review"
        );
    }
    temp.persist(path)?;
    Ok(())
}

// ---- 保留被替换的原始字节。相同内容只保留一份，版本号直接使用草稿摘要 ----
fn valid_id(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn folder(dir: &Path, base: &str) -> Result<PathBuf> {
    ensure!(valid_id(base), "原图版本号无效");
    let parent = root(dir)?.join("history");
    ensure!(!parent.is_symlink(), "不支持历史目录软链接");
    let folder = parent.join(&base[..16]);
    ensure!(!folder.is_symlink(), "不支持历史分组软链接");
    Ok(folder)
}
fn archive(dir: &Path, data: &[u8]) -> Result<()> {
    // ---- 旧文件损坏时仍保存原文，只有匹配原图的合法版本会出现在列表中 ----
    let base = serde_json::from_slice::<super::Record>(data)
        .ok()
        .map(|r| r.base)
        .filter(|id| valid_id(id))
        .unwrap_or_else(|| "0".repeat(64));
    let path = folder(dir, &base)?.join(format!("{}.json", super::sha(data)));
    ensure!(!path.is_symlink(), "不支持历史文件软链接");
    fs::create_dir_all(path.parent().unwrap())?;
    stage(&path, data)?.persist(&path)?;
    Ok(())
}
pub(super) fn snapshot(dir: &Path, base: &str, id: &str) -> Result<Vec<u8>> {
    ensure!(valid_id(id), "请提供完整历史版本号");
    let path = folder(dir, base)?.join(format!("{id}.json"));
    let meta = path
        .symlink_metadata()
        .context("找不到与原图匹配的历史版本")?;
    ensure!(meta.is_file(), "历史记录应为普通文件");
    super::check_size("历史记录", meta.len())?;
    let data = fs::read(path)?;
    ensure!(super::sha(&data) == id, "历史记录已损坏");
    Ok(data)
}
pub(super) fn versions(dir: &Path, base: &str) -> Result<Vec<(std::time::SystemTime, String)>> {
    let path = folder(dir, base)?;
    if !path.try_exists()? {
        return Ok(vec![]);
    }
    let mut entries = vec![];
    for entry in fs::read_dir(path)? {
        let file = entry?;
        let name = file.file_name();
        if let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".json"))
            && valid_id(id)
            && file.file_type()?.is_file()
        {
            entries.push((file.metadata()?.modified()?, id.to_owned()));
        }
    }
    entries.sort_unstable_by(|a, b| b.cmp(a));
    Ok(entries)
}
// ---- 禁止通过软链接将写入重定向到 MOD 之外 ----
fn check(dir: &Path, file: &Change<'_>, expected: &[u8]) -> Result<PathBuf> {
    let mut path = dir.to_path_buf();
    for part in Path::new(file.path).components() {
        path.push(part);
        ensure!(!path.is_symlink(), "不支持写入软链接 {}", file.path);
    }
    ensure!(
        path.is_file() && fs::read(&path)? == expected,
        "{} 已经变化，停止替换",
        file.path
    );
    Ok(path)
}
fn backup(dir: &Path, files: &[Change<'_>], data: &[u8]) -> Result<PathBuf> {
    let bin = tempfile::Builder::new()
        .prefix("backup-")
        .tempdir_in(root(dir)?)?;
    let copy = |name: &str, bytes: &[u8]| -> Result<()> {
        let path = bin.path().join(name);
        fs::create_dir_all(path.parent().context("缺少备份目录")?)?;
        stage(&path, bytes)?.persist_noclobber(&path)?;
        ensure!(fs::read(&path)? == bytes, "备份校验失败 {name}");
        Ok(())
    };
    copy(DRAFT, data)?;
    for file in files {
        copy(file.path, file.old)?
    }
    Ok(bin.keep())
}
fn restore(dir: &Path, written: &[Change<'_>]) -> Result<()> {
    let mut errors = vec![];
    for file in written.iter().rev() {
        let revert = || -> Result<()> {
            let path = check(dir, file, &file.new)?;
            stage(&path, file.old)?.persist(path)?;
            check(dir, file, file.old)?;
            Ok(())
        };
        if let Err(e) = revert() {
            errors.push(format!("{} · {e:#}", file.path))
        }
    }
    ensure!(errors.is_empty(), "无法自动恢复 {}", errors.join("，"));
    Ok(())
}
pub(super) fn commit(
    dir: &Path,
    base: &World,
    files: &[Change<'_>],
    data: &[u8],
) -> Result<PathBuf> {
    let mut staged = vec![];
    for file in files {
        let path = check(dir, file, file.old)?;
        staged.push(stage(&path, &file.new)?);
    }
    let saved = backup(dir, files, data)?;
    let mut written = 0;
    let publish = || -> Result<()> {
        ensure!(
            World::load(dir)?.fingerprint() == base.fingerprint(),
            "地图或规则已经变化"
        );
        ensure!(
            read(dir)?.as_deref() == Some(data),
            "草稿已经变化，请重新验收"
        );
        for (file, temp) in files.iter().zip(staged) {
            temp.persist(check(dir, file, file.old)?)?;
            written += 1;
        }
        World::load(dir).context("写入后地图复核失败")?;
        for file in files {
            check(dir, file, &file.new)?;
        }
        ensure!(
            read(dir)?.as_deref() == Some(data),
            "草稿在写入过程中发生变化"
        );
        fs::remove_file(root(dir)?.join(DRAFT))?;
        Ok(())
    };
    if let Err(e) = publish() {
        restore(dir, &files[..written])
            .with_context(|| format!("{e:#}，请核查备份 {}", saved.display()))?;
        return Err(e).context("已中止应用并回退本次写入");
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_postcheck_restores_all_files_but_keeps_the_draft() {
        let temp = tempfile::tempdir().unwrap();
        let d = temp.path();
        let _guard = lock(d).unwrap();
        store(d, b"reviewed", None).unwrap();
        let map = b"3\n0 0 0\n1 0 0\n0 1 0\n1\n3 0 3 0 1 2\n";
        let sites = b"partiesfile version 1\n0 0\n";
        fs::write(d.join("map.txt"), map).unwrap();
        fs::write(d.join("parties.txt"), sites).unwrap();
        let base = World::load(d).unwrap();
        let changes = [
            Change {
                path: "map.txt",
                old: map,
                new: base.raw.replace("3 0 3", "11 0 3").into_bytes(),
            },
            Change {
                path: "parties.txt",
                old: sites,
                new: b"invalid".to_vec(),
            },
        ];
        let error = commit(d, &base, &changes, b"reviewed").unwrap_err();
        assert!(format!("{error:#}").contains("写入后地图复核失败"));
        assert_eq!(World::load(d).unwrap().fingerprint(), base.fingerprint());
        assert_eq!(read(d).unwrap().unwrap(), b"reviewed");
    }
    #[test]
    fn rollback_does_not_discard_an_external_change() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        fs::write(d.join("map.txt"), b"external").unwrap();
        let files = [Change {
            path: "map.txt",
            old: b"base",
            new: b"ours".to_vec(),
        }];
        assert!(restore(d, &files).is_err());
        assert_eq!(fs::read(d.join("map.txt")).unwrap(), b"external");
    }
}
