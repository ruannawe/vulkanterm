use crate::AppState;
use smithay_client_toolkit::{
    data_device_manager::{
        data_device::{DataDevice, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{CopyPasteSource, DataSourceHandler},
        DataDeviceManagerState, ReadPipe, WritePipe,
    },
    delegate_data_device, delegate_primary_selection,
    primary_selection::{
        device::{PrimarySelectionDevice, PrimarySelectionDeviceHandler},
        selection::{PrimarySelectionSource, PrimarySelectionSourceHandler},
        PrimarySelectionManagerState,
    },
    reexports::{
        calloop::PostAction,
        protocols::wp::primary_selection::zv1::client::{
            zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1,
            zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1,
        },
    },
};
use std::{
    io::{Read, Write},
    sync::Arc,
};
use wayland_client::{
    protocol::{
        wl_data_device::WlDataDevice, wl_data_device_manager::DndAction,
        wl_data_source::WlDataSource, wl_surface::WlSurface,
    },
    Connection, QueueHandle,
};

const FORMATS: [&str; 4] = [
    "text/plain;charset=utf-8",
    "text/plain;charset=UTF-8",
    "UTF8_STRING",
    "text/plain",
];
const LIMIT: usize = 1024 * 1024;

#[derive(Default)]
pub struct Clipboard {
    pub manager: Option<DataDeviceManagerState>,
    pub device: Option<DataDevice>,
    source: Option<(CopyPasteSource, Arc<str>)>,
    /// Text selected with the mouse, pasted with the middle button.
    pub primary_manager: Option<PrimarySelectionManagerState>,
    pub primary_device: Option<PrimarySelectionDevice>,
    primary_source: Option<(PrimarySelectionSource, Arc<str>)>,
    /// Latest input event, which the compositor requires before a program can copy.
    pub serial: u32,
    /// Programs may copy with OSC 52.
    pub osc52: bool,
}

fn text_format(types: &[String]) -> Option<&'static str> {
    FORMATS.into_iter().find(|f| types.iter().any(|t| t == f))
}

fn send(text: &Arc<str>, mime: &str, mut pipe: WritePipe) {
    if FORMATS.contains(&mime) {
        let text = Arc::clone(text);
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
    }
}

impl Clipboard {
    pub fn has_text(&self) -> bool {
        self.device
            .as_ref()
            .and_then(|d| d.data().selection_offer())
            .is_some_and(|offer| offer.with_mime_types(text_format).is_some())
    }

    pub fn new(
        manager: Option<DataDeviceManagerState>,
        primary_manager: Option<PrimarySelectionManagerState>,
        osc52: bool,
    ) -> Self {
        Self {
            manager,
            primary_manager,
            osc52,
            ..Self::default()
        }
    }
}

fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() + 12);
    if bracketed {
        bytes.extend_from_slice(b"\x1b[200~");
    }
    for b in text.replace("\r\n", "\n").bytes() {
        match b {
            b'\n' | b'\r' => bytes.push(if bracketed { b'\n' } else { b' ' }),
            b'\t' => bytes.push(if bracketed { b'\t' } else { b' ' }),
            0..=31 | 127 => {}
            _ => bytes.push(b),
        }
    }
    if bracketed {
        bytes.extend_from_slice(b"\x1b[201~");
    }
    bytes
}

