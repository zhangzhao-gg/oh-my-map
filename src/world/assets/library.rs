//! [INPUT]: 图标请求、树种、MOD 与战团本体，OpenBRF Studio 的只读 Catalog
//! [OUTPUT]: 按模型名分组的静态分件、透明裁切标志与共享 RGBA 纹理，追溯每个来源
//! [POS]: 只装配地图用到的几何，加载结束后释放完整 MOD 索引
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{Image, Request, materials::Loose};
use anyhow::{Result, ensure};
use openbrf_studio::{Catalog, Geometry};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Serialize)]
pub struct Part {
    pub mesh: String,
    pub archive: String,
    pub origin: String,
    pub material: String,
    pub flags: u32,
    pub texture: Option<String>,
    #[serde(skip)]
    pub image_key: Option<String>,
    pub alpha_cutoff: f32,
    pub texture_origin: Option<String>,
    pub material_archive: Option<String>,
    pub supplemental: bool,
    pub triangles: usize,
    #[serde(skip)]
    pub geometry: Geometry,
}

#[derive(Default)]
pub struct Library {
    pub(super) request: Request,
    pub models: BTreeMap<String, Vec<Part>>,
    pub images: BTreeMap<String, Image>,
    pub warnings: BTreeSet<String>,
    pub game: Option<PathBuf>,
}

// ---- 只检查 Steam 已配置的库，外置盘和多盘安装无需扫描整块磁盘 ----
fn steam_game(dir: &Path) -> Option<PathBuf> {
    if env::var_os("WARBAND_DIR").is_some() || dir.parent()?.parent()?.join("CommonRes").is_dir() {
        return None;
    }
    let home = env::home_dir()?;
    let steam = [
        Some(home.join("Library/Application Support/Steam")),
        Some(home.join(".local/share/Steam")),
        Some(home.join(".steam/steam")),
        env::var_os("ProgramFiles(x86)").map(|v| PathBuf::from(v).join("Steam")),
    ];
    for path in steam.into_iter().flatten() {
        let Ok(list) = fs::read_to_string(path.join("steamapps/libraryfolders.vdf")) else {
            continue;
        };
        let game = list
            .lines()
            .filter_map(|line| {
                let raw = line
                    .trim()
                    .strip_prefix("\"path\"")?
                    .trim()
                    .strip_prefix('"')?
                    .strip_suffix('"')?;
                let dir = PathBuf::from(raw.replace("\\\\", "\\"));
                dir.is_absolute()
                    .then(|| dir.join("steamapps/common/MountBlade Warband"))
            })
            .find(|dir| dir.join("CommonRes").is_dir());
        if game.is_some() {
            return game;
        }
    }
    None
}

impl Library {
    pub fn load(request: Request) -> Self {
        let mut library = Self {
            request,
            ..Default::default()
        };
        if library.request.icons.is_empty() && library.request.dir.join("parties.txt").is_file() {
            library
                .warnings
                .insert("未读取到 map_icons.txt 中的地点图标".into());
        }
        if !library.request.dir.join("module.ini").is_file() {
            library
                .warnings
                .insert("缺少 module.ini，仅显示地形".into());
            return library;
        }
        if let Err(e) = library.read() {
            library.warnings.insert(format!("地图模型加载失败 · {e:#}"));
        }
        library
    }

    fn read(&mut self) -> Result<()> {
        let req = &self.request;
        let game = req.game.clone().or_else(|| steam_game(&req.dir));
        let catalog = Catalog::open(&req.dir, game.as_deref())?;
        self.game = catalog.directories().1.map(Path::to_owned);
        let loose = OnceLock::new();
        let mut names = req.wanted.clone();
        names.extend(
            req.forest
                .names()
                .filter(|n| !catalog.roster.mesh_parts(n).is_empty())
                .cloned(),
        );
        for name in names {
            let mut parts = vec![];
            for &id in catalog.roster.mesh_parts(&name) {
                match self.part(&catalog, id, &loose) {
                    Ok(part) => parts.push(part),
                    Err(e) => {
                        self.warnings.insert(format!("{name} #{id} · {e:#}"));
                    }
                }
            }
            if parts.is_empty() {
                self.warnings.insert(format!("未找到可用网格 {name}"));
            } else {
                self.models.insert(name, parts);
            }
        }
        Ok(())
    }

