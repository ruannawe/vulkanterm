use crate::AppState;
use smithay_client_toolkit::{
    data_device_manager::{
        data_device::{DataDevice, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{CopyPasteSource, DataSourceHandler},
        DataDeviceManagerState, WritePipe,
    },
    delegate_data_device,
    reexports::calloop::PostAction,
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
}

impl Clipboard {
    pub fn has_text(&self) -> bool {
        self.device
            .as_ref()
            .and_then(|d| d.data().selection_offer())
            .is_some_and(|offer| {
                offer.with_mime_types(|types| FORMATS.iter().any(|f| types.iter().any(|t| t == f)))
            })
    }

    pub fn new(manager: Option<DataDeviceManagerState>) -> Self {
        Self {
            manager,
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
    pub fn copy_selection(&mut self, serial: u32) {
        let Some(session) = &self.active.session else {
            return;
        };
        let Some(text) = self
            .active
            .selection
            .text(session.screen())
            .filter(|t| !t.is_empty())
        else {
            return;
        };
        let (Some(manager), Some(device)) = (&self.clipboard.manager, &self.clipboard.device)
        else {
            return;
        };
        let source = manager.create_copy_paste_source(&self.qh, FORMATS);
        source.set_selection(device, serial);
        self.clipboard.source = Some((source, text.into()));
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
        let Some(offer) = self
            .clipboard
            .device
            .as_ref()
            .and_then(|d| d.data().selection_offer())
        else {
            return;
        };
        let Some(format) = offer
            .with_mime_types(|types| FORMATS.into_iter().find(|f| types.iter().any(|t| t == f)))
        else {
            return;
        };
        let Ok(pipe) = offer.receive(format.to_owned()) else {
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
        mut pipe: WritePipe,
    ) {
        let Some((owner, text)) = &self.clipboard.source else {
            return;
        };
        if source != owner.inner() || !FORMATS.contains(&mime.as_str()) {
            return;
        }
        let text = Arc::clone(text);
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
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
