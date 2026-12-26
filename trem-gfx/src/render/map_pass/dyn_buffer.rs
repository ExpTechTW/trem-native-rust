//! The buffers an app's overlays fill, and where in them a layer is.

use crate::render::Gpu;

/// A vertex or index buffer that only grows.
pub struct DynBuffer {
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl DynBuffer {
    pub fn new(label: &'static str, usage: wgpu::BufferUsages) -> Self {
        Self {
            buffer: None,
            capacity: 0,
            usage,
            label,
        }
    }

    pub fn write(&mut self, gpu: &Gpu, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let needed = bytes.len() as u64;
        if needed > self.capacity || self.buffer.is_none() {
            let capacity = (needed * 3 / 2).max(4096);
            self.buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: capacity,
                usage: gpu.dynamic_usage(self.usage),
                mapped_at_creation: false,
            }));
            self.capacity = capacity;
        }
        if let Some(buffer) = &self.buffer {
            gpu.write_dynamic(buffer, bytes);
        }
    }

    /// Nothing until the first write.
    pub fn buffer(&self) -> Option<&wgpu::Buffer> {
        self.buffer.as_ref()
    }
}

/// A run of vertices, instances or indices in one buffer.
#[derive(Clone, Copy, Debug, Default)]
pub struct Range {
    pub start: u32,
    pub count: u32,
}
