//! [INPUT]: Studio 解码的 DDS 原色像素、大小、材质裁切阈值
//! [OUTPUT]: 共享 RGBA 图像和按透明覆盖率调整的缩小层级
//! [POS]: 模型读取线程预先计算贴图，旋转和缩放不重新解码
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use anyhow::{Context, Result, ensure};

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub levels: Vec<Vec<u8>>,
}

impl Image {
    pub fn solid() -> Self {
        Self {
            width: 1,
            height: 1,
            levels: vec![vec![210, 205, 190, 255]],
        }
    }
    pub fn cutoff(flags: u32, tree: bool) -> f32 {
        let value = [-1., 8. / 256., 136. / 256., 251. / 256.][(flags >> 12 & 3) as usize];
        if value < 0. && tree { 0.4 } else { value }
    }
    pub fn bytes(&self) -> usize {
        self.levels.iter().map(Vec::len).sum()
    }

    pub fn from_pixels(mut data: Vec<u8>, cutoff: f32, used: usize) -> Result<Self> {
        let mut w = u32::from_le_bytes(data.get(..4).context("缺少贴图宽度")?.try_into()?) as usize;
        let mut h =
            u32::from_le_bytes(data.get(4..8).context("缺少贴图高度")?.try_into()?) as usize;
        ensure!(
            (1..=4096).contains(&w) && (1..=4096).contains(&h) && data.len() == 8 + w * h * 4,
            "无效的 DDS 像素"
        );
        data.drain(..8);
        let mask = (cutoff >= 0.).then(|| Coverage::new(&data, cutoff));
        while w.max(h) > 1024 {
            data = half(&data, w, h, mask);
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        ensure!(
            used + w * h * 6 <= 128 * 1024 * 1024,
            "地图贴图超出预览内存上限"
        );
        let mut out = Self {
            width: w as u32,
            height: h as u32,
            levels: vec![data],
        };
        while w.min(h) > 1 && out.levels.len() < 7 {
            let next = half(out.levels.last().unwrap(), w, h, mask);
            out.levels.push(next);
            w /= 2;
            h /= 2;
        }
        Ok(out)
    }
}

#[derive(Clone, Copy)]
struct Coverage {
    threshold: u8,
    ratio: f64,
}
impl Coverage {
    fn new(data: &[u8], cutoff: f32) -> Self {
        let threshold = (cutoff * 255.) as u8;
        let passes = data.chunks_exact(4).filter(|p| p[3] > threshold).count();
        Self {
            threshold,
            ratio: passes as f64 / (data.len() / 4) as f64,
        }
    }

    // ---- 以整张图中保留的像素比例为目标，只调整缩小层级的 alpha ----
    fn preserve(self, data: &mut [u8]) {
        if self.ratio == 0. || self.ratio == 1. {
            return;
        }
        let mut bins = [0usize; 256];
        for px in data.chunks_exact(4) {
            bins[px[3] as usize] += 1;
        }
        let target = (self.ratio * (data.len() / 4) as f64).round() as usize;
        let mut passed = 0usize;
        let mut threshold = 255usize;
        let mut error = target;
        for a in (1..256).rev() {
            passed += bins[a];
            let difference = passed.abs_diff(target);
            if difference < error {
                threshold = a - 1;
                error = difference;
            }
            if passed >= target {
                break;
            }
        }
        let current = bins[self.threshold as usize + 1..].iter().sum::<usize>();
        if current.abs_diff(target) <= error {
            return;
        }
        let factor = ((self.threshold as f32 + 0.5) / (threshold as f32 + 0.5)).clamp(0.7, 3.5);
        for p in data.chunks_exact_mut(4) {
            p[3] = (p[3] as f32 * factor).round() as u8;
        }
    }
}

fn half(data: &[u8], w: usize, h: usize, mask: Option<Coverage>) -> Vec<u8> {
    let (width, height) = ((w / 2).max(1), (h / 2).max(1));
    let right = 4 * usize::from(w > 1);
    let down = 4 * w * usize::from(h > 1);
    let mut result = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let a = (y * w + x) * 8;
            let p = [a, a + right, a + down, a + down + right];
            let alpha = p.map(|i| data[i + 3] as u32).iter().sum::<u32>();
            for k in 0..3 {
                let rgb = if mask.is_some() && alpha > 0 {
                    let sum = p
                        .map(|i| data[i + k] as u32 * data[i + 3] as u32)
                        .iter()
                        .sum::<u32>();
                    (sum + alpha / 2) / alpha
                } else {
                    (p.map(|i| data[i + k] as u32).iter().sum::<u32>() + 2) / 4
                };
                result.push(rgb as u8);
            }
            result.push(((alpha + 2) / 4) as u8);
        }
    }
    if let Some(coverage) = mask {
        coverage.preserve(&mut result);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_tree_mip_can_retain_the_only_nonzero_texel() {
        let mask = Coverage {
            threshold: 136,
            ratio: 0.25,
        };
        let mut pixels = [0; 16];
        pixels[3] = 90;
        mask.preserve(&mut pixels);
        assert!(pixels[3] > 136);
        assert_eq!(pixels[7], 0);
    }
    #[test]
    fn one_pixel_wide_images_still_obey_the_preview_limit() {
        let mut pixels = [1_u32.to_le_bytes(), 4096_u32.to_le_bytes()].concat();
        pixels.resize(8 + 4096 * 4, 255);
        let image = Image::from_pixels(pixels, -1., 0).unwrap();
        assert_eq!((image.width, image.height), (1, 1024));
        assert_eq!(image.levels[0].len(), 4096);
    }
    #[test]
    fn transparent_background_does_not_darken_leaves() {
        let pixels = [0, 200, 50, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let image = half(&pixels, 2, 2, Some(Coverage::new(&pixels, 0.5)));
        assert_eq!(&image[..3], &[0, 200, 50]);
        assert_eq!(Image::cutoff(0x2000, false), 136. / 256.);
        assert!(Image::from_pixels(vec![0; 8], 0.0, 0).is_err());
    }
}
