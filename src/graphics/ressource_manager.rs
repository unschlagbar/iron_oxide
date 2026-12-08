use std::io::Cursor;

use pyronyx::vk::{
    self, BorderColor, Buffer, CommandBuffer, CommandPool, CompareOp, DescriptorBufferInfo,
    DescriptorImageInfo, DescriptorPool, DescriptorPoolCreateInfo, DescriptorPoolSize,
    DescriptorSet, DescriptorSetAllocateInfo, DescriptorSetLayout, DescriptorType, Device,
    Extent2D, Extent3D, FALSE, Filter, Format, ImageCreateInfo, ImageLayout, ImageTiling,
    ImageUsageFlags, ImageView, Rect2D, RenderPass, Sampler, SamplerAddressMode, SamplerCreateInfo,
    SamplerMipmapMode, TRUE, WriteDescriptorSet,
};

use crate::{
    graphics::{CustomDraw, DrawList, Material, MemManager, TextureAtlas, VkBase, VulkanImage},
    primitives::{Matrix4, Vec2},
    ui::{
        FontImage, ImageEncoding, Layer,
        materials::{AtlasInstance, LineInstance, MSDFVertex, ShadowInstance, UiInstance},
    },
};

pub const MAX_IMGS: u32 = 3;

/// Host-visible memory every buffer is sub-allocated from: the per-frame
/// draw data, and while an image uploads, its staging copy.
const HOST_VISIBLE_POOL: u64 = 16 << 20;
/// Device-local memory every texture is sub-allocated from.
const DEVICE_LOCAL_POOL: u64 = 32 << 20;
/// Slots in `MemManager::memory_pool`. The host-visible one stays mapped.
pub const HOST_VISIBLE_SLOT: usize = 0;
pub const DEVICE_LOCAL_SLOT: usize = 1;
/// Per [`MatType`], the image set each material binds: 0 for none, otherwise
/// 1 + its index in `[image_view, msdf_view, atlas_view]` of `create_desc_sets`.
const UI_MATERIAL_SETS: [usize; 6] = [0, 3, 0, 4, 2, 0];

#[derive(Debug)]
pub struct Resources {
    pub mem_manager: MemManager,
    pub materials: Vec<Material>,
    /// What the ui tree draws, rebuilt when it is dirty.
    pub ui: DrawList,
    /// What the application draws through `Ui::overlay`, rebuilt every frame.
    pub overlay: DrawList,

    pub desc_pool: DescriptorPool,
    pub ubo_set: DescriptorSet,

    pub sampler: Sampler,
    pub sampler_smooth: Sampler,
    pub texture_atlas: TextureAtlas,
}

impl Resources {
    pub fn new(base: &VkBase) -> Self {
        let mut mem_manager = MemManager::new(base);
        mem_manager.allocate_memory(
            base,
            mem_manager.host_visible,
            HOST_VISIBLE_POOL,
            HOST_VISIBLE_SLOT,
        );
        mem_manager.allocate_memory(
            base,
            mem_manager.device_local,
            DEVICE_LOCAL_POOL,
            DEVICE_LOCAL_SLOT,
        );

        mem_manager.map_memory(base, HOST_VISIBLE_SLOT, 0, u64::MAX);

        let pool_sizes = [
            DescriptorPoolSize {
                ty: DescriptorType::UniformBuffer,
                descriptor_count: 1,
            },
            DescriptorPoolSize {
                ty: DescriptorType::CombinedImageSampler,
                descriptor_count: MAX_IMGS,
            },
        ];

        let create_info = DescriptorPoolCreateInfo {
            pool_size_count: pool_sizes.len() as _,
            pool_sizes: pool_sizes.as_ptr(),
            max_sets: MAX_IMGS + 1,
            ..Default::default()
        };

        let desc_pool = base
            .device
            .create_descriptor_pool(&create_info, None)
            .unwrap();

        let create_info = SamplerCreateInfo {
            mag_filter: Filter::Nearest,
            min_filter: Filter::Nearest,
            mipmap_mode: SamplerMipmapMode::Nearest,
            address_mode_u: SamplerAddressMode::ClampToBorder,
            address_mode_v: SamplerAddressMode::ClampToBorder,
            address_mode_w: SamplerAddressMode::ClampToBorder,
            mip_lod_bias: 0.0,
            anisotropy_enable: FALSE,
            max_anisotropy: 0.0,
            compare_enable: FALSE,
            compare_op: CompareOp::Always,
            min_lod: 0.0,
            max_lod: 0.0,
            border_color: BorderColor::FloatTransparentBlack,
            unnormalized_coordinates: TRUE,
            ..Default::default()
        };

        let sampler = base.device.create_sampler(&create_info, None).unwrap();

        let create_info = SamplerCreateInfo {
            mag_filter: Filter::Linear,
            min_filter: Filter::Linear,
            mipmap_mode: SamplerMipmapMode::Nearest,
            address_mode_u: SamplerAddressMode::ClampToBorder,
            address_mode_v: SamplerAddressMode::ClampToBorder,
            address_mode_w: SamplerAddressMode::ClampToBorder,
            mip_lod_bias: 0.0,
            anisotropy_enable: FALSE,
            max_anisotropy: 0.0,
            compare_enable: FALSE,
            compare_op: CompareOp::Always,
            min_lod: 0.0,
            max_lod: 0.0,
            border_color: BorderColor::FloatTransparentBlack,
            unnormalized_coordinates: TRUE,
            ..Default::default()
        };

        let sampler_smooth = base.device.create_sampler(&create_info, None).unwrap();
        let texture_atlas = TextureAtlas::new(Vec2::new(256, 256));

        Self {
            mem_manager,
            ui: DrawList::new(),
            overlay: DrawList::new(),
            materials: Vec::new(),

            desc_pool,
            ubo_set: DescriptorSet::null(),

            sampler,
            sampler_smooth,
            texture_atlas,
        }
    }

