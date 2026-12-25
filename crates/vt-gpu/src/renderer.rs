use crate::text::TextPipeline;
use ash::{khr, vk};
use tracing::{debug, info, warn};
use vt_atlas::TextBatch;

use crate::{
    swapchain::{QueueFamilyIndices, SwapchainResources},
    GpuError, RgbaColor, SurfaceExtent, WaylandRawHandles,
};

const MAX_FRAMES_IN_FLIGHT: usize = 2;

struct FrameSync {
    command_buffer: vk::CommandBuffer,
    image_available: vk::Semaphore,
    in_flight: vk::Fence,
}

/// Core Vulkan renderer for a single Wayland window surface.
pub struct GpuRenderer {
    _entry: ash::Entry,
    instance: ash::Instance,
    surface_loader: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    physical_device: vk::PhysicalDevice,
    queues: QueueFamilyIndices,
    device: ash::Device,
    graphics_queue: vk::Queue,
    present_queue: vk::Queue,
    swapchain_loader: khr::swapchain::Device,
    swapchain: Option<SwapchainResources>,
    command_pool: vk::CommandPool,
    frames: Vec<FrameSync>,
    current_frame: usize,
    desired_extent: SurfaceExtent,
    swapchain_dirty: bool,
    text: Option<TextPipeline>,
}

impl GpuRenderer {
    /// Initializes Vulkan and attaches a swapchain to the provided Wayland surface.
    ///
    /// # Safety
    /// The raw Wayland pointers inside `handles` must remain valid until this
    /// [`GpuRenderer`] is dropped.
    pub unsafe fn new_wayland(
        handles: WaylandRawHandles,
        initial_extent: SurfaceExtent,
    ) -> Result<Self, GpuError> {
        if handles.display.is_null() || handles.surface.is_null() {
            return Err(GpuError::NullWaylandHandle);
        }

        let entry = ash::Entry::load()?;

        let app_info = vk::ApplicationInfo::default()
            .application_name(c"vulkanterm")
            .application_version(vk::make_api_version(0, 0, 1, 0))
            .engine_name(c"vt-gpu")
            .engine_version(vk::make_api_version(0, 0, 1, 0))
            .api_version(vk::API_VERSION_1_2);

        let instance_extensions = [
            khr::surface::NAME.as_ptr(),
            khr::wayland_surface::NAME.as_ptr(),
        ];

        let instance_info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_extension_names(&instance_extensions);

        let instance = entry.create_instance(&instance_info, None)?;

        let surface_loader = khr::surface::Instance::new(&entry, &instance);
        let wayland_loader = khr::wayland_surface::Instance::new(&entry, &instance);

        let surface_info = vk::WaylandSurfaceCreateInfoKHR::default()
            .display(handles.display)
            .surface(handles.surface);
        let surface = wayland_loader.create_wayland_surface(&surface_info, None)?;

        let (physical_device, queues) =
            match pick_physical_device(&instance, &surface_loader, surface) {
                Ok(found) => found,
                Err(err) => {
                    surface_loader.destroy_surface(surface, None);
                    instance.destroy_instance(None);
                    return Err(err);
                }
            };

        let queue_priorities = [1.0_f32];
        let mut queue_create_infos = vec![vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queues.graphics)
            .queue_priorities(&queue_priorities)];
        if queues.present != queues.graphics {
            queue_create_infos.push(
                vk::DeviceQueueCreateInfo::default()
                    .queue_family_index(queues.present)
                    .queue_priorities(&queue_priorities),
            );
        }

