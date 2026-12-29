mod chrome;
mod clipboard;
mod config;
mod context;
mod grid;
mod ime;
mod keyboard;
mod links;
mod motion;
mod notify;
mod overlay;
mod pointer;
#[cfg(feature = "e2e")]
mod probe;
mod settings;
mod status;
mod themes;
mod workspace;

use std::ffi::c_void;

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    data_device_manager::DataDeviceManagerState,
    delegate_compositor, delegate_output, delegate_registry, delegate_xdg_shell,
    delegate_xdg_window,
    output::{OutputHandler, OutputState},
    primary_selection::PrimarySelectionManagerState,
    reexports::{
        calloop::{EventLoop, LoopHandle},
        calloop_wayland_source::WaylandSource,
        csd_frame::WindowState,
        protocols::wp::{
            fractional_scale::v1::client::{
                wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
                wp_fractional_scale_v1::{self, WpFractionalScaleV1},
            },
            viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{keyboard::Modifiers, pointer::ThemedPointer, SeatState},
    shell::{
        xdg::{
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
            XdgShell,
        },
        WaylandSurface,
    },
    shm::Shm,
};
use tracing::{debug, error, info};
use vt_atlas::{TextBatch, TextEngine};
use vt_gpu::{GpuRenderer, RgbaColor, SurfaceExtent, WaylandRawHandles};
use wayland_client::{
    delegate_noop,
    globals::registry_queue_init,
    protocol::{wl_keyboard::WlKeyboard, wl_output, wl_seat::WlSeat, wl_surface},
    Connection, Dispatch, Proxy, QueueHandle,
};

use crate::config::Config;

/// Scale denominator defined by the `wp_fractional_scale_v1` protocol (`120 == 1.0x`).
const FRACTIONAL_SCALE_DENOM: u32 = 120;

fn main() {
    init_logging();

    if let Err(err) = run() {
        use std::io::IsTerminal;
        eprintln!("VulkanTerm: {err}");
        // Desktop launchers usually hide stderr. Notifications are best effort.
        if !std::io::stderr().is_terminal()
            && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some()
        {
            notify::report_failure(&err.to_string());
        }
        std::process::exit(1);
    }
}

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    if let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("vulkanterm [--working-directory DIR | --version | --list-themes]");
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("vulkanterm {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--list-themes") => {
                for (name, _) in themes::THEMES {
                    println!("{name}")
                }
                return Ok(());
            }
            Some("--working-directory") => {
                std::env::set_current_dir(args.next().ok_or("missing directory")?)?
            }
            _ => return Err("unknown option, see --help".into()),
        }
        if args.next().is_some() {
            return Err("unexpected argument".into());
        }
    }
    // Try the actual connection, including inherited sockets and nested compositors.
    let conn = Connection::connect_to_env().map_err(|err| format!(
        "This environment is not compatible with VulkanTerm. Start it in a Wayland desktop session. X11 alone is not supported.\nWayland connection failed: {err}"
    ))?;
    let config = Config::load();
    // Resolve desktop preferences before handling keyboard events.
    motion::system_reduced();
    let background = config.background_rgba();

    let (globals, event_queue) = registry_queue_init::<AppState>(&conn)?;
    let qh = event_queue.handle();

    let registry_state = RegistryState::new(&globals);
    let output_state = OutputState::new(&globals, &qh);
    let compositor_state = CompositorState::bind(&globals, &qh)?;
    let xdg_shell = XdgShell::bind(&globals, &qh).map_err(|err| {
        format!("Incompatible Wayland compositor. VulkanTerm requires xdg-shell: {err}")
    })?;

    let surface = compositor_state.create_surface(&qh);
    // Clean tiling-first window: request server-side decorations (no CSD on Hyprland / Sway).
    let window = xdg_shell.create_window(surface, WindowDecorations::ServerDefault, &qh);
    window.set_min_size(Some((320, 220)));
    window.set_title(&config.window.title);
    window.set_app_id("vulkanterm");

    // Optional wp_fractional_scale_v1 + wp_viewporter for crisp fractional HiDPI.
    let fractional_manager = globals
        .bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ()).ok();

    let (fractional_scale, viewport) = match (&fractional_manager, &viewporter) {
        (Some(fs_mgr), Some(vp)) => {
            info!("Wayland wp_fractional_scale_v1 + wp_viewporter enabled");
            (
                Some(fs_mgr.get_fractional_scale(window.wl_surface(), &qh, ())),
                Some(vp.get_viewport(window.wl_surface(), &qh, ())),
            )
        }
        _ => {
            info!("Wayland fractional scale unavailable; falling back to integer wl_surface scale");
            (None, None)
        }
    };

    // Initial empty commit triggers the compositor's first xdg_toplevel::configure.
    window.commit();

    let mut event_loop: EventLoop<AppState> = EventLoop::try_new()?;
    WaylandSource::new(conn.clone(), event_queue)
        .insert(event_loop.handle())
        .map_err(|e| e.error)?;

    let mut app = AppState {
        // Declared before Wayland objects so Vulkan drops before wl_surface/wl_display.
        renderer: None,
        registry_state,
        output_state,
        _fractional_manager: fractional_manager,
        _viewporter: viewporter,
        _fractional_scale: fractional_scale,
        viewport,
        window,
        conn,
        qh: qh.clone(),
        background,
        foreground: config.foreground_rgba(),
        base_colors: (background, config.foreground_rgba()),
        saved_theme: config.theme(),
        gutter: config.appearance.command_gutter,
        close_on_exit: config.window.close_on_exit,
        confirm_close: config.window.confirm_close,
        motion: config.motion,
        scroll_slide: Default::default(),
        tab_slide: Default::default(),
        effects: Default::default(),
        footer_active: false,
        cursor: Default::default(),
        material: config.appearance.material,
        typography: config.typography,
        font_zoom: 0.,
        settings: None,
        picker: None,
        scroll: config.scroll,
        shell: config.shell,
        engine: TextEngine::default(),
        status: status::Worker::new(event_loop.handle())?,
        handle: event_loop.handle(),
        seat_state: SeatState::new(&globals, &qh),
        keyboard: None,
        ime: ime::Ime::bind(&globals, &qh),
        compositor_state,
        shm: Shm::bind(&globals, &qh)?,
        pointer: None,
        active: Default::default(),
        ws: workspace::Workspace::new(config.window.always_show_tabs),
        title: config.window.title,
        start_dir: std::env::current_dir()?.to_string_lossy().into_owned(),

        wheel: Default::default(),
        clicks: None,
        hover: None,
        autoscroll: None,
        mouse_button: None,
        clipboard: clipboard::Clipboard::new(
            DataDeviceManagerState::bind(&globals, &qh).ok(),
            PrimarySelectionManagerState::bind(&globals, &qh).ok(),
            config.clipboard.osc52 == "write",
        ),
        mods: Modifiers::default(),
        key_layout: Default::default(),
        suggestion: None,

        notifier: Default::default(),
        activation: notify::bind_activation(&globals, &qh),
        suspended: false,
        focus_target: None,

        batch: None,
        restore_size: None,
        logical_width: config.window.width.max(1),
        logical_height: config.window.height.max(1),
        scale_120: FRACTIONAL_SCALE_DENOM,
        integer_scale: 1,
        frame: Default::default(),
        context: None,
        header_hover: None,
        pointer_icon: None,
        configured: false,
        dirty: false,
        frame_callback_pending: false,
        #[cfg(feature = "e2e")]
        probe: probe::Probe::from_env(),
        next_sync: None,
        exit: false,
        renderer_error: None,
    };

    app.apply_colors();
    if let Err(e) = config::watch(&app) {
        tracing::warn!("config watch: {e}");
    }
    info!("entering Zero Idle Frames event loop");

    while !app.exit {
        // Sleep until Wayland, a repeat timer or the PTY wakes us up.
        let timeout = app
            .next_sync
            .map(|t| t.saturating_duration_since(std::time::Instant::now()));
        event_loop.dispatch(timeout, &mut app)?;
        app.expire_sync();
        app.sync_focus();

        if !app.exit {
            app.render_if_needed();
        }
    }

    // Explicitly destroy Vulkan resources before tearing down Wayland objects.
    app.renderer.take();
    if let Some(err) = app.renderer_error {
        return Err(format!("VulkanTerm could not initialize Vulkan. Install the Vulkan loader and a compatible graphics driver with Wayland support.\nVulkan initialization failed: {err}").into());
    }
    Ok(())
}