    /// Adds the ui's materials, in [`MatType`] order.
    pub fn add_ui_materials(
        &mut self,
        base: &VkBase,
        window_size: Extent2D,
        render_pass: RenderPass,
        ubo_layout: DescriptorSetLayout,
        img_layout: DescriptorSetLayout,
    ) {
        let ubo = &[ubo_layout];
        let ubo_img = &[ubo_layout, img_layout];
        let atlas_vert = include_bytes!("../../spv/ui/atlas_texture.vert.spv").as_ref();

        self.add_mat(Material::new_slang::<UiInstance>(
            base,
            window_size,
            render_pass,
            ubo,
            include_bytes!("../../spv/ui/basic.spv"),
        ));
        self.add_mat(Material::new::<AtlasInstance>(
            base,
            window_size,
            render_pass,
            ubo_img,
            (atlas_vert, include_bytes!("../../spv/ui/bitmap.frag.spv")),
        ));
        self.add_mat(Material::new::<ShadowInstance>(
            base,
            window_size,
            render_pass,
            ubo,
            (
                include_bytes!("../../spv/ui/shadow.vert.spv"),
                include_bytes!("../../spv/ui/shadow.frag.spv"),
            ),
        ));
        self.add_mat(Material::new::<AtlasInstance>(
            base,
            window_size,
            render_pass,
            ubo_img,
            (
                atlas_vert,
                include_bytes!("../../spv/ui/atlas_texture.frag.spv"),
            ),
        ));
        self.add_mat(Material::new_slang_list::<MSDFVertex>(
            base,
            window_size,
            render_pass,
            ubo_img,
            include_bytes!("../../spv/ui/msdf_vert.spv"),
        ));
        self.add_mat(Material::new_slang::<LineInstance>(
            base,
            window_size,
            render_pass,
            ubo,
            include_bytes!("../../spv/ui/line.spv"),
        ));
        debug_assert_eq!(self.materials.len(), UI_MATERIAL_SETS.len());
    }

    /// Call after [`Resources::add_ui_materials`].
    pub fn create_desc_sets(
        &mut self,
        device: &Device,
        ubo_layout: DescriptorSetLayout,
        img_layout: DescriptorSetLayout,
        uniform_buffer: Buffer,
        image_view: ImageView,
        msdf_view: ImageView,
        atlas_view: ImageView,
    ) {
        let layouts = [ubo_layout, img_layout, img_layout, img_layout];
        let allocate_info = DescriptorSetAllocateInfo {
            descriptor_pool: self.desc_pool,
            descriptor_set_count: layouts.len() as u32,
            set_layouts: layouts.as_ptr(),
            ..Default::default()
        };

        let mut sets = vec![DescriptorSet::null(); layouts.len()];
        device
            .allocate_descriptor_sets(&allocate_info, &mut sets)
            .unwrap();

        self.ubo_set = sets[0];

        debug_assert_eq!(self.materials.len(), UI_MATERIAL_SETS.len());

        for (mat, &set) in self.materials.iter_mut().zip(&UI_MATERIAL_SETS) {
            if set != 0 {
                mat.desc_set = sets[set - 1];
            }
        }

        let buffer_info = DescriptorBufferInfo {
            buffer: uniform_buffer,
            offset: 0,
            range: size_of::<Matrix4>() as u64,
        };

        let image_info = DescriptorImageInfo {
            sampler: self.sampler_smooth,
            image_view,
            image_layout: ImageLayout::ShaderReadOnlyOptimal,
        };

        let msdf_info = DescriptorImageInfo {
            sampler: self.sampler_smooth,
            image_view: msdf_view,
            image_layout: ImageLayout::ShaderReadOnlyOptimal,
        };

        let atlas_image_info = DescriptorImageInfo {
            sampler: self.sampler_smooth,
            image_view: atlas_view,
            image_layout: ImageLayout::ShaderReadOnlyOptimal,
        };

        let descriptor_writes = [
            WriteDescriptorSet {
                dst_set: sets[0],
                dst_binding: 0,
                dst_array_element: 0,
                descriptor_type: DescriptorType::UniformBuffer,
                descriptor_count: 1,
                buffer_info: &buffer_info,
                ..Default::default()
            },
            WriteDescriptorSet {
                dst_set: sets[1],
                dst_binding: 0,
                dst_array_element: 0,
                descriptor_type: DescriptorType::CombinedImageSampler,
                descriptor_count: 1,
                image_info: &image_info,
                ..Default::default()
            },
            WriteDescriptorSet {
                dst_set: sets[2],
                dst_binding: 0,
                dst_array_element: 0,
                descriptor_type: DescriptorType::CombinedImageSampler,
                descriptor_count: 1,
                image_info: &msdf_info,
                ..Default::default()
            },
            WriteDescriptorSet {
                dst_set: sets[3],
                dst_binding: 0,
                dst_array_element: 0,
                descriptor_type: DescriptorType::CombinedImageSampler,
                descriptor_count: 1,
                image_info: &atlas_image_info,
                ..Default::default()
            },
        ];

        device.update_descriptor_sets(&descriptor_writes, &[]);
    }

