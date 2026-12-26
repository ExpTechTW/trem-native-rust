//! What the UI's and the map's pipelines have in common.

use super::gpu::Gpu;

pub struct PipelineSpec<'a> {
    pub label: &'a str,
    pub vs: &'a str,
    pub fs: &'a str,
    pub layout: &'a wgpu::PipelineLayout,
    pub buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
}

/// Triangles, blended premultiplied onto a target of `format`.
pub fn pipeline(
    gpu: &Gpu,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    spec: PipelineSpec<'_>,
) -> wgpu::RenderPipeline {
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(spec.label),
            layout: Some(spec.layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(spec.vs),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: spec.buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(spec.fs),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
}

/// What the GPU made of `name`'s pipelines, created since `scope` was pushed.
#[cfg(not(target_arch = "wasm32"))]
pub fn check(
    scope: wgpu::ErrorScopeGuard,
    name: &'static str,
    _target: &'static str,
) -> Result<(), String> {
    match pollster::block_on(scope.pop()) {
        Some(err) => Err(format!("{name} pipeline 建立失敗：{err}")),
        None => Ok(()),
    }
}

/// A browser cannot wait here: its answer arrives later, and is logged under `target`.
#[cfg(target_arch = "wasm32")]
pub fn check(
    scope: wgpu::ErrorScopeGuard,
    name: &'static str,
    target: &'static str,
) -> Result<(), String> {
    let popped = scope.pop();
    trem_io::exec::spawn(async move {
        if let Some(err) = popped.await {
            log::error!(target: target, "{name} pipeline 建立失敗：{err}");
        }
    });
    Ok(())
}
