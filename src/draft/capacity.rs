//! [INPUT]: 合并后的操作、必通路线与实际存储字节数
//! [OUTPUT]: 单份草稿的上限、用量、余量以及执行前检查
//! [POS]: 请求、保存、预览和 Agent 查询共用的容量规则，不参与草稿序列化
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::edit::{Op, Request};
use anyhow::{Result, ensure};
use serde::Serialize;

const OPS: usize = 16_384;
const REMESH: usize = 64;
const ROUTES: usize = 128;
const MIB: usize = 8;
const BYTES: usize = MIB * 1024 * 1024;

pub(crate) fn check_size(kind: &str, bytes: u64) -> Result<()> {
    ensure!(
        bytes <= BYTES as u64,
        "{kind}共 {bytes} 字节，超过 {MIB} MiB 上限"
    );
    Ok(())
}

#[derive(Serialize)]
struct Usage {
    used: usize,
    limit: usize,
    remaining: usize,
}

impl Usage {
    fn new(used: usize, limit: usize) -> Self {
        Self {
            used,
            limit,
            remaining: limit.saturating_sub(used),
        }
    }

    fn check(&self, name: &str) -> Result<()> {
        ensure!(
            self.used <= self.limit,
            "整份草稿的{name}数量为 {}，上限为 {}",
            self.used,
            self.limit
        );
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Capacity {
    ops: Usage,
    remesh: Usage,
    routes: Usage,
    bytes: Usage,
}

impl Capacity {
    pub(super) fn measure(request: &Request, bytes: usize) -> Self {
        let patches = request
            .ops
            .iter()
            .filter(|op| matches!(op, Op::Remesh(_)))
            .count();
        Self {
            ops: Usage::new(request.ops.len(), OPS),
            remesh: Usage::new(patches, REMESH),
            routes: Usage::new(request.routes.len(), ROUTES),
            bytes: Usage::new(bytes, BYTES),
        }
    }

    pub(super) fn patches(&self) -> usize {
        self.remesh.used
    }
    pub(super) fn check(&self) -> Result<()> {
        ensure!(self.ops.used > 0, "整份草稿至少需要 1 条操作");
        self.ops.check("操作")?;
        self.remesh.check("重建选区")?;
        self.routes.check("必通路线")
    }
}