struct AppState {
    ime: ime::Ime,
    settings: Option<settings::Settings>,
    // Field order matters: `renderer` must drop before `window` and `conn`.
    renderer: Option<GpuRenderer>,

    registry_state: RegistryState,
    output_state: OutputState,

    _fractional_manager: Option<WpFractionalScaleManagerV1>,
    _viewporter: Option<WpViewporter>,
    _fractional_scale: Option<WpFractionalScaleV1>,
    viewport: Option<WpViewport>,

    window: Window,
    conn: Connection,
    qh: QueueHandle<Self>,

    background: RgbaColor,
    foreground: RgbaColor,
    base_colors: (RgbaColor, RgbaColor),
    saved_theme: Option<usize>,
    gutter: bool,
    close_on_exit: bool,
    confirm_close: String,
    motion: motion::Motion,
    tab_slide: motion::Slide,
    scroll_slide: motion::Slide,
    effects: motion::Effects,
    footer_active: bool,
    cursor: motion::Cursor,
    material: config::Material,
    typography: config::Typography,
    font_zoom: f32,
    picker: Option<themes::Picker>,
    scroll: config::Scroll,
    shell: config::ShellConfig,
    engine: TextEngine,
    status: status::Worker,
    handle: LoopHandle<'static, Self>,
    seat_state: SeatState,
    keyboard: Option<(WlSeat, WlKeyboard)>,
    compositor_state: CompositorState,
    shm: Shm,
    pointer: Option<(WlSeat, ThemedPointer)>,
    active: workspace::Pane,
    ws: workspace::Workspace,
    title: String,
    start_dir: String,