    fn part(&mut self, c: &Catalog, id: usize, loose: &OnceLock<Loose>) -> Result<Part> {
        let trace = c.trace(id)?;
        let geometry = c.geometry(id)?;
        let n = geometry.positions.len() / 3;
        ensure!(
            !geometry.indices.is_empty()
                && geometry.indices.len().is_multiple_of(3)
                && geometry.positions.len() == n * 3
                && geometry
                    .positions
                    .iter()
                    .chain(&geometry.normals)
                    .chain(&geometry.uv)
                    .all(|x| x.is_finite())
                && geometry.normals.len() == n * 3
                && geometry.uv.len() == n * 2
                && geometry.colors.len() == n * 3
                && geometry.indices.iter().all(|&i| (i as usize) < n),
            "网格为空或顶点属性不完整"
        );
        let material = &trace.mesh.material;
        let mut part = Part {
            mesh: trace.mesh.name.clone(),
            archive: trace.source.file.clone(),
            origin: trace.source.origin.into(),
            material: material.clone(),
            flags: 0,
            material_archive: None,
            texture: None,
            image_key: None,
            alpha_cutoff: -1.,
            texture_origin: None,
            supplemental: false,
            triangles: geometry.indices.len() / 3,
            geometry,
        };
        let texture = if let Some(m) = trace.materials.first() {
            part.flags = m.flags;
            part.material_archive = Some(m.source.file.clone());
            m.maps.iter().find(|m| m.slot == "diffuse").map(|t| {
                part.texture_origin = t.origin.map(str::to_owned);
                t.name
            })
        } else if material.is_empty() || material.eq_ignore_ascii_case("none") {
            None
        } else {
            let extra = loose.get_or_init(|| Loose::read(&self.request.dir, c));
            if let Some(extra) = extra.get(material) {
                let (texture, file) = (&extra.texture, &extra.file);
                part.flags = extra.flags;
                part.material_archive = Some(file.clone());
                part.supplemental = true;
                self.warnings.insert(format!(
                    "{material} 未注册，预览使用 {file} 的 {texture}，游戏内可能不同"
                ));
                Some(texture.as_str())
            } else {
                self.warnings
                    .insert(format!("未解析材质 {material}，预览仅用顶点色"));
                None
            }
        };
        if let Some(name) = texture.filter(|n| !n.eq_ignore_ascii_case("none") && !n.is_empty()) {
            part.alpha_cutoff = Image::cutoff(part.flags, self.is_tree(&part.mesh.to_lowercase()));
            let origin = part.texture_origin.as_deref().unwrap_or(&part.origin);
            let key = format!(
                "{}:{}:{}",
                origin,
                name.to_ascii_lowercase(),
                part.alpha_cutoff
            );
            if !self.images.contains_key(&key) {
                let used: usize = self.images.values().map(Image::bytes).sum();
                let decoded = c
                    .map_pixels(id, name, used >= 80 * 1024 * 1024)
                    .and_then(|rgba| Image::from_pixels(rgba, part.alpha_cutoff, used));
                match decoded {
                    Ok(image) => {
                        self.images.insert(key.clone(), image);
                    }
                    Err(e) => {
                        self.warnings.insert(format!("贴图 {name} · {e:#}"));
                    }
                }
            }
            if self.images.contains_key(&key) {
                part.texture = Some(name.to_ascii_lowercase());
                part.image_key = Some(key);
            }
        }
        Ok(part)
    }
}
