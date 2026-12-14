#[cfg(debug_assertions)]
use std::any::TypeId;
use std::{marker::PhantomData, ops::RangeInclusive};

use pyronyx::vk::{
    BufferUsageFlags, CommandBuffer, DescriptorSet, IndexType, PipelineBindPoint, Rect2D,
};

use super::{CustomDraw, HostBuffer, Material, VertexDescription, VkBase, as_bytes};
use crate::{
    primitives::Vec2,
    ui::{DrawInfo, Layer, materials::MatType},
};

/// Offsets into the buffer are rounded up to this, which covers the alignment
/// of every vertex attribute and of `u32` indices.
const ALIGN: u64 = 16;

/// Draw data for the ui materials: batches in draw order, and the one buffer
/// they are uploaded to. Items look as if drawn one by one in the order they
/// were added (a root's layer decides only which pass draws it), but each
/// goes into the earliest batch of its material and clip that nothing drawn
/// after it overlaps, so a frame takes about one draw per material and clip.
/// Clearing keeps every allocation, since batches keep their vectors and the
/// buffer only grows, so refilling it with what it held before allocates
/// nothing.
#[derive(Debug)]
pub struct DrawList {
    batches: Vec<DrawBatch>,
    /// Batches in use; those after wait to be reused.
    len: usize,
    buffer: HostBuffer,
    /// Per material, where its data starts in `buffer`.
    ranges: Vec<MaterialRange>,
    /// What a [`Batch`] collects before its bounds are known.
    scratch_vertices: Vec<u8>,
    scratch_indices: Vec<u32>,
}

/// A rectangle on screen in physical pixels, empty when `min` is not below
/// `max` on both axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Vec2<f32>,
    pub max: Vec2<f32>,
}

impl Bounds {
    pub const EMPTY: Self = Self {
        min: Vec2::new(f32::INFINITY, f32::INFINITY),
        max: Vec2::new(f32::NEG_INFINITY, f32::NEG_INFINITY),
    };

    pub const fn new(min: Vec2<f32>, max: Vec2<f32>) -> Self {
        Self { min, max }
    }

    pub const fn point(at: Vec2<f32>) -> Self {
        Self { min: at, max: at }
    }

    /// `pos` to `pos + size` of integer instance fields.
    pub fn of_box(pos: Vec2<i16>, size: Vec2<i16>) -> Self {
        let min = Vec2::new(pos.x as f32, pos.y as f32);
        Self::new(min, Vec2::new(min.x + size.x as f32, min.y + size.y as f32))
    }

    pub fn of_rect(rect: Rect2D) -> Self {
        let min = Vec2::new(rect.offset.x as f32, rect.offset.y as f32);
        Self::new(
            min,
            min + Vec2::new(rect.extent.width as f32, rect.extent.height as f32),
        )
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            min: Vec2::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: Vec2::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    pub fn grown(self, by: f32) -> Self {
        Self::new(self.min - by, self.max + by)
    }

    /// The part inside `clip`, `None` if nothing is.
    fn clipped(self, clip: Option<Rect2D>) -> Option<Self> {
        let mut b = self;
        if let Some(c) = clip {
            b.min.x = b.min.x.max(c.offset.x as f32);
            b.min.y = b.min.y.max(c.offset.y as f32);
            b.max.x = b.max.x.min((c.offset.x + c.extent.width as i32) as f32);
            b.max.y = b.max.y.min((c.offset.y + c.extent.height as i32) as f32);
        }
        (b.min.x < b.max.x && b.min.y < b.max.y).then_some(b)
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.min.x < other.max.x
            && other.min.x < self.max.x
            && self.min.y < other.max.y
            && other.min.y < self.max.y
    }
}

/// What a [`DrawList`] item can touch on screen, so items that do not touch
/// can share a batch whatever lies between them in the draw order.
pub trait Footprint: VertexDescription {
    /// An instance's whole area, or a vertex's point: an item drawn from
    /// vertices covers the box around them.
    fn footprint(&self) -> Bounds;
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
    /// Where its items are on screen (a marker's area for a custom draw), and
    /// the box around them.
    items: Vec<Bounds>,
    area: Bounds,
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
            scratch_vertices: Vec::new(),
            scratch_indices: Vec::new(),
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

