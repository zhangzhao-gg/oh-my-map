//! [INPUT]: 图形设备、目标尺寸、DDS 解码像素和采样布局
//! [OUTPUT]: 多级贴图、共用抗锯齿缓存、桌面显示纹理及对齐后读回的离屏图像
//! [POS]: 唯一的纹理分配和显存读回入口，桌面绘制不等待像素回传
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::{COLOR, DEPTH, Renderer};
use crate::world::assets::Image;
use anyhow::{Context, Result, ensure};
use eframe::egui::ColorImage;
use wgpu::*;

pub(super) fn texture(
    device: &Device,
    [width, height]: [u32; 2],
    format: TextureFormat,
    usage: TextureUsages,
    sample_count: u32,
    mip_level_count: u32,
) -> Texture {
    device.create_texture(&TextureDescriptor {
        label: Some("map"),
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(super) struct Sampled;

impl Sampled {
    pub fn layout(device: &Device, depth: bool) -> BindGroupLayout {
        let sample_type = if depth {
            TextureSampleType::Depth
        } else {
            TextureSampleType::Float { filterable: true }
        };
        let sampler = if depth {
            SamplerBindingType::Comparison
        } else {
            SamplerBindingType::Filtering
        };
        device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("map texture"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    count: None,
                    ty: BindingType::Texture {
                        sample_type,
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    count: None,
                    ty: BindingType::Sampler(sampler),
                },
            ],
        })
    }

    pub fn bind(
        device: &Device,
        layout: &BindGroupLayout,
        view: &TextureView,
        sampler: &Sampler,
    ) -> BindGroup {
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("map image"),
            layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    pub fn diffuse(
        device: &Device,
        queue: &Queue,
        layout: &BindGroupLayout,
        source: &Image,
    ) -> BindGroup {
        let (w, h) = (source.width, source.height);
        let levels = source.levels.len() as u32;
        let image = texture(
            device,
            [w, h],
            COLOR,
            TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
            1,
            levels,
        );

        for level in 0..levels {
            let (width, height) = (w >> level, h >> level);
            queue.write_texture(
                TexelCopyTextureInfo {
                    mip_level: level,
                    ..image.as_image_copy()
                },
                &source.levels[level as usize],
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
        let sampler = device.create_sampler(&SamplerDescriptor {
            address_mode_u: AddressMode::Repeat,
            address_mode_v: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: FilterMode::Linear,
            ..Default::default()
        });
        Self::bind(
            device,
            layout,
            &image.create_view(&Default::default()),
            &sampler,
        )
    }
}

// ---- 同一窗口的原图与草稿只保存最终颜色，共用多重采样附件 ----
pub(super) struct Samples {
    pub size: [usize; 2],
    pub color: TextureView,
    pub depth: TextureView,
}
impl Samples {
    pub fn new(device: &Device, size: [usize; 2]) -> Self {
        let view = |format| {
            texture(
                device,
                size.map(|x| x as u32),
                format,
                TextureUsages::RENDER_ATTACHMENT,
                4,
                1,
            )
            .create_view(&Default::default())
        };
        Self {
            size,
            color: view(COLOR),
            depth: view(DEPTH),
        }
    }
}

pub struct Target {
    pub(super) view: TextureView,
    texture: Texture,
    pub(super) size: [usize; 2],
}

impl Target {
    pub fn new(r: &Renderer, size: [usize; 2]) -> Result<Self> {
        let max = r.device.limits().max_texture_dimension_2d as usize;
        ensure!(
            size.iter().all(|&n| n > 0 && n <= max),
            "图形设备最多支持 {max} 像素的边长"
        );
        let dims = size.map(|x| x as u32);
        let flags = TextureUsages::RENDER_ATTACHMENT;
        let color = texture(
            &r.device,
            dims,
            COLOR,
            flags | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
            1,
            1,
        );
        Ok(Self {
            view: color.create_view(&Default::default()),
            texture: color,
            size,
        })
    }

    pub fn read(&self, r: &Renderer) -> Result<ColorImage> {
        let [w, h] = self.size;
        let row = (w * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        let output = r.device.create_buffer(&BufferDescriptor {
            label: Some("map export"),
            size: (row * h) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = r.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &output,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row as u32),
                    rows_per_image: Some(h as u32),
                },
            },
            self.texture.size(),
        );
        r.queue.submit([encoder.finish()]);
        let slice = output.slice(..);
        let (send, recv) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |v| {
            let _ = send.send(v);
        });
        r.device
            .poll(PollType::wait_indefinitely())
            .context("等待地图绘制失败")?;
        recv.recv().context("未收到地图像素")??;
        let bytes = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity(w * h * 4);
        for line in bytes.chunks_exact(row) {
            rgba.extend_from_slice(&line[..w * 4]);
        }
        drop(bytes);
        output.unmap();
        Ok(ColorImage::from_rgba_unmultiplied(self.size, &rgba))
    }
}