    wheel: pointer::Wheel,
    clicks: Option<(u32, (u16, u16), u8)>,
    hover: Option<links::Link>,
    /// Pointer position and speed while a selection is dragged past an edge.
    autoscroll: Option<((f64, f64), isize)>,
    mouse_button: Option<u8>,
    clipboard: clipboard::Clipboard,
    mods: Modifiers,
    key_layout: keyboard::KeyLayout,
    suggestion: Option<(usize, String)>,

    notifier: notify::Notifier,
    activation: Option<smithay_client_toolkit::activation::ActivationState>,
    /// The compositor says that no part of the window is visible.
    suspended: bool,
    /// Pane last told that it has keyboard focus.
    focus_target: Option<usize>,

    batch: Option<(grid::Grid, TextBatch)>,
    restore_size: Option<(u32, u32)>,
    logical_width: u32,
    logical_height: u32,
    scale_120: u32,
    integer_scale: i32,

    frame: chrome::Frame,
    context: Option<context::Menu>,
    header_hover: Option<chrome::Button>,
    pointer_icon: Option<smithay_client_toolkit::seat::pointer::CursorIcon>,
    configured: bool,
    dirty: bool,
    frame_callback_pending: bool,
    #[cfg(feature = "e2e")]
    probe: Option<probe::Probe>,
    next_sync: Option<std::time::Instant>,
    exit: bool,
    renderer_error: Option<vt_gpu::GpuError>,
}

impl AppState {
    fn physical_extent(&self) -> SurfaceExtent {
        if self.viewport.is_some() {
            let scale = self.scale_120 as f64 / FRACTIONAL_SCALE_DENOM as f64;
            let width = ((self.logical_width as f64) * scale).round().max(1.0) as u32;
            let height = ((self.logical_height as f64) * scale).round().max(1.0) as u32;
            SurfaceExtent::new(width, height)
        } else {
            let factor = self.integer_scale.max(1) as u32;
            SurfaceExtent::new(
                self.logical_width.saturating_mul(factor).max(1),
                self.logical_height.saturating_mul(factor).max(1),
            )
        }
    }

