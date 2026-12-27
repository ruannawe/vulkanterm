use crate::{swapchain::SwapchainResources, GpuError, RgbaColor};
use ash::vk;
use vt_atlas::TextBatch;

#[derive(Default)]
struct Upload {
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    capacity: u64,
    shadow: Vec<u32>,
    content: Option<(u64, RgbaColor)>,
}

impl Upload {
    unsafe fn destroy(&mut self, device: &ash::Device) {
        device.destroy_buffer(self.buffer, None);
        device.free_memory(self.memory, None);
        *self = Self::default();
    }

    // Only called after the fence for this frame slot has signaled.
    unsafe fn write(
        &mut self,
        device: &ash::Device,
        properties: &vk::PhysicalDeviceMemoryProperties,
        set: vk::DescriptorSet,
        words: &[u32],
    ) -> Result<(), GpuError> {
        let bytes = (std::mem::size_of_val(words) as u64).next_power_of_two();
        // Vulkan guarantees at least 128 MiB for a storage buffer range.
        if bytes > 128 * 1024 * 1024 {
            return Err(GpuError::TextTooLarge);
        }
        if self.capacity < bytes {
            self.destroy(device);
            self.buffer = device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(bytes)
                    .usage(vk::BufferUsageFlags::STORAGE_BUFFER),
                None,
            )?;
            let req = device.get_buffer_memory_requirements(self.buffer);
            let flags =
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            let index = (0..properties.memory_type_count)
                .find(|&i| {
                    req.memory_type_bits & (1 << i) != 0
                        && properties.memory_types[i as usize]
                            .property_flags
                            .contains(flags)
                })
                .ok_or(GpuError::NoUploadMemory)?;
            self.memory = device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(index),
                None,
            )?;
            device.bind_buffer_memory(self.buffer, self.memory, 0)?;
            self.capacity = bytes;
            let info = [vk::DescriptorBufferInfo::default()
                .buffer(self.buffer)
                .range(bytes)];
            device.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&info)],
                &[],
            );
        }
        let ptr = device
            .map_memory(self.memory, 0, bytes, vk::MemoryMapFlags::empty())?
            .cast::<u32>();
        // Shadow is private to this fence slot. Newly allocated memory is uninitialized.
        let mut sent = 0;
        for (i, chunk) in words.chunks(64).enumerate() {
            let start = i * 64;
            if self.shadow.get(start..start + chunk.len()) != Some(chunk) {
                std::ptr::copy_nonoverlapping(chunk.as_ptr(), ptr.add(start), chunk.len());
                sent += chunk.len() * 4;
            }
        }
        self.shadow.clear();
        self.shadow.extend_from_slice(words);
        tracing::trace!(sent, "storage bytes written");
        device.unmap_memory(self.memory);
        Ok(())
    }
}

pub(crate) struct TextPipeline {
    device: ash::Device,
    descriptor_layout: vk::DescriptorSetLayout,
    pool: vk::DescriptorPool,
    sets: Vec<vk::DescriptorSet>,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    uploads: Vec<Upload>,
}

