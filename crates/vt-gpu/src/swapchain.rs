use ash::{khr, vk};
use tracing::debug;

use crate::{GpuError, SurfaceExtent};

pub(crate) struct QueueFamilyIndices {
    pub graphics: u32,
    pub present: u32,
}

pub(crate) struct SwapchainResources {
    pub swapchain: vk::SwapchainKHR,
    pub format: vk::SurfaceFormatKHR,
    pub composite_alpha: vk::CompositeAlphaFlagsKHR,
    pub extent: vk::Extent2D,
    pub render_pass: vk::RenderPass,
    pub image_views: Vec<vk::ImageView>,
    pub framebuffers: Vec<vk::Framebuffer>,
    /// One semaphore per swapchain image so presentation never races with reuse.
    pub render_finished_semaphores: Vec<vk::Semaphore>,
}

impl SwapchainResources {
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn create(
        device: &ash::Device,
        physical_device: vk::PhysicalDevice,
        surface_loader: &khr::surface::Instance,
        swapchain_loader: &khr::swapchain::Device,
        surface: vk::SurfaceKHR,
        queues: &QueueFamilyIndices,
        requested_extent: SurfaceExtent,
        old_swapchain: vk::SwapchainKHR,
    ) -> Result<Self, GpuError> {
        let capabilities =
            surface_loader.get_physical_device_surface_capabilities(physical_device, surface)?;
        let formats =
            surface_loader.get_physical_device_surface_formats(physical_device, surface)?;
        let present_modes =
            surface_loader.get_physical_device_surface_present_modes(physical_device, surface)?;

        let format = choose_surface_format(&formats)?;
        let present_mode = choose_present_mode(&present_modes);
        let composite_alpha = choose_composite_alpha(capabilities.supported_composite_alpha);
        let extent = choose_extent(&capabilities, requested_extent);

        let mut min_image_count = capabilities.min_image_count.saturating_add(1);
        if capabilities.max_image_count > 0 && min_image_count > capabilities.max_image_count {
            min_image_count = capabilities.max_image_count;
        }

        let family_indices = [queues.graphics, queues.present];
        let (sharing_mode, queue_family_indices): (vk::SharingMode, &[u32]) =
            if queues.graphics != queues.present {
                (vk::SharingMode::CONCURRENT, &family_indices)
            } else {
                (vk::SharingMode::EXCLUSIVE, &[])
            };

        let create_info = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count(min_image_count)
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .image_sharing_mode(sharing_mode)
            .queue_family_indices(queue_family_indices)
            .pre_transform(capabilities.current_transform)
            .composite_alpha(composite_alpha)
            .present_mode(present_mode)
            .clipped(true)
            .old_swapchain(old_swapchain);

        let swapchain = swapchain_loader.create_swapchain(&create_info, None)?;
        let images = swapchain_loader.get_swapchain_images(swapchain)?;

        debug!(
            width = extent.width,
            height = extent.height,
            images = images.len(),
            ?format,
            ?composite_alpha,
            ?present_mode,
            "created Vulkan swapchain"
        );

        let render_pass = create_render_pass(device, format.format)?;

        let mut image_views = Vec::with_capacity(images.len());
        let mut framebuffers = Vec::with_capacity(images.len());
        let mut render_finished_semaphores = Vec::with_capacity(images.len());

        let result: Result<(), GpuError> = (|| {
            for &image in &images {
                let view_info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(format.format)
                    .components(vk::ComponentMapping {
                        r: vk::ComponentSwizzle::IDENTITY,
                        g: vk::ComponentSwizzle::IDENTITY,
                        b: vk::ComponentSwizzle::IDENTITY,
                        a: vk::ComponentSwizzle::IDENTITY,
                    })
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    });
                let view = device.create_image_view(&view_info, None)?;
                image_views.push(view);

                let attachments = [view];
                let fb_info = vk::FramebufferCreateInfo::default()
                    .render_pass(render_pass)
                    .attachments(&attachments)
                    .width(extent.width)
                    .height(extent.height)
                    .layers(1);
                let fb = device.create_framebuffer(&fb_info, None)?;
                framebuffers.push(fb);

                let sem = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
                render_finished_semaphores.push(sem);
            }
            Ok(())
        })();

        if let Err(err) = result {
            for sem in render_finished_semaphores {
                device.destroy_semaphore(sem, None);
            }
            for fb in framebuffers {
                device.destroy_framebuffer(fb, None);
            }
            for view in image_views {
                device.destroy_image_view(view, None);
            }
            device.destroy_render_pass(render_pass, None);
            swapchain_loader.destroy_swapchain(swapchain, None);
            return Err(err);
        }

        Ok(Self {
            swapchain,
            format,
            composite_alpha,
            extent,
            render_pass,
            image_views,
            framebuffers,
            render_finished_semaphores,
        })
    }

    pub(crate) fn is_srgb(&self) -> bool {
        matches!(
            self.format.format,
            vk::Format::B8G8R8A8_SRGB | vk::Format::R8G8B8A8_SRGB
        )
    }

    pub(crate) fn is_premultiplied(&self) -> bool {
        self.composite_alpha == vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED
    }

    pub(crate) unsafe fn destroy(
        &mut self,
        device: &ash::Device,
        swapchain_loader: &khr::swapchain::Device,
    ) {
        for sem in self.render_finished_semaphores.drain(..) {
            device.destroy_semaphore(sem, None);
        }
        for fb in self.framebuffers.drain(..) {
            device.destroy_framebuffer(fb, None);
        }
        for view in self.image_views.drain(..) {
            device.destroy_image_view(view, None);
        }
        if self.render_pass != vk::RenderPass::null() {
            device.destroy_render_pass(self.render_pass, None);
            self.render_pass = vk::RenderPass::null();
        }
        if self.swapchain != vk::SwapchainKHR::null() {
            swapchain_loader.destroy_swapchain(self.swapchain, None);
            self.swapchain = vk::SwapchainKHR::null();
        }
    }
}