    /// A new batch at `at` in the draw order, reusing an old one's vectors.
    fn insert_batch(
        &mut self,
        at: usize,
        mat_type: MatType,
        layer: Layer,
        clip: Option<Rect2D>,
        custom: Option<CustomDraw>,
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
                items: Vec::new(),
                area: Bounds::EMPTY,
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
            batch.items.clear();
            batch.area = Bounds::EMPTY;
            #[cfg(debug_assertions)]
            {
                batch.instance_type = None;
            }
        }
        self.len += 1;
        self.batches[at..self.len].rotate_right(1);
        &mut self.batches[at]
    }

    /// The batch an item covering `bounds` goes into, `None` if `clip` leaves
    /// nothing of it: the earliest of its material and clip that no batch
    /// after it overlaps, else a new one right after the last that does. Never
    /// one of another layer: each layer is drawn in a pass of its own.
    fn batch_for<T: VertexDescription>(
        &mut self,
        mat_type: MatType,
        clip: Option<Rect2D>,
        layer: Layer,
        bounds: Bounds,
    ) -> Option<&mut DrawBatch> {
        let bounds = bounds.clipped(clip)?;
        let first = self.layer_start(layer);
        let active = self.active();
        let mut found = None;
        // No batch from `clear` on overlaps the item.
        let mut clear = active.len();
        for i in (first..active.len()).rev() {
            if !active[i].takes(mat_type, clip) {
                continue;
            }
            if active[i + 1..clear].iter().any(|b| b.covers(&bounds)) {
                break;
            }
            found = Some(i);
            clear = i + 1;
        }
        let batch = match found {
            Some(i) => &mut self.batches[i],
            None => {
                let at = self.after_cover(first, clear, &bounds);
                self.insert_batch(at, mat_type, layer, clip, None)
            }
        };
        batch.place(bounds);
        #[cfg(debug_assertions)]
        {
            let ty = TypeId::of::<T>();
            assert!(batch.instance_type.is_none_or(|t| t == ty));
            batch.instance_type = Some(ty);
        }
        Some(batch)
    }

    /// The first batch of `layer`, which the roots added last belong to.
    fn layer_start(&self, layer: Layer) -> usize {
        self.active()
            .iter()
            .rposition(|b| b.layer != layer)
            .map_or(0, |i| i + 1)
    }

    /// Right after the last batch before `end` (and from `first` on) that
    /// overlaps `bounds`, else `first`.
    fn after_cover(&self, first: usize, end: usize, bounds: &Bounds) -> usize {
        self.batches[first..end]
            .iter()
            .rposition(|b| b.covers(bounds))
            .map_or(first, |i| first + i + 1)
    }

    pub fn add<T: Footprint>(&mut self, mat_type: MatType, to_add: T, info: &DrawInfo) {
        if !to_add.is_visible() {
            return;
        }
        let Some(batch) = self.batch_for::<T>(mat_type, info.clip, info.layer, to_add.footprint())
        else {
            return;
        };
        // Instances are `#[repr(C)]` without padding, as their materials read them.
        let bytes = unsafe { as_bytes(std::slice::from_ref(&to_add)) };
        batch.instance_data.extend_from_slice(bytes);
    }

