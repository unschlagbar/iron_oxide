#[cfg(debug_assertions)]
use std::any::TypeId;
use std::{ops::RangeInclusive, slice};

use pyronyx::vk::{
    BufferUsageFlags, CommandBuffer, DescriptorSet, IndexType, PipelineBindPoint, Rect2D,
};

use super::{CustomDraw, HostBuffer, Material, VertexDescription, VkBase, as_bytes};
use crate::ui::{DrawInfo, Layer, materials::MatType};

/// Offsets into the buffer are rounded up to this, which covers the alignment
/// of every vertex attribute and of `u32` indices.
const ALIGN: u64 = 16;

/// Draw data for the ui materials: batches in draw order, and the one buffer
/// they are uploaded to. Clearing keeps every allocation, since batches keep
/// their vectors and the buffer only grows, so refilling it with what it held
/// before allocates nothing.
#[derive(Debug)]
pub struct DrawList {
    batches: Vec<DrawBatch>,
    /// Batches in use; those after wait to be reused.
    len: usize,
    buffer: HostBuffer,
    /// Per material, where its data starts in `buffer`.
    ranges: Vec<MaterialRange>,
}

#[derive(Clone, Copy, Default, Debug)]
struct MaterialRange {
    instances: u64,
    vertices: u64,
    indices: u64,
}

#[derive(Debug)]
struct DrawBatch {
    clip: Option<Rect2D>,
    /// Set on a batch that draws nothing itself and stands for a rectangle the
    /// application fills with its own pipeline. See [`DrawList::draw`].
    custom: Option<CustomDraw>,
    mat_type: MatType,
    layer: Layer,
    instance_data: Vec<u8>,
    vertex_data: Vec<u8>,
    index_data: Vec<u32>,
    /// Lowest z in the batch.
    z_index: i16,
    z_end: i16,
    /// Set by `upload`, counted within the batch's material.
    first_instance: u32,
    instance_count: u32,
    first_index: u32,
    vertex_base: i32,
    #[cfg(debug_assertions)]
    instance_type: Option<TypeId>,
}

