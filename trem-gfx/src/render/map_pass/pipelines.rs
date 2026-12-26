//! The map's pipelines, one a kind of layer, and the bind groups they take.

use crate::map::scene::{DotInstance, OverlayLineVertex};
use crate::map::tessellate::{FillVertex, LineVertex};
use crate::render::pipeline::{self, pipeline, PipelineSpec};
use crate::render::Gpu;

use super::frame::Draw;
use super::icon_batch::IconInstance;
use super::Globals;

pub struct Pipelines {
    /// Group 0: the frame's globals, the town lookup, the sprite and its sampler.
    pub globals_layout: wgpu::BindGroupLayout,
    /// Group 1: one draw's uniforms.
    pub draw_layout: wgpu::BindGroupLayout,
    /// Group 2, the hillshade's alone: its tile.
    pub shade_layout: wgpu::BindGroupLayout,
    pub fill_tile: wgpu::RenderPipeline,
    pub fill_overlay: wgpu::RenderPipeline,
    pub line_tile: wgpu::RenderPipeline,
    pub line_tile_coded: wgpu::RenderPipeline,
    pub line_overlay: wgpu::RenderPipeline,
    pub shade: wgpu::RenderPipeline,
    pub circle: wgpu::RenderPipeline,
    pub icon: wgpu::RenderPipeline,
}

impl Pipelines {
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Result<Self, String> {
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("map"),
                source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/map.wgsl").into()),
            });
        let texture_entry = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let globals_layout =
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("map-globals"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: wgpu::BufferSize::new(
                                    std::mem::size_of::<Globals>() as u64,
                                ),
                            },
                            count: None,
                        },
                        texture_entry(1, false),
                        texture_entry(2, true),
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                });
        let draw_layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("map-draw"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Draw>() as u64),
                    },
                    count: None,
                }],
            });
        let shade_layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("map-shade"),
                entries: &[texture_entry(0, true)],
            });

        let base_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("map"),
                bind_group_layouts: &[Some(&globals_layout), Some(&draw_layout)],
                immediate_size: 0,
            });
        let shade_pipeline_layout =
            gpu.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("map-shade"),
                    bind_group_layouts: &[
                        Some(&globals_layout),
                        Some(&draw_layout),
                        Some(&shade_layout),
                    ],
                    immediate_size: 0,
                });

        let make = |label, vs, fs, buffers: &[Option<wgpu::VertexBufferLayout<'_>>]| {
            pipeline(
                gpu,
                &shader,
                format,
                PipelineSpec {
                    label,
                    vs,
                    fs,
                    layout: &base_layout,
                    buffers,
                },
            )
        };
        let line_attributes = wgpu::vertex_attr_array![0 => Sint16x2, 1 => Sint8x4];
        let line = vertices::<LineVertex>(&line_attributes);
        let fill_tile = make(
            "fill-tile",
            "vs_fill_tile",
            "fs_fill",
            &[vertices::<FillVertex>(
                &wgpu::vertex_attr_array![0 => Sint16x2, 1 => Uint16x2],
            )],
        );
        let fill_overlay = make(
            "fill-overlay",
            "vs_fill_overlay",
            "fs_fill",
            &[vertices::<[f32; 2]>(
                &wgpu::vertex_attr_array![0 => Float32x2],
            )],
        );
        let line_tile = make(
            "line-tile",
            "vs_line_tile",
            "fs_line",
            std::slice::from_ref(&line),
        );
        let line_tile_coded = make(
            "line-tile-coded",
            "vs_line_tile_coded",
            "fs_line_coded",
            // The towns' codes come in a buffer of their own.
            &[
                line.clone(),
                vertices::<u32>(&wgpu::vertex_attr_array![2 => Uint32]),
            ],
        );
        let line_overlay = make(
            "line-overlay",
            "vs_line_overlay",
            "fs_line",
            &[vertices::<OverlayLineVertex>(
                &wgpu::vertex_attr_array![0 => Float32x2, 1 => Sint8x4, 2 => Unorm8x4],
            )],
        );
        let circle = make(
            "circle",
            "vs_circle",
            "fs_circle",
            &[instances::<DotInstance>(
                &wgpu::vertex_attr_array![0 => Float32x2, 1 => Unorm8x4],
            )],
        );
        let icon = make(
            "icon",
            "vs_icon",
            "fs_icon",
            &[instances::<IconInstance>(
                &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
            )],
        );
        let shade = pipeline(
            gpu,
            &shader,
            format,
            PipelineSpec {
                label: "shade",
                vs: "vs_shade",
                fs: "fs_shade",
                layout: &shade_pipeline_layout,
                buffers: &[],
            },
        );

        pipeline::check(scope, "地圖", "map")?;

        Ok(Self {
            globals_layout,
            draw_layout,
            shade_layout,
            fill_tile,
            fill_overlay,
            line_tile,
            line_tile_coded,
            line_overlay,
            shade,
            circle,
            icon,
        })
    }
}

/// A buffer of `T`s, one a vertex.
fn vertices<T>(attributes: &[wgpu::VertexAttribute]) -> Option<wgpu::VertexBufferLayout<'_>> {
    Some(wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<T>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes,
    })
}

/// A buffer of `T`s, one an instance.
fn instances<T>(attributes: &[wgpu::VertexAttribute]) -> Option<wgpu::VertexBufferLayout<'_>> {
    Some(wgpu::VertexBufferLayout {
        step_mode: wgpu::VertexStepMode::Instance,
        ..vertices::<T>(attributes)?
    })
}