    fn toggle_maximized(&mut self) {
        if !self.configured {
            return;
        }
        // Keep draining the PTY, but don't present an old-sized buffer between
        // the xdg_toplevel request and the compositor's configure response.
        self.configured = false;
        if self.frame.maximized {
            self.window.unset_maximized();
        } else {
            self.window.set_maximized();
        }
    }

    fn sync_surface_geometry(&mut self) {
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(self.logical_width as i32, self.logical_height as i32);
        } else {
            self.window
                .wl_surface()
                .set_buffer_scale(self.integer_scale.max(1));
        }

        let extent = self.physical_extent();
        if let Some(renderer) = &mut self.renderer {
            renderer.resize(extent);
        }
    }

    fn ensure_renderer(&mut self) -> bool {
        if self.renderer.is_some() {
            return true;
        }

        let handles = WaylandRawHandles {
            display: self.conn.backend().display_ptr() as *mut c_void,
            surface: self.window.wl_surface().id().as_ptr() as *mut c_void,
        };
        let extent = self.physical_extent();

        // SAFETY: `self.renderer` is declared before `self.window` and `self.conn`
        // and is explicitly dropped before exiting `run()`.
        match unsafe { GpuRenderer::new_wayland(handles, extent) } {
            Ok(renderer) => {
                self.renderer = Some(renderer);
                true
            }
            Err(err) => {
                self.renderer_error = Some(err);
                self.exit = true;
                false
            }
        }
    }

    // No polling while idle. A closed block may leave one harmless wakeup.
    fn expire_sync(&mut self) {
        let Some(deadline) = self.next_sync else {
            return;
        };
        let now = std::time::Instant::now();
        if now < deadline {
            return;
        }
        self.next_sync = None;
        let mut changed = false;
        for pane in std::iter::once(&mut self.active).chain(self.ws.hidden.values_mut()) {
            let Some(s) = &mut pane.session else { continue };
            if let Some(until) = s.sync_deadline() {
                if now >= until {
                    s.end_sync();
                    changed = true;
                } else {
                    self.next_sync = Some(self.next_sync.map_or(until, |old| old.min(until)));
                }
            }
        }
        if changed {
            self.invalidate_grid();
        }
    }

    fn prepare_grid(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let grid = self.grid();
        if self.active.session.is_none() {
            self.active = self.spawn_pane(0, grid.rows, grid.cols, None)?;
            #[cfg(feature = "e2e")]
            if self.probe.is_some() {
                self.inject_test_input()?;
            }
        }
        let extent = self.window_pixels();
        for (id, area) in self.ws.layout(grid.area()) {
            let pane = if id == self.ws.id() {
                &mut self.active
            } else {
                self.ws.hidden.get_mut(&id).unwrap()
            };
            let session = pane.session.as_mut().unwrap();
            let area = grid.view(area, session, extent).area;
            if session.screen().size() != (area.h, area.w) {
                pane.selection.resize(session, area.h, area.w)?;
            }
        }
        if self.batch.as_ref().map(|(g, _)| *g) != Some(grid) {
            self.batch = Some((grid, self.draw_grid(grid)?));
        }
        Ok(())
    }

    fn render_if_needed(&mut self) {
        self.sync_ime_focus();
        if !self.configured || !self.dirty || self.frame_callback_pending {
            return;
        }

        if !self.ensure_renderer() {
            return;
        }

        if let Err(err) = self.prepare_grid() {
            error!("terminal setup failed: {err}");
            self.exit = true;
            return;
        }
        self.sync_ime_rect();
        #[cfg(feature = "e2e")]
        if self.probe.as_ref().is_some_and(|p| !p.ready)
            && !self
                .active
                .session
                .as_ref()
                .unwrap()
                .screen()
                .application_cursor()
        {
            self.dirty = false;
            return;
        }

        // Apply viewport destination / buffer scale and request a frame callback
        // right before Vulkan's `vkQueuePresentKHR` commits the surface.
        self.sync_surface_geometry();
        let wl_surface = self.window.wl_surface();
        wl_surface.frame(&self.qh, wl_surface.clone());
        self.frame_callback_pending = true;
        self.dirty = false;

        if let (Some(renderer), Some((_, batch))) = (&mut self.renderer, &self.batch) {
            if let Err(err) = renderer.render_text(self.background, self.foreground, batch) {
                error!("Vulkan render error: {err}");
                self.exit = true;
            }
        }

        #[cfg(feature = "e2e")]
        if let Some(probe) = &mut self.probe {
            if self.cursor.running() {
                eprintln!("cursor animating");
            }
            if self.effects.active {
                eprintln!("effects active");
            }
            probe.ready = true;
            probe.submitted(
                self.active.session.as_ref().unwrap(),
                self.frame.maximized,
                self.suggestion.as_ref().map(|(_, s)| s.as_str()),
            );
        }
        let _ = self.conn.flush();
    }
}