impl AppState {
    /// Returns whether there was anything to copy.
    pub fn copy_selection(&mut self, serial: u32) -> bool {
        let Some(session) = &self.active.session else {
            return false;
        };
        let text = self.active.selection.text(session.screen());
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            return false;
        };
        self.set_clipboard(text.into(), serial);
        true
    }

    /// Copies requested by a program with OSC 52.
    pub fn program_copy(&mut self, copies: vt_shell::Copies) {
        if !self.clipboard.osc52 {
            return;
        }
        let serial = self.clipboard.serial;
        if let Some(text) = copies.clipboard {
            self.set_clipboard(text.into(), serial);
        }
        if let Some(text) = copies.primary {
            self.set_primary(text.into(), serial);
        }
    }

    pub fn set_primary(&mut self, text: Arc<str>, serial: u32) {
        let (Some(manager), Some(device)) = (
            &self.clipboard.primary_manager,
            &self.clipboard.primary_device,
        ) else {
            return;
        };
        let source = manager.create_selection_source(&self.qh, FORMATS);
        source.set_selection(device, serial);
        self.clipboard.primary_source = Some((source, text));
    }

    fn set_clipboard(&mut self, text: Arc<str>, serial: u32) {
        let (Some(manager), Some(device)) = (&self.clipboard.manager, &self.clipboard.device)
        else {
            return;
        };
        let source = manager.create_copy_paste_source(&self.qh, FORMATS);
        source.set_selection(device, serial);
        self.clipboard.source = Some((source, text));
    }

    pub fn paste_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let Some(session) = &self.active.session else {
            return;
        };
        if self.active.overlay.mode != vt_ui::OverlayMode::None {
            self.overlay_text(text);
            return;
        }
        let bytes = paste_bytes(text, session.screen().bracketed_paste());
        self.send_input(&bytes);
    }

    pub fn request_paste(&mut self) {
        let device = self.clipboard.device.as_ref();
        let offer = device.and_then(|d| d.data().selection_offer());
        self.paste_from(offer.and_then(|o| {
            let format = o.with_mime_types(text_format)?;
            o.receive(format.to_owned()).ok()
        }));
    }

    pub fn paste_primary(&mut self) {
        let device = self.clipboard.primary_device.as_ref();
        let offer = device.and_then(|d| d.data().selection_offer());
        self.paste_from(offer.and_then(|o| {
            let format = o.with_mime_types(text_format)?;
            o.receive(format.to_owned()).ok()
        }));
    }

    fn paste_from(&mut self, pipe: Option<ReadPipe>) {
        let Some(pipe) = pipe else {
            return;
        };
        let target = self.ws.id();
        let mode = self.active.overlay.mode;
        let mut bytes = Vec::new();
        // Read one chunk per readiness notification so a local copy can also
        // service the compositor's send_request on the same event loop.
        if let Err(err) = self.handle.insert_source(pipe, move |_, file, state| {
            if state.ws.id() != target
                || state.active.overlay.mode != mode
                || state.ws.confirm
                || state.ws.rename.is_some()
                || state.picker.is_some()
            {
                return PostAction::Remove;
            }
            let mut chunk = [0; 8192];
            match (&**file).read(&mut chunk) {
                Ok(0) => {
                    if let Ok(text) = std::str::from_utf8(&bytes) {
                        state.paste_text(text);
                    }
                }
                Ok(n) if bytes.len() + n <= LIMIT => {
                    bytes.extend_from_slice(&chunk[..n]);
                    return PostAction::Continue;
                }
                Ok(_) => tracing::warn!("paste exceeds 1 MiB"),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    return PostAction::Continue
                }
                Err(e) => tracing::warn!("clipboard read failed: {e}"),
            }
            PostAction::Remove
        }) {
            tracing::warn!("clipboard registration failed: {}", err.error);
        }
    }
}

impl DataSourceHandler for AppState {
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        mime: String,
        pipe: WritePipe,
    ) {
        if let Some((owner, text)) = &self.clipboard.source {
            if source == owner.inner() {
                send(text, &mime, pipe);
            }
        }
    }
    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        if self
            .clipboard
            .source
            .as_ref()
            .is_some_and(|(s, _)| s.inner() == source)
        {
            self.clipboard.source = None;
        }
    }
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}
    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}
impl DataDeviceHandler for AppState {
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        #[cfg(feature = "e2e")]
        if self.probe.is_some()
            && self.clipboard.source.is_some()
            && self
                .clipboard
                .device
                .as_ref()
                .is_some_and(|d| d.data().selection_offer().is_some())
        {
            eprintln!("clipboard ready");
        }
    }
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataDevice,
        _: f64,
        _: f64,
        _: &WlSurface,
    ) {
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}
    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}
}
impl DataOfferHandler for AppState {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}
delegate_data_device!(AppState);

impl PrimarySelectionDeviceHandler for AppState {
    fn selection(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &ZwpPrimarySelectionDeviceV1,
    ) {
    }
}
impl PrimarySelectionSourceHandler for AppState {
    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &ZwpPrimarySelectionSourceV1,
        mime: String,
        pipe: WritePipe,
    ) {
        if let Some((owner, text)) = &self.clipboard.primary_source {
            if source == owner.inner() {
                send(text, &mime, pipe);
            }
        }
    }
    fn cancelled(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &ZwpPrimarySelectionSourceV1,
    ) {
        let current = self.clipboard.primary_source.as_ref();
        if current.is_some_and(|(s, _)| s.inner() == source) {
            self.clipboard.primary_source = None;
        }
    }
}
delegate_primary_selection!(AppState);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paste_filters_controls_and_cannot_end_brackets_early() {
        assert_eq!(
            paste_bytes("ação\r\nfoo\tbar\x03", false),
            "ação foo bar".as_bytes()
        );
        assert_eq!(
            paste_bytes("a\r\nb\x1b[201~", true),
            b"\x1b[200~a\nb[201~\x1b[201~"
        );
    }
}
