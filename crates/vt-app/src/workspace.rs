use crate::{overlay::Overlay, pointer::Selection, AppState};
use smithay_client_toolkit::{
    reexports::calloop::{channel, RegistrationToken},
    seat::keyboard::Keysym,
};
use std::{collections::HashMap, io, path::PathBuf};
use vt_shell::{PtyEvent, Session};

#[derive(Default)]
pub struct Pane {
    pub session: Option<Session>,
    pub repo: String,
    pub footer: crate::motion::Footer,
    pub generation: u64,
    pub exited: bool,
    pub selection: Selection,
    pub overlay: Overlay,
    source: Option<RegistrationToken>,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Area {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}
#[derive(Clone, Debug)]
enum Tree {
    Leaf(usize),
    Split(bool, u16, Box<Tree>, Box<Tree>),
}
impl Area {
    fn divide(self, vertical: bool, ratio: u16) -> (Area, Area) {
        let (mut a, mut b) = (self, self);
        let cut = |n: u16| ((u32::from(n) * u32::from(ratio)) / 1000) as u16;
        if vertical {
            a.w = cut(self.w);
            b.x += a.w + 1;
            b.w = self.w.saturating_sub(a.w + 1);
        } else {
            a.h = cut(self.h);
            b.y += a.h + 1;
            b.h = self.h.saturating_sub(a.h + 1);
        }
        (a, b)
    }
}
impl Tree {
    fn reverse_new(&mut self, id: usize) {
        if let Self::Split(_, _, a, b) = self {
            if matches!(**b,Self::Leaf(i) if i==id) {
                std::mem::swap(a, b)
            } else {
                a.reverse_new(id);
                b.reverse_new(id);
            }
        }
    }
    fn equalize(&mut self) {
        if let Self::Split(_, ratio, a, b) = self {
            *ratio = 500;
            a.equalize();
            b.equalize();
        }
    }
    fn divider(&mut self, area: Area, origin: (u16, u16), target: (u16, u16)) -> bool {
        let Self::Split(vertical, ratio, a, b) = self else {
            return false;
        };
        let (left, right) = area.divide(*vertical, *ratio);
        let (old, edge, pos, start, total) = if *vertical {
            (origin.1, right.x - 1, target.1, area.x, area.w)
        } else {
            (origin.0, right.y - 1, target.0, area.y, area.h)
        };
        if old < edge {
            return a.divider(left, origin, target);
        }
        if old > edge {
            return b.divider(right, origin, target);
        }
        if total == 0 {
            return false;
        }
        *ratio = (u32::from(pos.saturating_sub(start)) * 1000)
            .div_ceil(u32::from(total))
            .clamp(1, 999) as u16;
        true
    }