impl CompositorHandler for AppState {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        if _surface != self.window.wl_surface() {
            return;
        }
        let clamped = new_factor.max(1);
        if self.integer_scale != clamped {
            self.integer_scale = clamped;
            if self.viewport.is_none() {
                debug!(integer_scale = clamped, "integer scale factor changed");
                self.sync_surface_geometry();
                self.dirty = true;
            }
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        self.frame_callback_pending = false;
        if self.cursor.running()
            || self.effects.active
            || self.footer_active
            || self.scroll_slide.running()
            || self.tab_slide.running()
        {
            self.invalidate_grid();
        }
        #[cfg(feature = "e2e")]
        if let Some(probe) = &mut self.probe {
            self.dirty |= probe.callback();
        }
        self.render_if_needed();
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for AppState {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
    }
}

impl WindowHandler for AppState {
    fn request_close(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _window: &Window) {
        self.request_exit();
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _window: &Window,
        configure: WindowConfigure,
        _serial: u32,
    ) {
        self.suspended = configure.state.contains(WindowState::SUSPENDED);
        let frame = chrome::Frame::from_configure(&configure);
        if self.frame != frame {
            self.frame = frame;
            self.header_hover = None;
            self.invalidate_grid();
        }
        // A zero xdg_toplevel dimension lets the client choose. Keep the
        // last windowed size across fullscreen/maximized transitions.
        let current = (self.logical_width, self.logical_height);
        let fallback = if configure.is_maximized() || configure.is_fullscreen() {
            self.restore_size.get_or_insert(current);
            current
        } else {
            self.restore_size.take().unwrap_or(current)
        };
        let new_width = configure.new_size.0.map_or(fallback.0, |v| v.get());
        let new_height = configure.new_size.1.map_or(fallback.1, |v| v.get());

        let size_changed = new_width != self.logical_width || new_height != self.logical_height;
        self.logical_width = new_width;
        self.logical_height = new_height;

        if !self.configured || size_changed {
            self.context = None;
            debug!(
                logical_width = self.logical_width,
                logical_height = self.logical_height,
                "window configured"
            );
            self.configured = true;
            self.sync_surface_geometry();
            self.dirty = true;
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for AppState {
    fn event(
        state: &mut Self,
        _proxy: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _data: &(),
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let clamped = scale.max(1);
            if state.scale_120 != clamped {
                state.scale_120 = clamped;
                debug!(
                    scale = clamped as f64 / FRACTIONAL_SCALE_DENOM as f64,
                    "fractional scale updated"
                );
                state.sync_surface_geometry();
                state.dirty = true;
            }
        }
    }
}

impl ProvidesRegistryState for AppState {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }

    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(AppState);
delegate_output!(AppState);
delegate_registry!(AppState);
delegate_xdg_shell!(AppState);
delegate_xdg_window!(AppState);

delegate_noop!(AppState: ignore WpFractionalScaleManagerV1);
delegate_noop!(AppState: ignore WpViewporter);
delegate_noop!(AppState: ignore WpViewport);