        let device_extensions = [khr::swapchain::NAME.as_ptr()];
        let device_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_create_infos)
            .enabled_extension_names(&device_extensions);

        let device = match instance.create_device(physical_device, &device_info, None) {
            Ok(dev) => dev,
            Err(err) => {
                surface_loader.destroy_surface(surface, None);
                instance.destroy_instance(None);
                return Err(err.into());
            }
        };

        let graphics_queue = device.get_device_queue(queues.graphics, 0);
        let present_queue = device.get_device_queue(queues.present, 0);
        let swapchain_loader = khr::swapchain::Device::new(&instance, &device);

        let pool_info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
            .queue_family_index(queues.graphics);
        let command_pool = device.create_command_pool(&pool_info, None)?;

        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(MAX_FRAMES_IN_FLIGHT as u32);
        let command_buffers = device.allocate_command_buffers(&alloc_info)?;

        let mut frames = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
        for cmd in command_buffers {
            let image_available =
                device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
            let in_flight = device.create_fence(
                &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                None,
            )?;
            frames.push(FrameSync {
                command_buffer: cmd,
                image_available,
                in_flight,
            });
        }

        let swapchain = if initial_extent.is_empty() {
            None
        } else {
            Some(SwapchainResources::create(
                &device,
                physical_device,
                &surface_loader,
                &swapchain_loader,
                surface,
                &queues,
                initial_extent,
                vk::SwapchainKHR::null(),
            )?)
        };

        Ok(Self {
            _entry: entry,
            instance,
            surface_loader,
            surface,
            physical_device,
            queues,
            device,
            graphics_queue,
            present_queue,
            swapchain_loader,
            swapchain,
            command_pool,
            frames,
            current_frame: 0,
            desired_extent: initial_extent,
            swapchain_dirty: false,
            text: None,
        })
    }

    /// Marks the swapchain for recreation at the given physical pixel extent.
    pub fn resize(&mut self, extent: SurfaceExtent) {
        if extent != self.desired_extent {
            debug!(
                width = extent.width,
                height = extent.height,
                "GPU resize requested"
            );
            self.desired_extent = extent;
            self.swapchain_dirty = true;
        }
    }

    /// Submits a single frame clearing the window to `background`.
    ///
    /// Called only when the window is dirty (event-driven Zero Idle Frames).
    pub fn render_clear(&mut self, background: RgbaColor) -> Result<(), GpuError> {
        self.render(background, None)
    }

    pub fn render_text(
        &mut self,
        background: RgbaColor,
        foreground: RgbaColor,
        batch: &TextBatch,
    ) -> Result<(), GpuError> {
        self.render(background, Some((foreground, batch)))
    }

    fn render(
        &mut self,
        background: RgbaColor,
        text: Option<(RgbaColor, &TextBatch)>,
    ) -> Result<(), GpuError> {
        if self.desired_extent.is_empty() {
            return Ok(());
        }

        if self.swapchain.is_none() || self.swapchain_dirty {
            self.recreate_swapchain()?;
        }

        let frame_idx = self.current_frame;
        let frame_fence = self.frames[frame_idx].in_flight;
        let image_available = self.frames[frame_idx].image_available;
        let command_buffer = self.frames[frame_idx].command_buffer;

        unsafe {
            self.device
                .wait_for_fences(&[frame_fence], true, u64::MAX)?;

            let sc = self.swapchain.as_ref().expect("swapchain ensured above");
            if let Some((foreground, batch)) = text {
                if self.text.is_none() {
                    self.text = Some(TextPipeline::new(&self.device, sc, self.frames.len())?);
                }
                let properties = self
                    .instance
                    .get_physical_device_memory_properties(self.physical_device);
                self.text.as_mut().unwrap().prepare(
                    frame_idx,
                    &properties,
                    sc,
                    batch,
                    foreground,
                )?;
            }
            let swapchain_handle = sc.swapchain;

            let (image_index, suboptimal) = match self.swapchain_loader.acquire_next_image(
                swapchain_handle,
                u64::MAX,
                image_available,
                vk::Fence::null(),
            ) {
                Ok(pair) => pair,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.swapchain_dirty = true;
                    return self.render(background, text);
                }
                Err(err) => return Err(err.into()),
            };

            self.device.reset_fences(&[frame_fence])?;
            self.device
                .reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty())?;

            let sc = self.swapchain.as_ref().expect("swapchain exists");
            let render_finished = sc.render_finished_semaphores[image_index as usize];
            let framebuffer = sc.framebuffers[image_index as usize];
            let clear_rgba = background.to_clear_float32(sc.is_srgb(), sc.is_premultiplied());

            let begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            self.device
                .begin_command_buffer(command_buffer, &begin_info)?;

            let clear_values = [vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: clear_rgba,
                },
            }];

            let rp_begin = vk::RenderPassBeginInfo::default()
                .render_pass(sc.render_pass)
                .framebuffer(framebuffer)
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: sc.extent,
                })
                .clear_values(&clear_values);

            self.device.cmd_begin_render_pass(
                command_buffer,
                &rp_begin,
                vk::SubpassContents::INLINE,
            );
            if let (Some(pipeline), Some((_, batch))) = (&self.text, text) {
                pipeline.draw(command_buffer, frame_idx, batch.glyphs().len() as u32);
            }
            self.device.cmd_end_render_pass(command_buffer);
            self.device.end_command_buffer(command_buffer)?;

            let wait_semaphores = [image_available];
            let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
            let command_buffers = [command_buffer];
            let signal_semaphores = [render_finished];

            let submit_info = vk::SubmitInfo::default()
                .wait_semaphores(&wait_semaphores)
                .wait_dst_stage_mask(&wait_stages)
                .command_buffers(&command_buffers)
                .signal_semaphores(&signal_semaphores);

            self.device
                .queue_submit(self.graphics_queue, &[submit_info], frame_fence)?;

            let swapchains = [sc.swapchain];
            let image_indices = [image_index];
            let present_info = vk::PresentInfoKHR::default()
                .wait_semaphores(&signal_semaphores)
                .swapchains(&swapchains)
                .image_indices(&image_indices);

            match self
                .swapchain_loader
                .queue_present(self.present_queue, &present_info)
            {
                Ok(present_suboptimal) => {
                    if suboptimal || present_suboptimal {
                        self.swapchain_dirty = true;
                    }
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) | Err(vk::Result::SUBOPTIMAL_KHR) => {
                    self.swapchain_dirty = true;
                }
                Err(err) => return Err(err.into()),
            }
        }

        self.current_frame = (self.current_frame + 1) % self.frames.len();
        Ok(())
    }

    fn recreate_swapchain(&mut self) -> Result<(), GpuError> {
        unsafe {
            self.device.device_wait_idle()?;

            let old_handle = self
                .swapchain
                .as_ref()
                .map(|s| s.swapchain)
                .unwrap_or(vk::SwapchainKHR::null());

            let new_swapchain = SwapchainResources::create(
                &self.device,
                self.physical_device,
                &self.surface_loader,
                &self.swapchain_loader,
                self.surface,
                &self.queues,
                self.desired_extent,
                old_handle,
            )?;

            self.text.take();
            if let Some(mut old) = self.swapchain.replace(new_swapchain) {
                old.destroy(&self.device, &self.swapchain_loader);
            }

            self.swapchain_dirty = false;
        }
        Ok(())
    }
}