    fn split(&mut self, id: usize, new: usize, vertical: bool) -> bool {
        match self {
            Self::Leaf(i) if *i == id => {
                *self = Self::Split(
                    vertical,
                    500,
                    Box::new(Self::Leaf(id)),
                    Box::new(Self::Leaf(new)),
                );
                true
            }
            Self::Leaf(_) => false,
            Self::Split(_, _, a, b) => a.split(id, new, vertical) || b.split(id, new, vertical),
        }
    }
    fn remove(&mut self, id: usize) -> bool {
        match self {
            Self::Leaf(i) => *i == id,
            Self::Split(_, _, a, b) => {
                if a.remove(id) {
                    *self = *b.clone()
                } else if b.remove(id) {
                    *self = *a.clone()
                }
                false
            }
        }
    }
    fn layout(&self, area: Area, out: &mut Vec<(usize, Area)>) {
        match self {
            Self::Leaf(i) => out.push((*i, area)),
            Self::Split(vertical, ratio, a, b) => {
                let (left, right) = area.divide(*vertical, *ratio);
                a.layout(left, out);
                b.layout(right, out);
            }
        }
    }
}
struct Tab {
    root: Tree,
    focus: usize,
    zoom: bool,
    activity: bool,
    name: String,
}
impl Tab {
    fn new(id: usize) -> Self {
        Self {
            root: Tree::Leaf(id),
            focus: id,
            zoom: false,
            activity: false,
            name: String::new(),
        }
    }
    fn contains(&self, id: usize) -> bool {
        self.panes(Area::default())
            .iter()
            .any(|(pane, _)| *pane == id)
    }
    fn panes(&self, area: Area) -> Vec<(usize, Area)> {
        let mut result = vec![];
        self.root.layout(area, &mut result);
        result
    }
}
pub struct Workspace {
    tabs: Vec<Tab>,
    index: usize,
    next: usize,
    pub hidden: HashMap<usize, Pane>,
    pub always: bool,
    local: bool,
    pub confirm: bool,
    closing: Option<usize>,
    pub rename: Option<String>,
    drag: Option<(Tree, (u16, u16))>,
}
impl Workspace {
    pub fn equalize(&mut self) {
        self.tabs[self.index].root.equalize()
    }
    pub fn new(always: bool) -> Self {
        Self {
            tabs: vec![Tab::new(0)],
            index: 0,
            next: 1,
            hidden: HashMap::new(),
            always,
            local: false,
            confirm: false,
            closing: None,
            rename: None,
            drag: None,
        }
    }
    pub fn id(&self) -> usize {
        self.tabs[self.index].focus
    }
    pub fn layout(&self, area: Area) -> Vec<(usize, Area)> {
        let tab = &self.tabs[self.index];
        let panes = tab.panes(area);
        if tab.zoom || panes.iter().any(|(_, a)| a.w < 2 || a.h == 0) {
            vec![(tab.focus, area)]
        } else {
            panes
        }
    }
    pub fn start_drag(&mut self, origin: (u16, u16)) {
        if !self.tabs[self.index].zoom {
            self.drag = Some((self.tabs[self.index].root.clone(), origin));
        }
    }
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    pub fn drag(&mut self, area: Area, target: (u16, u16), end: bool) {
        let Some((original, start)) = &self.drag else {
            return;
        };
        let mut tree = original.clone();
        if tree.divider(area, *start, target) {
            let mut panes = vec![];
            tree.layout(area, &mut panes);
            if panes.iter().all(|(_, a)| a.w >= 4 && a.h >= 2) {
                self.tabs[self.index].root = tree;
            }
        }
        if end {
            self.drag = None
        }
    }
    /// Whether the current tab displays this pane.
    pub fn shows(&self, id: usize) -> bool {
        let tab = &self.tabs[self.index];
        tab.focus == id || (!tab.zoom && tab.contains(id))
    }
    pub fn toggle_bar(&mut self) {
        self.local = !self.local;
    }
    pub fn bar(&self) -> bool {
        self.always || self.local || self.tabs.len() > 1
    }
    pub fn dialog(&self) -> Option<String> {
        if self.confirm && self.closing.is_some() {
            return Some("Close active pane? Enter to close · Esc to cancel".into());
        }
        if self.confirm {
            return Some("Close all sessions? Enter to close · Esc to cancel".into());
        }
        if let Some(s) = &self.rename {
            return Some(format!("Tab name  {s}"));
        }
        None
    }
    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }
    pub fn current_tab(&self) -> usize {
        self.index
    }
    pub fn tab_info(&self, index: usize) -> (usize, &str, bool) {
        let tab = &self.tabs[index];
        (tab.focus, &tab.name, tab.activity)
    }
}
impl AppState {
    pub fn spawn_pane(
        &mut self,
        id: usize,
        rows: u16,
        cols: u16,
        dir: Option<PathBuf>,
    ) -> io::Result<Pane> {
        let shell = if self.shell.command.is_empty() {
            std::env::var_os("SHELL")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "/bin/sh".into())
        } else {
            self.shell.command.clone().into()
        };
        let (tx, rx) = channel::sync_channel(16);
        let dir = match dir {
            Some(dir) => dir,
            None => std::env::current_dir()?,
        };
        let mut session = Session::spawn_in(
            &shell,
            rows,
            cols,
            self.shell.scrollback,
            &dir,
            move |chunk| tx.send(chunk).is_ok(),
        )?;
        session.set_palette(self.terminal_palette());
        let source =
            self.handle
                .insert_source(rx, move |event, _, state| match event {
                    channel::Event::Msg(PtyEvent::Data(chunk)) => {
                        if state.hover.as_ref().is_some_and(|l| l.pane == id) {
                            state.hover = None;
                        }
                        let current = state.ws.id();
                        let focused = id == current;
                        let pane = if focused {
                            &mut state.active
                        } else if let Some(p) = state.ws.hidden.get_mut(&id) {
                            p
                        } else {
                            return;
                        };
                        let Some(s) = pane.session.as_mut() else {
                            return;
                        };
                        let alt = s.screen().alternate_screen();
                        let old = s.status().prompts;
                        let progress = s.status().progress;
                        let previous = s.sync_deadline();
                        s.process(&chunk);
                        let requests = s.take_notifications();
                        if !requests.is_empty() {
                            // Deliver after this pane is no longer borrowed.
                            state
                                .handle
                                .insert_idle(move |state| state.notify(id, requests));
                        }
                        let copies = s.take_copies();
                        if copies.clipboard.is_some() || copies.primary.is_some() {
                            state
                                .handle
                                .insert_idle(move |state| state.program_copy(copies));
                        }
                        let deadline = s.sync_deadline();
                        if let Some(until) = deadline {
                            state.next_sync =
                                Some(state.next_sync.map_or(until, |old| old.min(until)));
                        }
                        #[cfg(feature = "e2e")]
                        if let Some(probe) = &mut state.probe {
                            probe.vttest_output(&chunk);
                        }
                        if state.shell.git_status && old != s.status().prompts {
                            pane.generation += 1;
                            pane.repo.clear();
                            state.status.request(id, pane.generation, s);
                        }
                        #[cfg(feature = "e2e")]
                        if state.probe.is_some() && id >= 4 {
                            let st = s.status();
                            if !st.directory.is_empty() {
                                eprintln!("directory {id}");
                            }
                            if st.completed > 0 {
                                eprintln!("completed {id}");
                            }
                        }

                        if let Some(title) = s.take_title() {
                            if focused {
                                state.window.set_title(&title)
                            }
                        }
                        if alt != s.screen().alternate_screen() {
                            if focused {
                                state.wheel = Default::default();
                                state.mouse_button = None;
                                state.scroll_slide = Default::default();
                            }
                            pane.selection.detach();
                        } else {
                            pane.selection.prune(s.screen());
                            // Halfway through a redraw the text may be missing for a moment.
                            if deadline.is_none() {
                                pane.selection.check(s.screen());
                            }
                        }
                        if deadline.is_some() && previous == deadline {
                            return;
                        }
                        if !focused {
                            if let Some(t) = state.ws.tabs.iter_mut().find(|t| {
                                t.panes(Area::default()).iter().any(|(pid, _)| *pid == id)
                            }) {
                                if t.focus != current {
                                    if t.activity && progress == s.status().progress {
                                        return;
                                    }
                                    t.activity = true;
                                }
                            }
                        }
                        state.invalidate_grid();
                    }
                    channel::Event::Msg(PtyEvent::Eof) => {
                        if state.close_on_exit {
                            state.close_pane(id)
                        } else {
                            let pane = if id == state.ws.id() {
                                &mut state.active
                            } else if let Some(p) = state.ws.hidden.get_mut(&id) {
                                p
                            } else {
                                return;
                            };
                            if let Some(s) = &mut pane.session {
                                s.end_sync();
                            }
                            pane.exited = true;
                            #[cfg(feature = "e2e")]
                            eprintln!("held {id}");
                            if let Some(t) = pane.source.take() {
                                state.handle.remove(t);
                            }
                            state.invalidate_grid();
                        }
                    }
                    channel::Event::Closed => {}
                })
                .map_err(|e| io::Error::other(e.error))?;
        if self.shell.git_status {
            self.status.request(id, 0, &session);
        }
        Ok(Pane {
            session: Some(session),
            source: Some(source),
            ..Default::default()
        })
    }
    fn activate(&mut self, index: usize, id: usize) {
        self.context = None;
        self.ws.drag = None;
        let old = self.ws.id();
        if old != id {
            let next = self.ws.hidden.remove(&id).unwrap();
            self.ws
                .hidden
                .insert(old, std::mem::replace(&mut self.active, next));
        }
        self.hover = None;
        self.cursor.reset();
        self.effects = Default::default();
        self.scroll_slide = Default::default();
        if self.ws.bar() && self.ws.index != index {
            self.tab_slide
                .start((self.ws.index as i32 - index as i32).clamp(-1, 1) * 42);
        }
        self.ws.index = index;
        let tab = &mut self.ws.tabs[index];
        tab.focus = id;
        tab.activity = false;
        self.wheel = Default::default();
        self.clicks = None;
        self.mouse_button = None;
        self.ws.rename = None;
        let st = self.active.session.as_ref().unwrap().status();
        self.window.set_title(if st.title.is_empty() {
            &self.title
        } else {
            &st.title
        });
        self.invalidate_grid();
    }
    pub fn open_pane(&mut self, split: Option<bool>) {
        self.open_side(split, false)
    }
    pub fn open_side(&mut self, split: Option<bool>, before: bool) {
        let id = self.ws.next;
        let g = self.grid();
        let mut index = self.ws.index;
        let old = self.ws.id();
        let mut tab = Tab::new(id);
        if let Some(axis) = split {
            tab.root = self.ws.tabs[index].root.clone();
            tab.root.split(old, id, axis);
            if before {
                tab.root.reverse_new(id);
            }
        }
        let layout = tab.panes(g.area());
        if layout.len() > 32 || layout.iter().any(|(_, a)| a.w < 4 || a.h < 2) {
            return;
        }
        let a = layout.iter().find(|(i, _)| *i == id).unwrap().1;
        // A split continues the work in this folder. A new tab starts at home.
        let dir = if split.is_some() {
            self.active.session.as_ref().and_then(Session::cwd)
        } else {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|dir| dir.is_dir())
        };
        let pane = match self.spawn_pane(id, a.h, a.w, dir) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!("new shell: {e}");
                return;
            }
        };
        self.ws.hidden.insert(id, pane);
        self.ws.next += 1;
        if split.is_some() {
            self.ws.tabs[index].root = tab.root;
            self.ws.tabs[index].zoom = false;
        } else {
            index = self.ws.tabs.len();
            self.ws.tabs.push(Tab::new(id));
        }
        self.activate(index, id);
    }
    fn close_pane(&mut self, id: usize) {
        self.context = None;
        self.ws.drag = None;
        if self.ws.closing == Some(id) {
            self.ws.confirm = false;
            self.ws.closing = None;
        }
        let Some(i) = self
            .ws
            .tabs
            .iter()
            .position(|t| t.panes(Area::default()).iter().any(|(p, _)| *p == id))
        else {
            return;
        };
        let tab = &mut self.ws.tabs[i];
        let pos = tab
            .panes(Area::default())
            .iter()
            .position(|(p, _)| *p == id)
            .unwrap();
        let empty = tab.root.remove(id);
        if empty && self.ws.tabs.len() == 1 {
            self.exit = true;
            return;
        }
        if empty {
            if self.ws.index == i {
                let j = if i > 0 { i - 1 } else { 1 };
                self.activate(j, self.ws.tabs[j].focus);
            }
            self.ws.tabs.remove(i);
            if self.ws.index > i {
                self.ws.index -= 1;
            }
        } else {
            self.ws.tabs[i].zoom = false;
            if self.ws.tabs[i].focus == id {
                let next = self.ws.tabs[i].panes(Area::default())[pos.saturating_sub(1)].0;
                if i == self.ws.index {
                    self.activate(i, next)
                } else {
                    self.ws.tabs[i].focus = next
                }
            }
        }
        if let Some((_, a)) = self
            .ws
            .layout(self.grid().area())
            .into_iter()
            .find(|(p, _)| *p == self.ws.id())
        {
            let a = self
                .grid()
                .view(
                    a,
                    self.active.session.as_ref().unwrap(),
                    self.window_pixels(),
                )
                .area;
            if let Err(e) =
                self.active
                    .selection
                    .resize(self.active.session.as_mut().unwrap(), a.h, a.w)
            {
                tracing::warn!("resize: {e}")
            }
        }
        #[cfg(feature = "e2e")]
        eprintln!("closed {id}");
        if let Some(p) = self.ws.hidden.remove(&id) {
            if let Some(token) = p.source {
                self.handle.remove(token)
            }
        }
        self.invalidate_grid();
    }
    pub fn request_exit(&mut self) {
        self.context = None;
        self.picker = None;
        self.apply_colors();
        if self.confirm_close == "never"
            || (self.confirm_close != "always"
                && self.ws.hidden.is_empty()
                && !self.active.session.as_ref().is_some_and(Session::busy))
        {
            self.exit = true
        } else {
            self.ws.closing = None;
            self.ws.confirm = true;
            self.active.overlay = Default::default();
            self.invalidate_grid();
        }
    }
    /// Switch to the tab that holds this pane. Returns false if it was closed.
    pub fn reveal_pane(&mut self, id: usize) -> bool {
        let Some(index) = self.ws.tabs.iter().position(|t| t.contains(id)) else {
            return false;
        };
        if id != self.ws.id() {
            self.activate(index, id);
        }
        true
    }
    pub fn focus_tab(&mut self, index: usize) {
        self.activate(index, self.ws.tabs[index].focus);
    }
    pub fn focus_pane(&mut self, id: usize) {
        self.activate(self.ws.index, id)
    }
    pub fn workspace_key(&mut self, k: Keysym, text: Option<&str>) -> bool {
        if self.ws.dragging() {
            if k == Keysym::Escape {
                self.ws.tabs[self.ws.index].root = self.ws.drag.take().unwrap().0;
                self.invalidate_grid();
            }
            return true;
        }
        if self.ws.confirm {
            match k {
                Keysym::Return => {
                    self.ws.confirm = false;
                    if let Some(id) = self.ws.closing.take() {
                        self.close_pane(id)
                    } else {
                        self.exit = true
                    }
                }
                Keysym::Escape => self.ws.confirm = false,
                _ => {}
            }
            self.invalidate_grid();
            return true;
        }
        if let Some(name) = &mut self.ws.rename {
            match k {
                Keysym::Escape => self.ws.rename = None,
                Keysym::Return => self.ws.tabs[self.ws.index].name = self.ws.rename.take().unwrap(),
                Keysym::BackSpace => {
                    name.pop();
                }
                _ => name.extend(
                    text.unwrap_or_default()
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(32usize.saturating_sub(name.chars().count())),
                ),
            }
            self.invalidate_grid();
            return true;
        }
        if self.active.overlay.mode != vt_ui::OverlayMode::None {
            return false;
        }
        let i = self.ws.index;
        let n = self.ws.tabs.len();
        if self.mods.alt
            && matches!(k, Keysym::Left | Keysym::Right | Keysym::Up | Keysym::Down)
            && self.mods.ctrl
        {
            let layout = self.ws.tabs[i].panes(self.grid().area());
            let a = layout.iter().find(|(id, _)| *id == self.ws.id()).unwrap().1;
            let horizontal = matches!(k, Keysym::Left | Keysym::Right);
            let center = |r: Area| {
                if horizontal {
                    (
                        i32::from(r.x) * 2 + i32::from(r.w),
                        i32::from(r.y) * 2 + i32::from(r.h),
                    )
                } else {
                    (
                        i32::from(r.y) * 2 + i32::from(r.h),
                        i32::from(r.x) * 2 + i32::from(r.w),
                    )
                }
            };
            let (x, y) = center(a);
            let dir = if matches!(k, Keysym::Right | Keysym::Down) {
                1
            } else {
                -1
            };
            if let Some((id, _)) = layout
                .iter()
                .filter(|(_, r)| (center(*r).0 - x) * dir > 0)
                .min_by_key(|(_, r)| {
                    let (u, v) = center(*r);
                    (u - x).abs() + 2 * (v - y).abs()
                })
            {
                self.focus_pane(*id)
            }
            return true;
        }
        if self.mods.ctrl && matches!(k, Keysym::Page_Up | Keysym::Page_Down) {
            let j = (i + if k == Keysym::Page_Up { n - 1 } else { 1 }) % n;
            if self.mods.shift {
                self.ws.tabs.swap(i, j);
                self.ws.index = j;
                self.invalidate_grid()
            } else {
                self.activate(j, self.ws.tabs[j].focus)
            }
            return true;
        }
        if self.mods.alt && (49..=57).contains(&k.raw()) {
            let j = k.raw() as usize - 49;
            if j < n {
                self.activate(j, self.ws.tabs[j].focus)
            }
            return true;
        }
        if !self.mods.ctrl || !self.mods.shift {
            return false;
        }
        match k {
            Keysym::T | Keysym::t => self.open_pane(None),
            Keysym::D | Keysym::d => self.open_pane(Some(true)),
            Keysym::E | Keysym::e => self.open_pane(Some(false)),
            Keysym::G | Keysym::g => self.ws.equalize(),
            Keysym::B | Keysym::b => self.ws.local = !self.ws.local,
            Keysym::R | Keysym::r => self.ws.rename = Some(String::new()),
            Keysym::Z | Keysym::z => self.ws.tabs[i].zoom = !self.ws.tabs[i].zoom,
            Keysym::W | Keysym::w => {
                if self.confirm_close == "always"
                    || (self.confirm_close == "running"
                        && self.active.session.as_ref().is_some_and(Session::busy))
                {
                    self.ws.confirm = true;
                    self.ws.closing = Some(self.ws.id())
                } else {
                    self.close_pane(self.ws.id())
                }
            }
            Keysym::N | Keysym::n => {
                if let Ok(exe) = std::env::current_exe() {
                    let mut cmd = std::process::Command::new(exe);
                    if let Some(dir) = self.active.session.as_ref().and_then(Session::cwd) {
                        cmd.current_dir(dir);
                    }
                    if let Ok(mut child) = cmd.env_remove("VT_E2E_REDRAWS").spawn() {
                        std::thread::spawn(move || child.wait());
                    }
                }
            }
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                let panes = self.ws.tabs[i].panes(Area::default());
                let pos = panes
                    .iter()
                    .position(|(id, _)| *id == self.ws.id())
                    .unwrap();
                self.focus_pane(panes[(pos + 1) % panes.len()].0);
            }
            _ => return false,
        }
        self.invalidate_grid();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_layout_collapses() {
        let mut tree = Tree::Leaf(0);
        tree.split(0, 1, true);
        tree.split(1, 2, false);
        let mut v = vec![];
        let a = Area {
            x: 0,
            y: 0,
            w: 81,
            h: 21,
        };
        tree.layout(a, &mut v);
        assert_eq!(
            v[2],
            (
                2,
                Area {
                    x: 41,
                    y: 11,
                    w: 40,
                    h: 10
                }
            )
        );
        assert!(tree.divider(a, (10, 60), (6, 60)));
        v.clear();
        tree.layout(a, &mut v);
        assert_eq!(v[2].1.h, 14);
        tree.equalize();
        v.clear();
        tree.layout(a, &mut v);
        assert_eq!(v[2].1.h, 10);
        assert!(!tree.remove(1));
        assert!(!tree.remove(0));
        v.clear();
        tree.layout(a, &mut v);
        assert_eq!(v, vec![(2, a)]);
    }
}