    /// One item drawn from vertices and indices instead of instances, for the
    /// materials drawn as lists. It goes into a batch once the returned
    /// [`Batch`] is dropped, when its bounds are known.
    pub fn batch_data<T: Footprint>(&mut self, mat_type: MatType, info: &DrawInfo) -> Batch<'_, T> {
        self.scratch_vertices.clear();
        self.scratch_indices.clear();
        Batch {
            mat_type,
            clip: info.clip,
            layer: info.layer,
            bounds: Bounds::EMPTY,
            list: self,
            vertex: PhantomData,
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
        let layer = info.layer;
        let bounds = Bounds::of_rect(area)
            .clipped(info.clip)
            .unwrap_or(Bounds::EMPTY);
        let at = self.after_cover(self.layer_start(layer), self.len, &bounds);
        self.insert_batch(at, MatType::Basic, layer, info.clip, Some(custom))
            .place(bounds);
    }

    /// The material of each draw in order, `None` for a custom draw.
    pub fn draws(&self) -> impl Iterator<Item = Option<MatType>> + '_ {
        self.active()
            .iter()
            .map(|batch| batch.custom.is_none().then_some(batch.mat_type))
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

impl DrawBatch {
    fn takes(&self, mat_type: MatType, clip: Option<Rect2D>) -> bool {
        self.custom.is_none() && self.mat_type == mat_type && self.clip == clip
    }

    /// Whether one of its items overlaps `bounds`, so an item there cannot
    /// be drawn before this batch.
    fn covers(&self, bounds: &Bounds) -> bool {
        self.area.overlaps(bounds) && self.items.iter().any(|item| item.overlaps(bounds))
    }

    fn place(&mut self, bounds: Bounds) {
        self.items.push(bounds);
        self.area = self.area.union(bounds);
    }
}

/// One item of vertices and indices, for materials drawn as lists. Its data
/// joins a batch when it is dropped.
pub struct Batch<'a, T: Footprint> {
    list: &'a mut DrawList,
    mat_type: MatType,
    clip: Option<Rect2D>,
    layer: Layer,
    bounds: Bounds,
    vertex: PhantomData<T>,
}

impl<T: Footprint> Batch<'_, T> {
    fn first(&self) -> u32 {
        (self.list.scratch_vertices.len() / size_of::<T>()) as u32
    }

    fn push_vertices(&mut self, vertices: &[T]) {
        for vertex in vertices {
            self.bounds = self.bounds.union(vertex.footprint());
        }
        // Vertices are `#[repr(C)]` without padding, as their description says.
        let bytes = unsafe { as_bytes(vertices) };
        self.list.scratch_vertices.extend_from_slice(bytes);
    }

    /// Triangles over `vertices`, each as three indices into them.
    pub fn push_triangles(
        &mut self,
        vertices: impl IntoIterator<Item = T>,
        triangles: &[[u32; 3]],
    ) {
        let first = self.first();
        for vertex in vertices {
            self.push_vertices(&[vertex]);
        }
        self.list
            .scratch_indices
            .extend(triangles.iter().flatten().map(|&i| first + i));
    }

    /// A quad as the triangles 0 1 2 and 1 2 3, so corners 0 and 3 are opposite.
    pub fn push_rect(&mut self, corners: &[T; 4]) {
        let first = self.first();
        self.push_vertices(corners);
        self.list.scratch_indices.extend_from_slice(&[
            first,
            first + 1,
            first + 2,
            first + 1,
            first + 2,
            first + 3,
        ]);
    }
}

impl<T: Footprint> Drop for Batch<'_, T> {
    fn drop(&mut self) {
        let list = &mut *self.list;
        if list.scratch_indices.is_empty() {
            return;
        }
        let vertices = std::mem::take(&mut list.scratch_vertices);
        let indices = std::mem::take(&mut list.scratch_indices);
        if let Some(batch) = list.batch_for::<T>(self.mat_type, self.clip, self.layer, self.bounds)
        {
            let base = (batch.vertex_data.len() / size_of::<T>()) as u32;
            batch.vertex_data.extend_from_slice(&vertices);
            batch.index_data.extend(indices.iter().map(|&i| base + i));
        }
        list.scratch_vertices = vertices;
        list.scratch_indices = indices;
    }
}
