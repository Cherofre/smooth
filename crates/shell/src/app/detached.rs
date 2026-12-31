//! Detached islands use the same content and data sources as their Dock counterparts.
use super::{taken, App, Slot, Tick};
use crate::{
    floating::Docked,
    input::Grab,
    state::Pill,
    views::{bar, topic},
};
use smooth_core::config::Island;
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};

impl App {
    // Poll only when edge detection or Ctrl pass-through is enabled. A timer tick
    // reuses the measured bounds, and never paints unless presentation changes.
    pub(super) fn update_detached(&mut self, poll: bool) {
        let cfg = &self.st.cfg;
        self.st.detached.retain(|i, _| cfg.floating.detached(*i) && cfg.bar.zone(*i).is_some());
        if cfg.floating.islands.is_empty() || self.screens.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut pointer = None;
        let mut interval = None;
        let mut point = None;
        for (&i, prefs) in &cfg.floating.islands {
            if !prefs.enabled || cfg.bar.zone(i).is_none() {
                continue;
            }
            let o = prefs.options;
            if poll && !o.auto_hide && !o.click_through {
                continue;
            }
            let mut position = prefs.position.as_ref();
            let dragging = matches!(self.grab, Grab::Music{target:Some(id),..} if id==i);
            if let Grab::Music { target: Some(id), preview: Some(p), .. } = &self.grab {
                if *id == i {
                    position = Some(&p.pos);
                }
            }
            let n = position
                .and_then(|p| {
                    let id = self.st.displays.iter().find(|d| d.key == p.monitor).map(|d| d.monitor);
                    self.screens.iter().position(|s| Some(s.m.id) == id || s.m.name == p.monitor)
                })
                .unwrap_or(0);
            let s = &self.screens[n];
            let id = s.m.id;
            let d = self.st.detached.entry(i).or_default();
            let moved = d.monitor != id;
            d.monitor = id;
            let cached = d.rest;
            if i == Island::Pill {
                self.st.suppress_pill_alert = !cfg.alerts.over_full && if self.game { taken(&self.covered, id) } else { self.covered.contains(&id) };
            }
            let rect = if poll && !moved && cached.w > 0. {
                cached
            } else {
                let size = bar::size(&self.st, &self.gfx.shared, s.ctx, i);
                crate::layout::floating(s.ctx, &self.st, size, position)
            };
            let dock = if o.auto_hide { Docked::at(rect, s.ctx.w, s.ctx.h, (!s.music_only).then_some(s.edge)) } else { None };
            let local = if dock.is_some() || o.click_through {
                interval = Some(if o.click_through { 40 } else { interval.unwrap_or(65) });
                let (x, y) = *pointer.get_or_insert_with(|| self.pointer());
                s.desktop_point(x, y)
            } else {
                (-1., -1.)
            };
            let alert = i == Island::Pill && matches!(self.st.pill(id), Pill::Toast | Pill::Code | Pill::Shot | Pill::Volume | Pill::Light | Pill::Hint | Pill::Keyboard);
            let menu = self
                .shown
                .menu
                .as_ref()
                .is_some_and(|p| p.monitor == id && matches!(p.what,crate::state::What::Menu(crate::state::Menu::Floating(Some(k))|crate::state::Menu::Opacity(Some(k))) if k==i));
            let panel = self.shown.panel.as_ref().is_some_and(|p| p.monitor == id && crate::overlay::panel_owner(&p.what) == Some(i));
            let held = dragging || matches!(self.grab,Grab::Press{slot:Slot::Bar(k),..} if k==i);
            let hover = matches!(self.hover,Some((w,Slot::Bar(k),_)) if k==i && w==s.input);
            let d = self.st.detached.get_mut(&i).unwrap();
            d.rest = rect;
            let old = d.widget.interactive(o);
            d.widget.ctrl = o.click_through && (held && d.widget.ctrl || unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 });
            let shown = d.widget.place(rect, dock, local, alert || held || menu || panel, now);
            let enabled = d.widget.interactive(o);
            let bright = alert || held || menu || hover && enabled;
            if moved || d.rect != shown || old != enabled || d.bright != bright {
                d.rect = shown;
                d.bright = bright;
                self.dirty |= topic::POSITION;
            }
            if hover && !enabled {
                point = Some((n, None));
            }
            if enabled && !old && rect.contains(local.0, local.1) && !held {
                point = Some((n, Some(local)));
            }
        }
        if let Some((n, at)) = point {
            self.point(n, at);
        }
        if let Some(ms) = interval.filter(|_| !self.run.hands_off) {
            self.after(Tick::Floating, ms);
        }
    }
}