unsafe fn create_render_pass(
    device: &ash::Device,
    format: vk::Format,
) -> Result<vk::RenderPass, vk::Result> {
    let color_attachment = vk::AttachmentDescription::default()
        .format(format)
        .samples(vk::SampleCountFlags::TYPE_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::PRESENT_SRC_KHR);

    let color_attachment_ref = vk::AttachmentReference::default()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);

    let color_attachments = [color_attachment_ref];
    let subpass = vk::SubpassDescription::default()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(&color_attachments);

    let dependency = vk::SubpassDependency::default()
        .src_subpass(vk::SUBPASS_EXTERNAL)
        .dst_subpass(0)
        .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
        .src_access_mask(vk::AccessFlags::empty())
        .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
        .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE);

    let attachments = [color_attachment];
    let subpasses = [subpass];
    let dependencies = [dependency];
    let rp_info = vk::RenderPassCreateInfo::default()
        .attachments(&attachments)
        .subpasses(&subpasses)
        .dependencies(&dependencies);

    device.create_render_pass(&rp_info, None)
}

fn choose_surface_format(
    formats: &[vk::SurfaceFormatKHR],
) -> Result<vk::SurfaceFormatKHR, GpuError> {
    if formats.is_empty() {
        return Err(GpuError::NoSurfaceFormats);
    }

    // Prefer UNORM with sRGB non-linear color space so compositor alpha blending
    // matches Wayland/Hyprland sRGB expectations cleanly; fall back to SRGB.
    let preferred = [
        (
            vk::Format::B8G8R8A8_UNORM,
            vk::ColorSpaceKHR::SRGB_NONLINEAR,
        ),
        (
            vk::Format::R8G8B8A8_UNORM,
            vk::ColorSpaceKHR::SRGB_NONLINEAR,
        ),
        (vk::Format::B8G8R8A8_SRGB, vk::ColorSpaceKHR::SRGB_NONLINEAR),
        (vk::Format::R8G8B8A8_SRGB, vk::ColorSpaceKHR::SRGB_NONLINEAR),
    ];

    for (fmt, cs) in preferred {
        if let Some(found) = formats
            .iter()
            .copied()
            .find(|f| f.format == fmt && f.color_space == cs)
        {
            return Ok(found);
        }
    }

    Ok(formats[0])
}

fn choose_present_mode(present_modes: &[vk::PresentModeKHR]) -> vk::PresentModeKHR {
    // FIFO is always supported, VSync-locked, and ideal for event-driven Zero Idle Frames.
    if present_modes.contains(&vk::PresentModeKHR::FIFO) {
        vk::PresentModeKHR::FIFO
    } else {
        present_modes
            .first()
            .copied()
            .unwrap_or(vk::PresentModeKHR::FIFO)
    }
}

fn choose_composite_alpha(supported: vk::CompositeAlphaFlagsKHR) -> vk::CompositeAlphaFlagsKHR {
    // Wayland compositors expect pre-multiplied alpha for transparent surfaces.
    let priority = [
        vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
        vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
        vk::CompositeAlphaFlagsKHR::INHERIT,
        vk::CompositeAlphaFlagsKHR::OPAQUE,
    ];

    for flag in priority {
        if supported.contains(flag) {
            return flag;
        }
    }

    vk::CompositeAlphaFlagsKHR::OPAQUE
}

fn choose_extent(
    capabilities: &vk::SurfaceCapabilitiesKHR,
    requested: SurfaceExtent,
) -> vk::Extent2D {
    if capabilities.current_extent.width != u32::MAX
        && capabilities.current_extent.height != u32::MAX
    {
        capabilities.current_extent
    } else {
        vk::Extent2D {
            width: requested.width.clamp(
                capabilities.min_image_extent.width.max(1),
                capabilities.max_image_extent.width.max(1),
            ),
            height: requested.height.clamp(
                capabilities.min_image_extent.height.max(1),
                capabilities.max_image_extent.height.max(1),
            ),
        }
    }
}
