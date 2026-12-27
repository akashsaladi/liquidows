//! The control centre in the corner: what it is told, and what a click in it means here.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::overlay::{Overlay, Side};
use crate::state::*;
use liquidows_control as control;
use liquidows_core::config::{Edge, Island};
use liquidows_platform::{media, net, power, util};
use std::rc::Rc;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

impl App {
    /// Where it opens on that screen.
    pub fn control_place(&self, s: &Overlay) -> control::Place {
        let (m, scale) = (&s.m, s.scale);
        // In the right corner next to the bar, wherever that is. The size follows the screen only, not how big the bar is set to be.
        let low = self.st.cfg.bar.edge == Edge::Bottom;
        let bar = (s.bar_reach(low) * scale) as i32;
        let (top, bottom) = if low { (m.y, m.y + m.h - bar) } else { (m.y + bar, m.y + m.h) };
        // It runs out of the block that was clicked and back into it.
        let from = s.island(Island::Status).or_else(|| s.island(Island::Pill)).map(|r| {
            let px = |v: f32, o: i32| o + (v * scale).round() as i32;
            [px(r.x, m.x), px(r.y, m.y), px(r.right(), m.x), px(r.bottom(), m.y)]
        });
        control::Place { right: m.x + m.w, top, bottom, low, scale: m.scale, from }
    }
    /// Somebody is about to open it: have the window and the graphics card ready.
    pub fn warm_control(&self, n: usize) {
        control::warm(self.control_place(&self.screens[n]), self.link.post(Msg::Control));
    }
    /// Open it on that screen, or close it.
    pub fn control(&mut self, monitor: isize) {
        let Some(s) = self.screen(monitor).or(self.screens.first()) else { return };
        let (place, id) = (self.control_place(s), s.m.id);
        self.st.monitor = id;
        if !control::shown() {
            self.close(false);
            // A bar that hides comes out for it, so there is a block to come out of. It leaves again once this is closed.
            if self.revealed.is_none() && !self.covered.contains(&id) && self.screen(id).is_some_and(|s| s.side != Side::Here) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
                self.aside();
            }
            // What Windows does not announce is asked for each time.
            let _ = self.to.net.send(net::Cmd::Refresh);
            let _ = self.to.light.send(power::Cmd::Refresh);
            self.feed_control();
        }
        control::toggle(place, self.link.post(Msg::Control));
    }

    pub fn feed_control(&self) {
        const NEAR: &str = r"Software\Microsoft\Windows\CurrentVersion\CDP";
        let st = &self.st;
        let song = st.track.as_ref().map(|t| control::Song { title: t.title.clone(), artist: t.artist.clone(), cover: st.cover.as_ref().map(|c| c.0.clone()), playing: t.playing });
        let nearby = util::reg_u32(HKEY_CURRENT_USER, NEAR, "NearShareChannelUserAuthzPolicy").is_some_and(|n| n > 0);
        control::set(|m| {
            (m.wifi, m.bluetooth, m.nearby) = (st.net.wifi, st.net.bluetooth, nearby);
            m.network.clone_from(&st.net.name);
            (m.volume, m.muted) = (st.sound.volume, st.sound.muted);
            m.bright = st.screens.iter().find(|s| s.monitor == st.monitor).map(|s| (s.monitor, s.level));
            m.focus = st.timer.as_ref().is_some_and(|t| t.focus);
            m.song = song;
        });
    }

    pub fn controlled(&mut self, a: control::Act) {
        use control::{Act as C, Tile};
        let quick = |q| Act::Open(What::Quick(q));
        let url = |u: &str| Act::Url(u.into());
        let act = match a {
            C::Slide(Tile::Volume, v) => return self.slide_to(&Slide::Volume, v),
            C::Slide(_, v) => {
                if let Some(m) = self.st.screens.iter().find(|s| s.monitor == self.st.monitor).map(|s| s.monitor) {
                    self.slide_to(&Slide::Brightness(m), v);
                }
                return;
            }
            C::WifiPower => match self.st.net.wifi {
                Some(on) => Act::Wifi(!on),
                None => url("ms-settings:network"),
            },
            C::Prev => Act::Media(media::Cmd::Prev),
            C::Play => Act::Media(media::Cmd::Toggle),
            C::Next => Act::Media(media::Cmd::Next),
            C::Mute => Act::Mute,
            C::SoundDevice => quick(Quick::Sound),
            C::Tile(t) => match t {
                Tile::Wifi if self.st.net.wifi.is_some() => quick(Quick::Wifi),
                Tile::Wifi => url("ms-settings:network"),
                Tile::Bluetooth => match self.st.net.bluetooth {
                    Some(on) => Act::Bluetooth(!on),
                    None => url("ms-settings:bluetooth"),
                },
                Tile::Nearby => url("ms-settings:crossdevice"),
                Tile::Focus if self.st.timer.as_ref().is_some_and(|t| t.focus) => Act::TimerStop,
                Tile::Focus => Act::Focus,
                Tile::Tasks => {
                    util::thread("open", || {
                        let _ = util::run("explorer.exe", "shell:::{3080F90E-D7AD-11D9-BD95-0000947B0257}", false);
                    });
                    return;
                }
                Tile::Cast => url("ms-settings-connectabledevices:devicediscovery"),
                Tile::Dark => {
                    let dark = self.st.pal.dark;
                    Act::Set(Rc::new(move |c| c.look.flip(dark)))
                }
                Tile::Calculator => url("calculator:"),
                Tile::Timer => url("ms-clock:"),
                Tile::Screenshot => url("ms-screenclip:"),
                Tile::Settings => quick(Quick::Main),
                Tile::Media | Tile::Brightness | Tile::Volume => return,
            },
            C::Nothing | C::Outside => return,
        };
        let at = crate::acts::At { monitor: self.st.monitor, ..self.keyboard() };
        self.act(act, at);
    }
}
