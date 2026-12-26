//! [INPUT]: 系统用户数据目录、已成功打开的 MOD 路径、窗口可见状态
//! [OUTPUT]: 最多五条本机记录和供 current 读取的活动窗口摘要
//! [POS]: 只写用户数据目录，应用草稿与写入 MOD 仍由 draft 独立处理
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File, TryLockError},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempDir};

const RECENT: &str = "recent.json";
const LIMIT: usize = 5;
fn root() -> Option<PathBuf> {
    if let Some(path) = env::var_os("OH_MY_MAP_HOME").filter(|v| !v.is_empty()) {
        return Some(path.into());
    }
    #[cfg(target_os = "macos")]
    let parent = env::home_dir()?.join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let parent = PathBuf::from(env::var_os("LOCALAPPDATA").or_else(|| env::var_os("APPDATA"))?);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let parent = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".local/state")))?;
    Some(parent.join("oh-my-map"))
}

fn write(dir: &Path, name: &str, value: &impl serde::Serialize) -> Result<()> {
    let mut temp = NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, value)?;
    temp.flush()?;
    temp.persist(dir.join(name))?;
    Ok(())
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 256 * 1024,
        "本机记录格式异常"
    );
    Ok(fs::read(path)?)
}
#[derive(Default)]
pub(super) struct Local {
    dir: Option<PathBuf>,
    pub recent: Vec<PathBuf>,
}
impl Local {
    pub fn load() -> Self {
        Self::at(root())
    }
    pub(super) fn at(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            recent: Vec::new(),
        }
    }
    pub fn reload(&mut self) {
        let Some(dir) = &self.dir else { return };
        let paths = read(&dir.join(RECENT))
            .ok()
            .and_then(|raw| serde_json::from_slice::<Vec<PathBuf>>(&raw).ok())
            .unwrap_or_default();
        self.recent.clear();
        for p in paths.into_iter().filter(|p| p.is_absolute()).take(LIMIT) {
            if !self.recent.contains(&p) {
                self.recent.push(p)
            }
        }
    }
    fn folder(&self) -> Result<&Path> {
        let dir = self.dir.as_deref().context("无法定位用户目录")?;
        fs::create_dir_all(dir)?;
        Ok(dir)
    }
    pub fn remember(&mut self, path: &Path) -> Result<()> {
        self.reload();
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.into());
        self.recent.truncate(LIMIT);
        write(self.folder()?, RECENT, &self.recent)
    }
    pub fn forget(&mut self, path: &Path) -> Result<()> {
        self.reload();
        self.recent.retain(|p| p != path);
        write(self.folder()?, RECENT, &self.recent)
    }
    pub fn session(&self) -> Result<Session> {
        let dir = tempfile::Builder::new()
            .prefix("window-")
            .tempdir_in(self.folder()?)?;
        let guard = File::options()
            .create_new(true)
            .read(true)
            .write(true)
            .open(dir.path().join("live"))?;
        guard.try_lock()?;
        Ok(Session {
            _guard: guard,
            dir,
            last: Value::Null,
        })
    }
    pub fn current(&self) -> Result<Value> {
        Ok(selection(self.windows()?))
    }
    fn windows(&self) -> Result<Vec<Value>> {
        let Some(dir) = self.dir.as_deref() else {
            return Ok(vec![]);
        };
        if !dir.try_exists()? {
            return Ok(vec![]);
        }
        let mut windows = vec![];
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if !entry.file_name().to_string_lossy().starts_with("window-")
                || !entry.file_type()?.is_dir()
            {
                continue;
            }
            if let Some(active) = active_window(&entry.path()) {
                windows.push(active)
            }
        }
        Ok(windows)
    }
}

// ---- 锁仅标识窗口是否在运行。单独读取 JSON，避免 Windows 独占锁阻塞读取。 ----
pub(super) struct Session {
    _guard: File,
    dir: TempDir,
    last: Value,
}
impl Session {
    pub fn publish(&mut self, value: Value) -> Result<()> {
        if self.last != value {
            write(self.dir.path(), "map.json", &value)?;
            self.last = value;
        }
        Ok(())
    }
}
fn active_window(dir: &Path) -> Option<Value> {
    let file = File::open(dir.join("live")).ok()?;
    if !matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)) {
        return None;
    }
    let value: Value = serde_json::from_slice(&read(&dir.join("map.json")).ok()?).ok()?;
    value.get("module")?.as_str()?;
    Some(value)
}
fn selection(mut maps: Vec<Value>) -> Value {
    if maps.len() == 1 {
        let mut map = maps.remove(0);
        map["status"] = json!("open");
        return map;
    }
    json!({"status":if maps.is_empty(){"none"}else{"multiple"},"module":null,"windows":maps})
}
pub fn current() -> Result<Value> {
    Local::load().current()
}