impl DrawList {
    pub fn new() -> Self {
        Self {
            batches: Vec::new(),
            len: 0,
            buffer: HostBuffer::empty(
                BufferUsageFlags::VertexBuffer | BufferUsageFlags::IndexBuffer,
            ),
            ranges: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn active(&self) -> &[DrawBatch] {
        &self.batches[..self.len]
    }

    /// A new batch at the end of the draw order, reusing an old one's vectors.
    fn push_batch(
        &mut self,
        mat_type: MatType,
        layer: Layer,
        clip: Option<Rect2D>,
        custom: Option<CustomDraw>,
        z_index: i16,
        z_end: i16,
    ) -> &mut DrawBatch {
        if self.len == self.batches.len() {
            self.batches.push(DrawBatch {
                clip,
                custom,
                mat_type,
                layer,
                instance_data: Vec::new(),
                vertex_data: Vec::new(),
                index_data: Vec::new(),
                z_index,
                z_end,
                first_instance: 0,
                instance_count: 0,
                first_index: 0,
                vertex_base: 0,
                #[cfg(debug_assertions)]
                instance_type: None,
            });
        } else {
            let batch = &mut self.batches[self.len];
            batch.clip = clip;
            batch.custom = custom;
            batch.mat_type = mat_type;
            batch.layer = layer;
            batch.instance_data.clear();
            batch.vertex_data.clear();
            batch.index_data.clear();
            batch.z_index = z_index;
            batch.z_end = z_end;
            #[cfg(debug_assertions)]
            {
                batch.instance_type = None;
            }
        }
        self.len += 1;
        &mut self.batches[self.len - 1]
    }

    /// The batch an item at `info.z_index` goes into: the earliest one it can
    /// join, since every batch drawn after it must lie strictly above the item
    /// or would cover it. Never one of a lower layer: roots are drawn in layer
    /// order, so those all come first. A new one if none fits.
    fn batch_for<T: VertexDescription>(
        &mut self,
        mat_type: MatType,
        info: &DrawInfo,
    ) -> &mut DrawBatch {
        let layer = Layer::of_z(info.z_index);
        let mut found = None;
        for (i, b) in self.active().iter().enumerate().rev() {
            if b.layer != layer {
                break;
            }
            if b.mat_type == mat_type && b.clip == info.clip && b.custom.is_none() {
                found = Some(i);
            }
            if b.z_index <= info.z_index {
                break;
            }
        }
        let batch = match found {
            Some(i) => {
                let batch = &mut self.batches[i];
                batch.z_index = batch.z_index.min(info.z_index);
                batch.z_end = batch.z_end.max(info.z_index);
                batch
            }
            None => self.push_batch(mat_type, layer, info.clip, None, info.z_index, info.z_index),
        };
        #[cfg(debug_assertions)]
        {
            let ty = TypeId::of::<T>();
            assert!(batch.instance_type.is_none_or(|t| t == ty));
            batch.instance_type = Some(ty);
        }
        batch
    }

    pub fn add<T: VertexDescription>(&mut self, mat_type: MatType, to_add: T, info: &DrawInfo) {
        if to_add.is_visible() {
            self.add_slice(mat_type, &[to_add], info);
        }
    }

    pub fn add_slice<T: VertexDescription>(
        &mut self,
        mat_type: MatType,
        instances: &[T],
        info: &DrawInfo,
    ) {
        // Instances are `#[repr(C)]` without padding, as their materials read them.
        let bytes = unsafe { as_bytes(instances) };
        self.batch_for::<T>(mat_type, info)
            .instance_data
            .extend_from_slice(bytes);
    }

    /// For materials drawn from vertices and indices instead of instances.
    pub fn batch_data<T: VertexDescription>(
        &mut self,
        mat_type: MatType,
        info: &DrawInfo,
    ) -> Batch<'_> {
        let batch = self.batch_for::<T>(mat_type, info);
        Batch {
            vertex_data: &mut batch.vertex_data,
            index_data: &mut batch.index_data,
        }
    }

    /// Reserves a place in the draw order for something the application draws
    /// itself. Nothing is batched: the marker only records where in the order
    /// the callback runs, so a canvas is painted over what came before it and
    /// under what comes after.
    pub fn mark(&mut self, id: u16, area: Rect2D, info: &DrawInfo) {
        let custom = CustomDraw {
            id,
            area,
            clip: info.clip.unwrap_or(area),
        };
        // `i16::MIN`: nothing may be merged across the marker.
        self.push_batch(
            MatType::Basic,
            Layer::of_z(info.z_index),
            info.clip,
            Some(custom),
            i16::MIN,
            info.z_index,
        );
    }

    pub fn custom_draws(&self) -> impl Iterator<Item = &CustomDraw> {
        self.active()
            .iter()
            .filter_map(|batch| batch.custom.as_ref())
    }

    /// Writes every batch into the buffer, grouped by material.
    pub fn upload(&mut self, base: &VkBase, materials: &[Material]) {
        self.ranges.clear();
        self.ranges
            .resize(materials.len(), MaterialRange::default());

        let mut size = 0;
        for (i, (mat, range)) in materials.iter().zip(&mut self.ranges).enumerate() {
            let stride = mat.stride as u64;
            let (mut instances, mut vertices, mut indices) = (0, 0, 0);
            for batch in self.batches[..self.len]
                .iter_mut()
                .filter(|b| b.mat_type as usize == i && b.custom.is_none())
            {
                #[cfg(debug_assertions)]
                assert!(batch.instance_type.is_none_or(|t| t == mat.instance_type));
                batch.first_instance = (instances / stride) as u32;
                batch.instance_count = (batch.instance_data.len() as u64 / stride) as u32;
                batch.vertex_base = (vertices / stride) as i32;
                batch.first_index = indices as u32;
                instances += batch.instance_data.len() as u64;
                vertices += batch.vertex_data.len() as u64;
                indices += batch.index_data.len() as u64;
            }
            range.instances = size;
            range.vertices = range.instances + aligned(instances);
            range.indices = range.vertices + aligned(vertices);
            size = range.indices + aligned(indices * 4);
        }

        if size == 0 {
            return;
        }
        self.buffer.reserve(base, size);

        for batch in &self.batches[..self.len] {
            if batch.custom.is_some() {
                continue;
            }
            let range = &self.ranges[batch.mat_type as usize];
            let stride = materials[batch.mat_type as usize].stride as u64;
            let index_bytes = unsafe { as_bytes(&batch.index_data) };
            self.buffer.write(
                range.instances + batch.first_instance as u64 * stride,
                &batch.instance_data,
            );
            self.buffer.write(
                range.vertices + batch.vertex_base as u64 * stride,
                &batch.vertex_data,
            );
            self.buffer
                .write(range.indices + batch.first_index as u64 * 4, index_bytes);
        }
    }

    /// Records the batches in `layers`. `custom` runs for every rectangle a `Canvas` reserved;
    /// it owns the command buffer while it runs and may bind whatever it likes,
    /// since the scissor and the shared descriptor set are put back afterwards.
    pub fn draw(
        &self,
        cmd: CommandBuffer,
        clip: Rect2D,
        materials: &[Material],
        ubo_set: DescriptorSet,
        layers: RangeInclusive<Layer>,
        custom: &mut dyn FnMut(CustomDraw),
    ) {
        cmd.set_scissor(0, &[clip]);
        let mut current_scissor: Option<Rect2D> = None;

        for batch in self.active().iter().filter(|b| layers.contains(&b.layer)) {
            if let Some(area) = batch.custom {
                custom(area);
                // The callback bound its own pipeline and set its own scissor,
                // and a pipeline layout it does not share invalidates set 0.
                cmd.bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    materials[0].pipeline.layout,
                    0,
                    &[ubo_set],
                    &[],
                );
                current_scissor = None;
                cmd.set_scissor(0, &[clip]);
                continue;
            }

            let mat = &materials[batch.mat_type as usize];
            let range = &self.ranges[batch.mat_type as usize];

            if mat.desc_set != DescriptorSet::null() {
                cmd.bind_descriptor_sets(
                    PipelineBindPoint::Graphics,
                    mat.pipeline.layout,
                    1,
                    &[mat.desc_set],
                    &[],
                );
            }
            cmd.bind_pipeline(PipelineBindPoint::Graphics, mat.pipeline.this);

            if batch.clip != current_scissor {
                cmd.set_scissor(0, &[batch.clip.unwrap_or(clip)]);
                current_scissor = batch.clip;
            }

            if !batch.index_data.is_empty() {
                cmd.bind_vertex_buffers(0, &[self.buffer.buffer], &[range.vertices]);
                cmd.bind_index_buffer(self.buffer.buffer, range.indices, IndexType::Uint32);
                cmd.draw_indexed(
                    batch.index_data.len() as u32,
                    1,
                    batch.first_index,
                    batch.vertex_base,
                    0,
                );
            } else if batch.instance_count > 0 {
                cmd.bind_vertex_buffers(0, &[self.buffer.buffer], &[range.instances]);
                cmd.draw(4, batch.instance_count, 0, batch.first_instance);
            }
        }
    }

