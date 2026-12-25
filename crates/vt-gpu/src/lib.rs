//! `vt-gpu` encapsulates all Vulkan rendering behind a safe, backend-agnostic API.
//!
//! Currently backed by `ash`. See `docs/vulkan-backend.md` for architecture notes
//! and trade-offs regarding a potential future `vulkano` backend.

mod color;
mod renderer;
mod swapchain;
mod text;

use std::ffi::c_void;

pub use color::RgbaColor;
pub use renderer::GpuRenderer;

/// Physical framebuffer dimensions in pixels (already multiplied by scale factor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceExtent {
    pub width: u32,
    pub height: u32,
}

impl SurfaceExtent {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Raw Wayland pointers required to attach Vulkan to a `wl_surface`.
///
/// # Safety
/// The caller must ensure both pointers remain valid for the entire lifetime
/// of [`GpuRenderer`].
#[derive(Debug, Clone, Copy)]
pub struct WaylandRawHandles {
    pub display: *mut c_void,
    pub surface: *mut c_void,
}

/// Errors produced by the GPU backend.
#[derive(Debug, thiserror::Error)]
pub enum GpuError {
    #[error("no coherent host-visible memory for glyph upload")]
    NoUploadMemory,
    #[error("text batch exceeds storage buffer limit")]
    TextTooLarge,

    #[error("failed to load Vulkan library: {0}")]
    LibraryLoad(#[from] ash::LoadingError),

    #[error("Vulkan API error: {0}")]
    Vulkan(#[from] ash::vk::Result),

    #[error("no suitable Vulkan GPU with graphics, present and swapchain support found")]
    NoSuitableDevice,

    #[error("surface reported no supported image formats")]
    NoSurfaceFormats,

    #[error("invalid Wayland display or surface pointer")]
    NullWaylandHandle,
}