    pub fn add_mat(&mut self, material: Material) {
        self.materials.push(material);
    }

    /// Records the ui.
    pub fn draw(&self, cmd: CommandBuffer, clip: Rect2D) {
        self.draw_with(cmd, clip, &mut |_| {});
    }

    /// Records the ui with the overlay between its base layer and the layers
    /// above. See [`DrawList::draw`].
    pub fn draw_with(&self, cmd: CommandBuffer, clip: Rect2D, custom: &mut dyn FnMut(CustomDraw)) {
        let (materials, set) = (&self.materials, self.ubo_set);
        self.ui
            .draw(cmd, clip, materials, set, Layer::Base..=Layer::Base, custom);
        self.overlay
            .draw(cmd, clip, materials, set, Layer::Base..=Layer::Drag, custom);
        self.ui.draw(
            cmd,
            clip,
            materials,
            set,
            Layer::Overlay..=Layer::Drag,
            custom,
        );
    }

    pub fn upload_font_atlas(
        &mut self,
        base: &VkBase,
        cmd_pool: CommandPool,
        atlas: &FontImage,
    ) -> VulkanImage {
        assert_eq!(
            atlas.encoding,
            ImageEncoding::Png,
            "font atlas must be png encoded"
        );
        let mut decoder = png::Decoder::new(Cursor::new(atlas.data));
        // The arfont checksum already covers every byte of the png.
        decoder.ignore_checksums(true);
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();

        // R8G8B8 has no optimal-tiling support on most GPUs, so 24 bit pixels
        // get expanded to RGBA with an opaque alpha channel.
        let format = match info.color_type {
            png::ColorType::Rgba => Format::R8G8B8A8Unorm,
            png::ColorType::Rgb => {
                let mut rgba = vec![255; (info.width * info.height) as usize * 4];
                for (dst, src) in rgba
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(buf.as_chunks::<3>().0)
                {
                    dst[..3].copy_from_slice(src);
                }
                buf = rgba;
                Format::R8G8B8A8Unorm
            }
            png::ColorType::Grayscale => Format::R8Unorm,
            other => panic!("unsupported font atlas color type {other:?}"),
        };

        let create_info = ImageCreateInfo {
            image_type: vk::ImageType::Type2D,
            format,
            extent: Extent3D {
                width: info.width,
                height: info.height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: vk::SampleCountFlags::Type1,
            tiling: ImageTiling::Optimal,
            usage: ImageUsageFlags::TransferDst | ImageUsageFlags::Sampled,
            ..Default::default()
        };

        let mut image = VulkanImage::create(base, &create_info);
        self.mem_manager.upload_image(
            base,
            DEVICE_LOCAL_SLOT,
            cmd_pool,
            &mut image,
            ImageLayout::ShaderReadOnlyOptimal,
            &buf,
        );
        image.create_view(base);
        image
    }

    /// The rectangles `Canvas` elements reserved in the last `Ui::update`, in
    /// draw order.
    pub fn destroy(&mut self, base: &VkBase) {
        for mat in &mut self.materials {
            mat.destroy(&base.device);
        }

        self.ui.destroy(base);
        self.overlay.destroy(base);
        self.texture_atlas.destroy(&base.device);
        self.mem_manager.destroy(base);

        base.device.destroy_sampler(self.sampler, None);
        base.device.destroy_sampler(self.sampler_smooth, None);
        base.device.destroy_descriptor_pool(self.desc_pool, None);
    }
}