    pub fn destroy(&mut self, base: &VkBase) {
        self.buffer.destroy(&base.device);
    }
}

impl Default for DrawList {
    fn default() -> Self {
        Self::new()
    }
}

fn aligned(size: u64) -> u64 {
    size.div_ceil(ALIGN) * ALIGN
}

/// Vertices and indices of one batch, for materials drawn as lists.
pub struct Batch<'a> {
    vertex_data: &'a mut Vec<u8>,
    index_data: &'a mut Vec<u32>,
}

impl Batch<'_> {
    pub fn push_vertex<T: VertexDescription>(&mut self, value: &T) {
        // Vertices are `#[repr(C)]` without padding, as their description says.
        let bytes = unsafe { as_bytes(slice::from_ref(value)) };
        self.vertex_data.extend_from_slice(bytes);
    }

    /// Triangles over `vertices`, each as three indices into them.
    pub fn push_triangles<T: VertexDescription>(
        &mut self,
        vertices: impl IntoIterator<Item = T>,
        triangles: &[[u32; 3]],
    ) {
        let first = (self.vertex_data.len() / size_of::<T>()) as u32;
        for vertex in vertices {
            self.push_vertex(&vertex);
        }
        self.index_data
            .extend(triangles.iter().flatten().map(|&i| first + i));
    }

    /// A quad as the triangles 0 1 2 and 1 2 3, so corners 0 and 3 are opposite.
    pub fn push_rect<T: VertexDescription>(&mut self, corners: &[T; 4]) {
        let first = (self.vertex_data.len() / size_of::<T>()) as u32;
        let bytes = unsafe { as_bytes(corners) };
        self.vertex_data.extend_from_slice(bytes);
        self.index_data.extend_from_slice(&[
            first,
            first + 1,
            first + 2,
            first + 1,
            first + 2,
            first + 3,
        ]);
    }
}