impl Drop for GpuRenderer {
    fn drop(&mut self) {
        unsafe {
            if let Err(err) = self.device.device_wait_idle() {
                warn!("device_wait_idle failed during drop: {err}");
            }

            self.text.take();
            if let Some(mut sc) = self.swapchain.take() {
                sc.destroy(&self.device, &self.swapchain_loader);
            }

            for frame in self.frames.drain(..) {
                self.device.destroy_semaphore(frame.image_available, None);
                self.device.destroy_fence(frame.in_flight, None);
            }

            self.device.destroy_command_pool(self.command_pool, None);
            self.device.destroy_device(None);
            self.surface_loader.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}

unsafe fn pick_physical_device(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
) -> Result<(vk::PhysicalDevice, QueueFamilyIndices), GpuError> {
    let devices = instance.enumerate_physical_devices()?;

    let mut best: Option<(u32, vk::PhysicalDevice, QueueFamilyIndices, String)> = None;

    for pdevice in devices {
        if !supports_swapchain(instance, pdevice) {
            continue;
        }

        let Some(queues) = find_queue_families(instance, surface_loader, pdevice, surface) else {
            continue;
        };

        let formats = surface_loader.get_physical_device_surface_formats(pdevice, surface)?;
        let present_modes =
            surface_loader.get_physical_device_surface_present_modes(pdevice, surface)?;
        if formats.is_empty() || present_modes.is_empty() {
            continue;
        }

        let props = instance.get_physical_device_properties(pdevice);
        let score = match props.device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => 300,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 200,
            vk::PhysicalDeviceType::VIRTUAL_GPU => 100,
            _ => 50,
        };
        let name = props
            .device_name_as_c_str()
            .map(|c| c.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "unknown GPU".to_owned());

        if best
            .as_ref()
            .is_none_or(|(best_score, ..)| score > *best_score)
        {
            best = Some((score, pdevice, queues, name));
        }
    }

    match best {
        Some((_, pdevice, queues, name)) => {
            info!(gpu = %name, graphics_family = queues.graphics, present_family = queues.present, "selected Vulkan device");
            Ok((pdevice, queues))
        }
        None => Err(GpuError::NoSuitableDevice),
    }
}

unsafe fn supports_swapchain(instance: &ash::Instance, pdevice: vk::PhysicalDevice) -> bool {
    let Ok(extensions) = instance.enumerate_device_extension_properties(pdevice) else {
        return false;
    };

    extensions.iter().any(|ext| {
        ext.extension_name_as_c_str()
            .is_ok_and(|name| name == khr::swapchain::NAME)
    })
}

unsafe fn find_queue_families(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    pdevice: vk::PhysicalDevice,
    surface: vk::SurfaceKHR,
) -> Option<QueueFamilyIndices> {
    let families = instance.get_physical_device_queue_family_properties(pdevice);

    let mut graphics = None;
    let mut present = None;

    for (idx, family) in families.iter().enumerate() {
        let idx = idx as u32;
        let has_graphics = family.queue_flags.contains(vk::QueueFlags::GRAPHICS);
        let has_present = surface_loader
            .get_physical_device_surface_support(pdevice, idx, surface)
            .unwrap_or(false);

        if has_graphics && has_present {
            return Some(QueueFamilyIndices {
                graphics: idx,
                present: idx,
            });
        }

        if has_graphics && graphics.is_none() {
            graphics = Some(idx);
        }
        if has_present && present.is_none() {
            present = Some(idx);
        }
    }

    Some(QueueFamilyIndices {
        graphics: graphics?,
        present: present?,
    })
}
