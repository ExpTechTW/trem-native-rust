//! A tile on the GPU: its geometry, or its baked hillshade.

use wgpu::util::DeviceExt;

#[cfg(feature = "dem")]
use crate::map::dem;
use crate::map::tessellate::{Span, TileMesh};
use crate::render::Gpu;

/// A tile's geometry, on the GPU.
pub struct VectorGpu {
    pub fill_vb: Option<wgpu::Buffer>,
    pub fill_ib: Option<wgpu::Buffer>,
    pub line_vb: Option<wgpu::Buffer>,
    pub line_ib: Option<wgpu::Buffer>,
    /// Each line vertex's town code ([`TileMesh::line_codes`]), when the manager keeps
    /// them.
    pub line_code_vb: Option<wgpu::Buffer>,
    pub global: Span,
    pub city: Span,
    pub town: Span,
    pub town_line: Span,
    pub city_line: Span,
    pub extent: u32,
    pub bytes: u64,
}

/// A tile's baked hillshade, on the GPU.
pub struct DemGpu {
    pub bind: wgpu::BindGroup,
    pub bytes: u64,
}

pub(super) fn upload_vector(gpu: &Gpu, mesh: &TileMesh, line_codes: bool) -> VectorGpu {
    let buffer = |label: &str, bytes: &[u8], usage: wgpu::BufferUsages| -> Option<wgpu::Buffer> {
        (!bytes.is_empty()).then(|| {
            gpu.device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytes,
                    usage,
                })
        })
    };
    // Codes only beside a full set of vertices: a mesh cut without them has none.
    let codes = (line_codes && mesh.line_codes.len() == mesh.line_vertices.len())
        .then(|| {
            buffer(
                "tile-line-code",
                bytemuck::cast_slice(&mesh.line_codes),
                wgpu::BufferUsages::VERTEX,
            )
        })
        .flatten();
    let code_bytes = if codes.is_some() {
        (mesh.line_codes.len() * 4) as u64
    } else {
        0
    };
    VectorGpu {
        line_code_vb: codes,
        fill_vb: buffer(
            "tile-fill-v",
            bytemuck::cast_slice(&mesh.fill_vertices),
            wgpu::BufferUsages::VERTEX,
        ),
        fill_ib: buffer(
            "tile-fill-i",
            bytemuck::cast_slice(&mesh.fill_indices),
            wgpu::BufferUsages::INDEX,
        ),
        line_vb: buffer(
            "tile-line-v",
            bytemuck::cast_slice(&mesh.line_vertices),
            wgpu::BufferUsages::VERTEX,
        ),
        line_ib: buffer(
            "tile-line-i",
            bytemuck::cast_slice(&mesh.line_indices),
            wgpu::BufferUsages::INDEX,
        ),
        global: mesh.global,
        city: mesh.city,
        town: mesh.town,
        town_line: mesh.town_line,
        city_line: mesh.city_line,
        extent: mesh.extent,
        bytes: mesh.gpu_bytes() + code_bytes,
    }
}

#[cfg(feature = "dem")]
pub(super) fn upload_dem(gpu: &Gpu, layout: &wgpu::BindGroupLayout, baked: &dem::Baked) -> DemGpu {
    let texture = gpu.device.create_texture_with_data(
        &gpu.queue,
        &wgpu::TextureDescriptor {
            label: Some("hillshade"),
            size: wgpu::Extent3d {
                width: baked.size,
                height: baked.size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &baked.pixels,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("hillshade"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&view),
        }],
    });
    DemGpu {
        bind,
        bytes: baked.pixels.len() as u64,
    }
}