impl TextPipeline {
    pub unsafe fn new(
        device: &ash::Device,
        sc: &SwapchainResources,
        frames: usize,
    ) -> Result<Self, GpuError> {
        // Own each handle immediately so partial initialization also runs Drop.
        let mut text = Self {
            device: device.clone(),
            descriptor_layout: Default::default(),
            pool: Default::default(),
            sets: Vec::new(),
            layout: Default::default(),
            pipeline: Default::default(),
            uploads: (0..frames).map(|_| Upload::default()).collect(),
        };
        let bindings = [vk::DescriptorSetLayoutBinding::default()
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)];
        text.descriptor_layout = device.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
            None,
        )?;
        let sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(frames as u32)];
        text.pool = device.create_descriptor_pool(
            &vk::DescriptorPoolCreateInfo::default()
                .max_sets(frames as u32)
                .pool_sizes(&sizes),
            None,
        )?;
        let layouts = vec![text.descriptor_layout; frames];
        text.sets = device.allocate_descriptor_sets(
            &vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(text.pool)
                .set_layouts(&layouts),
        )?;
        text.layout = device.create_pipeline_layout(
            &vk::PipelineLayoutCreateInfo::default().set_layouts(&layouts[..1]),
            None,
        )?;
        text.pipeline = text.create_pipeline(sc)?;
        Ok(text)
    }

    unsafe fn create_pipeline(&self, sc: &SwapchainResources) -> Result<vk::Pipeline, vk::Result> {
        let module = |bytes: &[u8]| {
            let code =
                ash::util::read_spv(&mut std::io::Cursor::new(bytes)).expect("compiled shader");
            self.device
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)
        };
        let vert = module(include_bytes!(concat!(env!("OUT_DIR"), "/text.vert.spv")))?;
        let frag = module(include_bytes!(concat!(env!("OUT_DIR"), "/text.frag.spv")))
            .inspect_err(|_| self.device.destroy_shader_module(vert, None))?;
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert)
                .name(c"main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag)
                .name(c"main"),
        ];
        let input = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);
        let viewports = [vk::Viewport::default()
            .width(sc.extent.width as f32)
            .height(sc.extent.height as f32)
            .max_depth(1.0)];
        let scissors = [vk::Rect2D::default().extent(sc.extent)];
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewports(&viewports)
            .scissors(&scissors);
        let raster = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0);
        let samples = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(true)
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
            .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
            .src_alpha_blend_factor(vk::BlendFactor::ONE)
            .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&attachments);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&samples)
            .color_blend_state(&blend)
            .layout(self.layout)
            .render_pass(sc.render_pass);
        let result =
            self.device
                .create_graphics_pipelines(vk::PipelineCache::null(), &[info], None);
        self.device.destroy_shader_module(vert, None);
        self.device.destroy_shader_module(frag, None);
        result.map(|p| p[0]).map_err(|(partial, err)| {
            for p in partial {
                self.device.destroy_pipeline(p, None);
            }
            err
        })
    }

    pub unsafe fn prepare(
        &mut self,
        frame: usize,
        properties: &vk::PhysicalDeviceMemoryProperties,
        sc: &SwapchainResources,
        batch: &TextBatch,
        foreground: RgbaColor,
    ) -> Result<(), GpuError> {
        // Each slot owns its storage. Swapchain recreation drops the pipeline,
        // so the framebuffer geometry and format stay fixed for this cache.
        let upload = &mut self.uploads[frame];
        let content = (batch.revision(), foreground);
        if upload.content == Some(content) {
            return Ok(());
        }
        upload.content = None;
        // Matches the std430 header and eight words per instance in text.vert.
        let count = batch.glyphs().len();
        if count > (128 * 1024 * 1024 / 4 - 8 - batch.pixels().len()) / 8 {
            return Err(GpuError::TextTooLarge);
        }
        // Keep atlas offsets stable as the number of instances changes.
        let slots = count.next_power_of_two().max(256);
        let slots = if 8 + 8 * slots + batch.pixels().len() <= 128 * 1024 * 1024 / 4 {
            slots
        } else {
            count
        };
        let mut words = Vec::with_capacity(8 + 8 * slots + batch.pixels().len());
        words.extend([
            sc.extent.width,
            sc.extent.height,
            batch.size().width,
            8 * slots as u32,
        ]);
        words.extend(
            foreground
                .to_clear_float32(sc.is_srgb(), false)
                .map(f32::to_bits),
        );
        for glyph in batch.glyphs() {
            let r = glyph.region;
            let fx = glyph.motion;
            // Keep the static and animated paths at eight words per instance.
            let pack = |low: u16, high: u16| u32::from(low) | (u32::from(high) << 16);
            words.extend([
                glyph.x as u32,
                glyph.y as u32,
                pack(r.x, u16::from_le_bytes([fx.mode, fx.piece])),
                pack(r.y, fx.phase),
                pack(r.width, fx.cell),
                pack(r.height, fx.pitch),
                if glyph.material {
                    4
                } else if glyph.radius > 0 {
                    4 + u32::from(glyph.radius)
                } else if glyph.solid {
                    3
                } else if r.is_color {
                    1
                } else if glyph.tint.is_some() {
                    2
                } else {
                    0
                },
                glyph
                    .tint
                    .map_or(0, |[r, g, b]| u32::from_le_bytes([r, g, b, glyph.alpha])),
            ]);
        }
        words.resize(8 + 8 * slots, 0);
        words.extend_from_slice(batch.pixels());
        upload.write(&self.device, properties, self.sets[frame], &words)?;
        upload.content = Some(content);
        Ok(())
    }

    pub unsafe fn draw(&self, cmd: vk::CommandBuffer, frame: usize, count: u32) {
        let bind = vk::PipelineBindPoint::GRAPHICS;
        self.device.cmd_bind_pipeline(cmd, bind, self.pipeline);
        self.device
            .cmd_bind_descriptor_sets(cmd, bind, self.layout, 0, &[self.sets[frame]], &[]);
        self.device.cmd_draw(cmd, 4, count, 0, 0);
    }
}

impl Drop for TextPipeline {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_pipeline(self.pipeline, None);
            self.device.destroy_pipeline_layout(self.layout, None);
            self.device.destroy_descriptor_pool(self.pool, None);
            self.device
                .destroy_descriptor_set_layout(self.descriptor_layout, None);
            for upload in &mut self.uploads {
                upload.destroy(&self.device);
            }
        }
    }
}
