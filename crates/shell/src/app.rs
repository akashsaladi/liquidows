//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg, StatsAsk};
use crate::overlay::{in_the_corner, in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::topic;
use crate::win::{self, Call, Ev};
use liquidows_compose::{Bitmap, Gfx};
use liquidows_core::agents::{Agent, Phase};
use liquidows_core::banners::Hush;
use liquidows_core::color::{Color, Palette};
use liquidows_core::config::{Agents, BlackGlass, Config, DiskShows, Edge, Glass, Hide, Island, MotionSpeed, MotionStyle, Seat, Theme};
use liquidows_core::edit::TextBox;
use liquidows_core::i18n::tr;
use liquidows_core::release::{Memory, News, Version};
use liquidows_core::stash::StashKind;
use liquidows_core::store::{self, KeptTimer};
use liquidows_core::toast::{Button, Kind};
use liquidows_core::tray_menu::{self, Foreground, MenuFocus};
use liquidows_core::usage::{self, Turn};
use liquidows_core::{rect, Rect};
use liquidows_motion::{Motion, Speed, Style};
use liquidows_platform as os;
use liquidows_platform::{audio, banners, calls, keys, leave, media, net, notify, power, taskbar, tray, util, wins};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
/// Until a pill that comes out of the edge can be read. The time it stays begins then.
const COMES: Duration = Duration::from_millis(600);
/// How long the pill keeps something that others wait behind, and how many may wait. The rest is in the home panel.
const BRIEFLY: Duration = Duration::from_millis(2500);
const WAITING: usize = 8;
/// So many letters the pill has room for.
const LINE: usize = 44;
/// What is pointed at stays, but for no longer than that if another one waits.
const POINTED: Duration = Duration::from_secs(10);
/// So many of them for somebody who has been away.
const RECENT: usize = 3;
/// A reminder stays longer than a message, as nobody is waiting for it.
const REMINDS: Duration = Duration::from_secs(30);
/// Nobody lets it ring for longer. By then the program has usually taken its notification away.
const RINGS: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Minute,
    Second,
    Stats,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    /// Is anything covering a screen?
    Look,
    Cover,
    Tip,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// The pointer calls the pill.
    Summon,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    Apps,
    Files,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Github,
    Limits,
    Agents,
    /// Is there a new version?
    Update,
    /// What an update has left behind can go.
    Clean,
    Save,
    Restyle,
    Display,
    Trim,
    /// The control centre is made ready, so that it opens at once.
    Control,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
    /// A program that did not want to quit may be asked again.
    Leaving,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 6 * 60 * 60_000;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
}

/// A window that may be a call, and the thread that looks after it.
pub struct Attended {
    window: isize,
    tell: std::sync::mpsc::Sender<calls::Cmd>,
    /// It has been asked to make room.
    hidden: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    /// While something needs them.
    pub notes: Option<Sender<notify::Cmd>>,
    pub light: Sender<power::Cmd>,
    pub power: Sender<power::Pick>,
    pub stats: Sender<StatsAsk>,
    pub clips: Sender<()>,
    pub loader: Loader,
}
impl Services {
    pub fn notes(&self, c: notify::Cmd) {
        if let Some(to) = &self.notes {
            let _ = to.send(c);
        }
    }
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    walls: HashMap<isize, Rc<Bitmap>>,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The last key pressed what has the focus, so the letter it makes is not for the field.
    pub key_used: bool,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Whose keyboard it was before a panel took it.
    pub before: isize,
    active: bool,
    tray_menu: Option<TrayMenu>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<(isize, Edge)>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<(isize, Edge)>,
    /// The screen where it called a pill that is on its own.
    called: Option<isize>,
    pub game: bool,
    visible: bool,
    display: bool,
    locked: bool,
    /// The player whose sound moves the bars.
    listening: Option<String>,
    used: (String, i64),
    /// The last notifications shown, and when.
    said: VecDeque<(String, Instant)>,
    /// Those that came while another one was being read.
    pub waiting: VecDeque<notify::Note>,
    /// Calls that were answered here. Windows may still list them.
    pub answered: Vec<u32>,
    /// Windows that may be a call, or are one.
    pub attended: Vec<Attended>,
    /// We hear of notifications, so nobody else has to show them.
    heard: bool,
    /// What Windows was last asked to keep to itself.
    hush: Option<Hush>,
    /// How often the listener had turned at the last look, and whether that goes on.
    turns: (u32, Instant),
    alive: bool,
    /// So many looks nobody has watched over us.
    unguarded: u32,
    /// When the drop was last heard.
    plopped: Option<Instant>,
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// When the rows in the list of tray icons changed places.
    pub tray_moved: Option<Instant>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: liquidows_core::stash::ShotOffers,
    /// What Windows shows the volume in, and whether the pill does it instead.
    bubble: (isize, liquidows_core::bubble::Bubble),
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

/// Whoever comes from Smooth finds everything set as it was there. Nothing of Smooth's is changed.
fn bring_settings() {
    if std::env::var_os("LIQUIDOWS_HOME").is_some() || file("config.toml").exists() {
        return;
    }
    let Some(from) = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Smooth")) else { return };
    for n in ["config.toml", "todos.json", "events.json"] {
        let _ = std::fs::copy(from.join(n), file(n));
    }
}

fn power_source_changed(before: Option<power::Battery>, after: Option<power::Battery>) -> bool {
    before.map(|b| (b.plugged, b.saver)) != after.map(|b| (b.plugged, b.saver))
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        bring_settings();
        crate::icons::open_kept(&file("icons.bin"));
        let cfg = Config::load(&file("config.toml"));
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        // As they were the last time, until Windows has told us; that takes seconds.
        st.apps = store::load(&file("apps.json"));
        st.own = store::load(&file("events.json"));
        st.stash = store::load(&file("stash.json"));
        st.screen = store::load(&file("screen.json"));
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        if !run.trial && !run.hands_off {
            banners::start(link.post(Msg::Hushed));
        }
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            media: media::start(link.post(Msg::Track), link.post(Msg::Players)),
            net: net::start(link.post(Msg::Net)),
            notes: st.cfg.reads_notifications().then(|| notify::start(link.post(Msg::Notes))),
            light: power::brightness(link.post(Msg::Screens)),
            power: power::schemes(link.post(Msg::Schemes)),
            stats: jobs::stats(&link),
            clips: jobs::clips(&link),
            loader: Loader::new(&link),
        };
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            agents_at: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            key_used: false,
            turned: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            before: 0,
            passing: None,
            active: false,
            tray_menu: None,
            covered: vec![],
            reached: vec![],
            revealed: None,
            called: None,
            game: false,
            visible: true,
            display: true,
            locked: false,
            listening: None,
            used: (String::new(), util::now()),
            said: VecDeque::new(),
            waiting: VecDeque::new(),
            heard: false,
            hush: None,
            answered: vec![],
            attended: vec![],
            turns: (0, Instant::now()),
            alive: true,
            unguarded: 0,
            plopped: None,
            failed: 0,
            tray_click: None,
            tray_moved: None,
            starting: vec![],
            switch_all: vec![],
            pasting: None,
            flight: None,
            shots: Default::default(),
            bubble: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            apps_at: None,
            apps_again: vec![],
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            quit: false,
        };
        a.tidy();
        if a.st.stash.forget_codes() {
            a.unsaved.stash = true;
            a.after(Tick::Save, 1000);
        }
        a.look();
        a.windows();
        a.build()?;
        // take_over reserves space after asking Explorer to hide its bar. Reserving it
        // in build would queue a strip helper per screen ahead of that request.
        a.take_over();
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        a.refresh_apps();
        // Or Start would open without them and jump to its full size a moment later.
        if a.st.cfg.search.recent {
            jobs::recent(&a.link);
        }
        a.wallpaper();
        a.power();
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.arrived();
        if !a.st.cfg.general.welcomed && !run.hands_off {
            a.open(What::Welcome(0), None, None);
        }
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        self.next_waiting();
        if self.dirty != 0 {
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn refresh(&mut self, dirty: u32) {
        if dirty & (topic::SOUND | topic::NET | topic::MEDIA | topic::TIMER | topic::VIEW | topic::POWER | topic::TRAY) != 0 && liquidows_control::alive() {
            self.feed_control();
        }
        let mut failed = false;
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            for s in &mut self.screens {
                s.recover_thumbs();
            }
            self.restyle();
            for s in &mut self.screens {
                let _ = s.refresh(&self.st, self.motion, &self.shown, topic::ALL);
            }
        }
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                let window = self.st.tasks.iter().find(|t| t.id == k).and_then(|t| t.windows.first().copied());
                self.to.loader.load(k, window);
            }
        }
        self.check_focus();
        self.demand();
        crate::uia::publish(self);
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Disk | Island::Network);
        let glance = self.panel() == Some(&What::Glance);
        let stats = glance || widget.is_some_and(|i| measured(&i)) || bar && self.st.cfg.bar.order.iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's load needs two looks.
            self.after(
                Tick::Stats,
                if self.st.cpu.len() < 2 {
                    250
                } else if glance || widget.is_some() {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let home = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home);
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if home && playing {
            self.after(Tick::Second, 1000);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let ends = [self.st.volume_until, self.st.call().map(|c| c.until), self.st.toast.as_ref().map(|t| t.until), self.st.code.as_ref().map(|c| c.until), self.st.shot.map(|s| s.until)];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        self.hush();
        self.make_room();
        // Windows rings by itself for the calls it shows.
        let may = self.st.cfg.alerts.sound && !self.quiet() && !self.game && !self.run.hands_off;
        os::plop::ring(self.st.call().filter(|c| may && c.rings).map(|c| c.note.id));
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        let player = self.st.track.as_ref().filter(|_| dance).map(|t| t.app.clone());
        if player != self.listening {
            self.listening = player.clone();
            if let Some(app) = player {
                audio::listen(app, self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                self.st.levels = [0.0; os::audio::BANDS];
                let time = if self.motion.reduced { Duration::from_millis(1) } else { Duration::from_millis(250) };
                for s in &self.screens {
                    s.levels(&[0.0; 5], time);
                }
            }
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Minute => {
                self.st.now = util::local_now();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                self.look_after();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                self.dirty |= topic::TIMER | if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home) { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(i)) => Some(*i),
                    _ => None,
                };
                let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
                let disk_bar = bar && self.st.cfg.bar.order.contains(&Island::Disk);
                let glance = self.panel() == Some(&What::Glance);
                let ask = StatsAsk {
                    disks: glance || widget == Some(Island::Disk) || disk_bar,
                    disk_activity: widget == Some(Island::Disk) || disk_bar && self.st.cfg.bar.disk == DiskShows::Activity,
                    top: match widget {
                        _ if glance => Some(true),
                        Some(Island::Memory) => Some(true),
                        Some(Island::Cpu) => Some(false),
                        _ => None,
                    },
                };
                let _ = self.to.stats.send(ask);
            }
            Tick::Pill => {
                let now = Instant::now();
                // It stays while it is pointed at, as somebody is reading it.
                let read = matches!(self.hover, Some((_, Slot::Bar(Island::Pill), _)));
                match &mut self.st.toast {
                    Some(t) if t.until <= now && read && (self.waiting.is_empty() || now < t.since + POINTED) => t.until = now + Duration::from_millis(1200),
                    Some(t) if t.until <= now => self.st.toast = None,
                    _ => {}
                }
                self.st.calls.retain(|c| c.until > now);
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.pass_on();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                self.look_around();
                self.after(Tick::Look, 2000);
            }
            Tick::Cover => taskbar::cover_again(),
            Tick::Tip => self.show_tip(),
            Tick::Unhover => {
                if self.soft {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if let Some(s) = self.screens.iter().find(|s| !s.out(self.nearest(s)) && !self.covered.contains(&s.m.id) && self.at_edge(s) && !self.in_the_middle_above(s) && !self.on_pill(s)) {
                    self.revealed = Some((s.m.id, self.nearest(s)));
                    self.look_around();
                }
            }
            Tick::Summon => {
                if let Some(id) = self.screens.iter().find(|s| self.in_the_middle_above(s) && !self.covered.contains(&s.m.id)).map(|s| s.m.id) {
                    self.called = Some(id);
                    self.look_around();
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.st.cfg.search.files && q.chars().count() >= 2 {
                    jobs::files(&self.link, q);
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                let cmd = match self.panel() {
                    Some(What::Quick(Quick::Wifi)) => net::Cmd::Scan,
                    Some(What::Quick(Quick::Bluetooth)) => net::Cmd::Devices,
                    _ => return,
                };
                let _ = self.to.net.send(cmd);
                self.after(Tick::Rescan, 10_000);
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Limits => {
                jobs::limits(&self.link, &self.st.cfg.ai);
                self.after(Tick::Limits, if self.st.cfg.bar.order.contains(&Island::Ai) { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = liquidows_platform::agents::root().and_then(|r| liquidows_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, 2000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Update => {
                if self.st.cfg.general.updates && !self.st.update.busy() {
                    crate::update::look(&self.link);
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Display => self.rebuild(),
            Tick::Control if self.screens.is_empty() || liquidows_control::alive() => {}
            Tick::Control => self.warm_control(0),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => {
                self.tray_click = None;
                let ours = self.screens.iter().any(|s| s.input == wins::foreground());
                if !ours && !self.soft && self.tray_menu.is_none() && self.panel().is_some_and(|p| matches!(p, What::Quick(_) | What::Glance)) {
                    self.close(false);
                }
            }
            Tick::TrayMenu => self.tray_foreground(true),
            Tick::Leaving => {
                self.st.leaving.retain(|_, l| *l == Leaving::Asked || l.ends());
                self.dirty |= topic::TRAY;
            }
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                self.active = on;
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                // The first click on an icon may bring its program forward; the second one still needs the icon.
                if !on && self.tray_click.is_some() {
                    return;
                }
                // Clicking anywhere else closes what is open. If it is on another screen, the keyboard has only gone there.
                let here = |p: &Option<Panel>| p.as_ref().is_some_and(|p| self.screen(p.monitor).is_none_or(|s| s.input == h));
                // What is in the middle of the screen is a window of its own, and stays next to the others.
                if !on && !self.soft && here(&self.shown.panel) && !self.panel().is_some_and(in_the_middle) {
                    self.close(false);
                } else if !on {
                    if here(&self.shown.menu) {
                        self.close_menu();
                    }
                    if matches!(self.panel(), Some(What::Settings(_) | What::Welcome(_))) {
                        // What is typed now goes elsewhere.
                        self.set_field(None);
                    }
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Display => self.after(Tick::Display, 400),
            Ev::Resumed => {
                self.look_at_lock();
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
                self.power();
                self.refresh_power();
            }
            Ev::Visible(on) => {
                self.display = on;
                self.seen();
            }
            Ev::Locked(on) => {
                self.locked = on;
                self.seen();
            }
            Ev::Power => {
                if self.power() {
                    self.refresh_power();
                }
            }
            Ev::Explorer => {
                // A new taskbar knows nothing about the old one, nor about our strips.
                if !self.run.trial {
                    taskbar::cover_again();
                }
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Strip => {
                for s in &mut self.screens {
                    s.check_strip(&self.st);
                }
            }
            Ev::Ending => {
                self.screen_time();
                self.save();
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Control) => {
                let here = self.here();
                self.control(here);
            }
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Drop(h, files, text) => self.dropped(h, files, text),
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            for s in &self.screens {
                // A tray app's own popup must be free to appear over the list of them.
                if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                    s.raise();
                }
            }
        }
        self.after(Tick::Windows, 40);
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.shows(Island::Apps)) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        let h = wins::root_owner(wins::foreground());
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        let desktop = || matches!(wins::class_of(h).as_str(), "Progman" | "WorkerW");
        if self.st.front != h && (self.st.wins.iter().any(|w| w.hwnd == h) || desktop()) {
            self.st.front = h;
            self.dirty |= topic::APPS;
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(k) => self.key(k),
            Msg::Players(players) => {
                st.players = players;
                self.dirty |= topic::PLAYERS;
            }
            Msg::Track(t) => {
                let new = t.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = liquidows_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                st.track = t;
                self.dirty |= topic::MEDIA;
            }
            Msg::Levels(v) => {
                let playing = st.track.as_ref().is_some_and(|t| t.playing);
                let Some(v) = active_levels(self.listening.is_some(), playing, v) else { return };
                st.levels = v;
                let flat = v == [0.0; os::audio::BANDS];
                for s in self.screens.iter().filter(|s| flat || s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(s) => {
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::App(_), ..));
                if !mine && st.sound != s {
                    let turned = st.sound.device == s.device && (st.sound.volume, st.sound.muted) != (s.volume, s.muted);
                    st.sound = s;
                    self.dirty |= topic::SOUND;
                    if turned && self.bubble.1.volume(Instant::now()) {
                        self.instead_of_bubble();
                    }
                }
            }
            Msg::Net(n) => {
                if st.net != n {
                    st.net = n;
                    self.dirty |= topic::NET;
                }
            }
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Schemes((mode, plans)) => {
                if (st.mode, &st.plans) != (mode, &plans) {
                    (st.mode, st.plans) = (mode, plans);
                    self.dirty |= topic::POWER;
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Hushed(h) => self.st.hushed = h,
            Msg::Call((window, news)) => self.call_news(window, news),
            Msg::Windows(wins::Change::Caller(h)) => self.attend(h),
            Msg::Tray(e) => self.tray(e),
            Msg::Left(pid, name, how) => self.left(pid, &name, how),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Foreground) => {
                self.tray_foreground(false);
                if self.game {
                    self.after(Tick::Windows, 40);
                }
            }
            Msg::Windows(wins::Change::Moved) => self.after(Tick::Look, 60),
            Msg::Windows(wins::Change::Bubble(h)) => {
                self.bubble.0 = h;
                if self.bubble.1.window(Instant::now()) {
                    self.instead_of_bubble();
                }
            }
            Msg::Windows(wins::Change::Taskbar) => {
                if !self.run.trial {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Stats(s, top) => {
                st.cpu.push_back(s.cpu);
                st.traffic.push_back((s.down as f32, s.up as f32));
                while st.cpu.len() > 60 {
                    st.cpu.pop_front();
                }
                while st.traffic.len() > 60 {
                    st.traffic.pop_front();
                }
                st.stats = s;
                if let Some(t) = top {
                    st.top = t;
                }
                self.dirty |= topic::STATS;
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
            }
            Msg::Apps(v) => {
                let changed: Vec<String> = v.iter().filter(|a| st.apps.iter().any(|b| a.id == b.id && (&a.target, &a.place) != (&b.target, &b.place))).map(|a| a.id.clone()).collect();
                let link = self.link.clone();
                crate::icons::ahead(v.iter().map(|a| a.id.clone()).collect(), changed, move |k, p| link.send(Msg::Icon(k, Some(p))));
                if st.apps == v {
                    return;
                }
                if let Err(e) = store::save(&file("apps.json"), &v) {
                    eprintln!("apps.json: {e}");
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS | topic::TRAY;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::Files(q, v) => {
                if st.draft(Field::Search).trim() == q {
                    st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
                    st.results.extend(v.iter().map(crate::search::file_hit));
                    crate::search::sort(&mut st.results);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) => {
                st.events = v;
                self.dirty |= topic::AGENDA;
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Limits(accounts, found) => {
                if st.found.codex_since != found.codex_since {
                    // A new account's lower usage is not a reset of the previous plan.
                    self.used_up.retain(|(id, _, _), _| id != "codex");
                }
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Updated(Ok(())) => {
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.keep_timer();
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                if self.panel() != Some(&What::Update) {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.or(Color::parse(liquidows_core::color::BRAND)).unwrap_or(st.accent);
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
            }),
            Msg::Picked(p) => self.picked(p),
            Msg::Control(a) => self.controlled(a),
            Msg::Glass(monitor, seen) => {
                use liquidows_control::Seen;
                // Its reference has come along, so it is let go here whatever becomes of it.
                let chain = match seen {
                    Seen::Pane(_, p) | Seen::Liquid(_, p, _) => Some(unsafe { <windows::core::IUnknown as windows::core::Interface>::from_raw(p as _) }),
                    _ => None,
                };
                if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == monitor) {
                    match (seen, &chain) {
                        (Seen::Pane(id, _), Some(c)) => s.saw(st, id, c),
                        (Seen::Liquid(id, _, area), Some(c)) => s.flows(id, c, area),
                        (Seen::Open(id), _) => s.opens(id, self.motion),
                        (Seen::Done(id, back), _) if s.arrives(id, back) => self.dirty |= topic::ALL,
                        _ => {}
                    }
                }
            }
            Msg::Sender(id) => self.show(&id),
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        liquidows_core::i18n::set_language(liquidows_core::i18n::resolve(&cfg.general.language, sys.language));
        liquidows_core::i18n::set_typed(&util::typed_languages());
        self.gfx.shared.set_locale(liquidows_core::i18n::tag());
        let dark = match cfg.look.theme {
            Theme::Dark | Theme::Black | Theme::Glass => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = match cfg.look.accent.as_str() {
            "windows" => sys.accent.map(|c| liquidows_core::color::readable(liquidows_core::color::rgb(c))),
            c => Color::parse(c),
        };
        let accent = accent.unwrap_or(self.st.accent);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        // What is glass in the black theme is the same glass as in the other one.
        (self.st.pal, self.st.bar_pal) = match cfg.look.theme {
            Theme::Black if cfg.look.glass == Glass::Solid => (Palette::black(accent), Palette::black(accent)),
            Theme::Black if cfg.look.black == BlackGlass::Semi => (Palette::black(accent), Palette::glass()),
            Theme::Black | Theme::Glass => (Palette::glass(), Palette::glass()),
            _ => {
                let p = Palette::new(dark, accent, cfg.look.tint);
                (p, p)
            }
        };
        liquidows_compose::glass::PLAIN.store(self.st.bar_pal.bare, Relaxed);
    }
    /// Without transparency in Windows there is nothing to blur. That is off whenever the battery is spared, too. Bare glass
    /// does without the blur of Windows, like the control centre, and is what it is either way.
    fn solid(&self) -> bool {
        !self.st.look.transparency && !self.st.bar_pal.bare || self.st.cfg.look.glass == Glass::Solid
    }
    fn wallpaper_glass(&self) -> bool {
        self.st.cfg.look.glass == Glass::Wallpaper || (self.st.cfg.look.glass == Glass::Live && !util::win11())
    }
    pub fn restyle(&mut self) {
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let (id, link) = (s.m.id, std::sync::Mutex::new(self.link.clone()));
            let ready = std::sync::Arc::new(move |seen| link.lock().unwrap().send(Msg::Glass(id, seen)));
            let _ = s.restyle(&self.st, self.motion, solid, wall, ready);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let v = if self.wallpaper_glass() { self.screens.iter().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v);
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        let all = util::monitors();
        match self.run.screens {
            0 if self.st.cfg.bar.all_screens => all,
            0 => all.into_iter().take(1).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    fn build(&mut self) -> Result<()> {
        self.screens.clear();
        for m in self.monitors() {
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.restyle();
        // Both take a while to answer, and the panel that shows them should open complete.
        let _ = self.to.light.send(power::Cmd::Refresh);
        let _ = self.to.power.send(power::Pick::Refresh);
        self.after(Tick::Control, 1500);
        Ok(())
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        let same = {
            let now = self.monitors();
            now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m)
        };
        if same {
            if self.gfx.recover() {
                for s in &mut self.screens {
                    s.recover_thumbs();
                }
                self.restyle();
            } else {
                for s in &mut self.screens {
                    s.check_thumbs();
                }
            }
            for s in &mut self.screens {
                s.check_strip(&self.st);
            }
            return;
        }
        self.start_over();
    }
    pub fn start_over(&mut self) {
        (self.shown, self.hover, self.pointer, self.focus, self.switch_cursor) = (Shown::default(), None, None, None, None);
        self.grab = crate::input::Grab::None;
        liquidows_control::forget();
        self.gfx.recover();
        if self.build().is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
            } else {
                self.reserve();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        self.hush();
        self.wallpaper();
        self.look_around();
        // Only now it is known where the pill is out.
        self.make_room();
    }

    /// Something other than the keys has changed the volume, and Windows is about to say so.
    fn instead_of_bubble(&mut self) {
        // Whoever leaves the volume keys to Windows wants its bubble, and in a game nothing of ours is in the way.
        if keys::VOLUME.load(Relaxed) && !self.game {
            wins::hide_bubble(self.bubble.0);
            self.volume_shown();
        }
    }
    fn take_keys(&self) {
        let g = &self.st.cfg.general;
        let on = !self.run.trial && !self.game;
        let win_only = !self.run.trial && self.game && g.win_key;
        keys::WIN_ONLY.store(win_only, Relaxed);
        keys::WIN.store(on && g.win_key, Relaxed);
        let alt_tab = !self.run.trial && g.alt_tab;
        keys::ALT_TAB.store(alt_tab, Relaxed);
        keys::VOLUME.store(on && g.media_keys, Relaxed);
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::CLIPS.store(on && clips, Relaxed);
        keys::NOTES.store(on && self.st.cfg.home.notifications, Relaxed);
        if win_only || alt_tab || on && (g.win_key || g.media_keys || clips) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
    }
    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        self.take_keys();
        let g = &self.st.cfg.general;
        let on = !self.run.trial;
        if on && g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else if on {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
        }
        self.reserve();
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered || c.bar.menu_bar(), Relaxed);
        let on = c.bar.reserve_space && c.general.replace_taskbar && !self.run.trial;
        for s in &mut self.screens {
            s.reserve(&self.st, on);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| liquidows_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            let own = liquidows_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || liquidows_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            liquidows_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = liquidows_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        for t in liquidows_core::tasks::opened(&st.tasks, &tasks).filter(|t| t.id.contains(":\\") && st.icons.borrow().contains_key(&t.id)) {
            // Its picture was looked for while there was no window to ask.
            self.to.loader.load(t.id.clone(), t.windows.first().copied());
        }
        if tasks != st.tasks || list != st.wins {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        self.activated();
        // The last window of the app that is being looked at is gone, so there is nothing to look at.
        if matches!(self.panel(), Some(What::Windows(id)) if !self.st.owner.values().any(|o| o == id)) {
            self.close(!self.soft);
        }
        if let Some(p) = &self.passing {
            // Nobody has started a call that comes in.
            let calls = |h| self.attended.iter().any(|a| a.window == h);
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd) && !calls(w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
    }

    /// Step aside on screens where something covers everything; respect the Start and switcher preferences in games.
    pub fn look_around(&mut self) {
        let foreground = wins::foreground();
        // Start takes focus from the game. Keep checking the window it will return to.
        let front = if self.game && self.panel().is_some() && self.before != 0 && self.screens.iter().any(|s| s.input == foreground) { self.before } else { foreground };
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        for s in &self.screens {
            for (edge, area) in s.areas(&self.st).into_iter().filter(|(e, _)| self.st.cfg.bar.hide_at(*e) == Hide::Covered || self.st.cfg.bar.menu_bar() && *e == Edge::Top) {
                if self.st.wins.iter().any(|w| !w.minimized && wins::reaches(w.hwnd, s.m.id, area)) {
                    self.reached.push((s.m.id, edge));
                }
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = self.st.wins.iter().find(|w| w.monitor == s.m.id && !w.minimized).map(|w| w.hwnd);
            if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id)) {
                covered.push(s.m.id);
            }
        }
        let front_is_game = !covered.is_empty() && {
            let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
            let known = exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase())) || wins::listed_game(&exe);
            wins::fullscreen(front).is_some() && known || wins::game_running()
        };
        let front_is_shell_overlay = self.game && !front_is_game && wins::shell_overlay(front);
        let game = step_aside_game(self.st.cfg.games.step_aside, self.game, !covered.is_empty(), front_is_game, front_is_shell_overlay);
        if game != self.game {
            self.game = game;
            if game {
                self.close(false);
                self.take_keys();
            } else {
                self.take_over();
            }
            for s in &self.screens {
                s.vanish(game);
            }
            self.dirty |= topic::CLOCK;
        }
        if let Some((m, edge)) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = !covered.contains(&m) && self.screens.iter().any(|s| s.m.id == m && self.near(s, edge));
            let busy = liquidows_control::shown() || self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None) || self.in_tray_menu();
            // Below the menu bar the pill hangs further down than that.
            let on_pill = self.st.cfg.bar.menu_bar()
                && !self.st.cfg.bar.pill_apart
                && !covered.contains(&m)
                && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if self.screens.iter().any(|s| s.m.id == m && s.input == w));
            if !near && !busy && !on_pill {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        self.covered = covered;
        if let Some(m) = self.called {
            // It stays as long as the pointer does, or something is open there.
            let busy = !matches!(self.grab, crate::input::Grab::None);
            let there = self.screens.iter().any(|s| s.m.id == m && (self.in_the_middle_above(s) || self.on_pill(s)));
            if self.covered.contains(&m) || !self.st.cfg.bar.free_pill() || !there && !busy {
                self.called = None;
            } else {
                self.after(Tick::Look, 300);
            }
        }
        // The settings stay open next to other windows, but not on top of a video.
        if self.shown.panel.as_ref().is_some_and(|p| matches!(p.what, What::Settings(_)) && wins::fullscreen(front) == Some(p.monitor)) {
            self.close(false);
        }
        self.aside();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id) || self.game && self.covered.is_empty();
            self.screens[n].keep_off(&self.st, full);
            let s = &self.screens[n];
            let away = |e: Edge| {
                full || match self.st.cfg.bar.hide_at(e) {
                    Hide::Never => false,
                    Hide::Covered => self.reached.contains(&(id, e)),
                    Hide::Always => true,
                }
            };
            let free = self.st.cfg.bar.free_pill();
            // What grows out of a pill that is on its own needs no bar.
            let from_pill = free && self.shown.panel.as_ref().is_some_and(|p| p.monitor == id && crate::overlay::grows_from(&self.st, &p.what) == Some(Island::Pill));
            let edges = self.st.cfg.bar.edge.both();
            // It does not leave from under the pointer, except for something that is full screen.
            let under = edges.iter().copied().find(|e| away(*e) && !full && s.out(*e) && self.revealed.is_none() && self.near(s, *e));
            // Each edge of a bar that is taken apart is on its own. What is open belongs to the one it came out of.
            let (up, down) = (edges[0], edges.last().copied().unwrap_or(edges[0]));
            let (away_up, away_down) = (away(up), away(down));
            if let Some(e) = under {
                self.revealed = Some((id, e));
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let lower = |p: &Option<Panel>| up != down && p.as_ref().is_some_and(|p| crate::layout::near(&self.st, s.ctx, p.from) == down);
            // The menu of a pill that is out without the bar does not need that either.
            let own_menu = free && s.side != Side::Here && s.shows(Island::Pill);
            let (panel_low, menu_low) = (lower(&self.shown.panel), lower(&self.shown.menu));
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what) || in_the_corner(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            // A screenshot preview can float above the pill while the other islands stay hidden.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = (if free { s.shows(Island::Pill) } else { s.side == Side::Pill }) && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if w == s.input);
            let used = |low: bool| panel == Some(false) && !shot && !from_pill && panel_low == low || panel.is_none() && menu && menu_low == low && (low || !own_menu);
            let dock = !away_down || self.revealed == Some((id, down)) || used(true);
            let side = Side::of(Scene {
                away: away_up,
                revealed: self.revealed == Some((id, up)),
                used: used(false),
                middle: panel == Some(true) || cargo || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id),
                news: !free && (pointed || shot || self.news(full)),
            });
            let pill = free && (pointed || shot || from_pill || self.news(full) || self.called == Some(id) || menu && s.shows(Island::Pill));
            // On the wallpaper the words of a menu bar need no glass, over a window they do.
            let clear = self.st.cfg.bar.menu_bar() && !self.st.cfg.bar.menu_glass && !self.reached.contains(&(id, Edge::Top));
            if self.screens[n].uncover(clear) {
                self.dirty |= topic::WALL;
            }
            let s = &self.screens[n];
            if s.side != side || up != down && s.dock != dock || free && s.shows(Island::Pill) != pill {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, dock, pill, from_pill, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is, and a call that is nowhere else.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        // A code is offered for longer than anyone wants the pill in the way.
        let code = self.new_code();
        let shot = st.shot.is_some_and(|s| s.until > now);
        let call = !self.game && st.call().is_some_and(|c| !full || c.rings || st.cfg.alerts.calls);
        st.volume_until.is_some_and(|t| t > now) || call || !full && (shot || st.toast.as_ref().is_some_and(|t| t.until > now) || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    fn depth(&self, s: &Overlay, edge: Edge) -> Option<i32> {
        let (x, y) = self.pointer();
        let from = |e: Edge| match e {
            Edge::Bottom => s.m.y + s.m.h - 1 - y,
            Edge::Top | Edge::Setup => y - s.m.y,
            Edge::Left => x - s.m.x,
            Edge::Right => s.m.x + s.m.w - 1 - x,
        };
        (util::monitor_at(x, y) == s.m.id).then(|| from(edge))
    }
    /// The edge with something of the bar that the pointer is closest to.
    pub fn nearest(&self, s: &Overlay) -> Edge {
        match self.st.cfg.bar.edge {
            Edge::Setup if self.pointer().1 > s.m.y + s.m.h / 2 => Edge::Bottom,
            Edge::Setup => Edge::Top,
            e => e,
        }
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| self.st.cfg.bar.edge.along(s.point(x - s.m.x, y - s.m.y)))
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s, self.nearest(s)).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    fn near(&self, s: &Overlay, edge: Edge) -> bool {
        // A menu bar lies over the title bars of windows, which somebody may be after.
        let far = if self.st.cfg.bar.menu_bar() && edge == Edge::Top { crate::layout::MENU + 12.0 } else { 80.0 };
        self.depth(s, edge).is_some_and(|d| (d as f32) < far * s.scale)
    }
    /// The pointer is in the middle of the upper edge, or of the menu bar if that is there, where a pill of its own comes out.
    pub fn in_the_middle_above(&self, s: &Overlay) -> bool {
        let deep = if s.out(Edge::Top) { crate::layout::MENU * s.scale } else { (6.0 * s.scale).max(4.0) };
        let x = (self.pointer().0 - s.m.x - s.m.w / 2).abs() as f32;
        self.st.cfg.bar.free_pill() && x <= crate::layout::QUIET / 2.0 * s.scale && self.depth(s, Edge::Top).is_some_and(|d| (0.0..=deep).contains(&(d as f32)))
    }
    /// It is on the pill, or close to it.
    pub fn on_pill(&self, s: &Overlay) -> bool {
        let (x, y) = self.pointer();
        let (x, y) = s.point(x - s.m.x, y - s.m.y);
        self.st.cfg.bar.free_pill() && s.shows(Island::Pill) && s.island(Island::Pill).is_some_and(|r| r.inset(-12.0, -12.0).contains(x, y))
    }

    fn power(&mut self) -> bool {
        let before = self.st.battery;
        let b = power::battery();
        if b != before {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
        power_source_changed(before, b)
    }
    fn refresh_power(&mut self) {
        let _ = self.to.power.send(power::Pick::Refresh);
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let island = match &what {
            What::Widget(i) => *i,
            What::Glance => Island::Glance,
            What::Weather | What::Quick(_) => Island::Status,
            What::Start if crate::overlay::floats(&self.st, &what) => Island::Apps,
            What::Windows(_) => Island::Apps,
            _ => Island::Pill,
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            if !crate::overlay::floats(&self.st, &what) || crate::overlay::panel_owner(&what).is_none() {
                return s.island(island).or_else(|| s.island(Island::Pill));
            }
            // Keyboard shortcuts use the same button as a click.
            let bar = s.surface(Slot::Bar(island)).or_else(|| s.surface(Slot::Bar(Island::Pill)))?;
            let button = bar.page.out.spots.iter().find(|b| matches!(&b.act, Act::Toggle(w) if *w == what));
            Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
        });
        if self.game && matches!(what, What::Start | What::Switcher) {
            if let Some(screen) = self.screen(monitor) {
                screen.vanish(false);
            }
        }
        let fresh = self.panel() != Some(&what);
        let was = std::mem::take(&mut self.soft);
        self.shown.panel = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        // A game can keep recentering the pointer until it loses foreground focus.
        let switcher = what == What::Switcher;
        if !self.run.hands_off && (!switcher || self.game || wins::fullscreen(wins::foreground()).is_some() || win::cursor_confined()) {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    let front = liquidows_control::beyond(front);
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
                if switcher && wins::foreground() == h {
                    win::release_cursor();
                    self.switch_cursor = Some(self.pointer());
                }
            }
        }
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.shown.panel = Some(Panel { what, monitor, from });
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        let watch = matches!(w, What::Quick(Quick::Sound));
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        match w {
            What::Start => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                if self.st.cfg.search.recent {
                    jobs::recent(&self.link);
                }
            }
            What::Clips => self.open_clips(),
            What::Home => {
                self.st.day = self.st.today();
                self.st.now = util::local_now();
            }
            What::Quick(q) => {
                let _ = self.to.power.send(power::Pick::Refresh);
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Glance | What::Widget(Island::Memory | Island::Cpu | Island::Disk | Island::Network) => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::Settings(_) => {
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font), (Field::Github, &c.feeds.github)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.autostart = crate::install::autostart();
                self.st.unkept = notify::unkept();
                self.st.claude_ready = crate::install::claude_ready();
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else { return };
        if p.what == What::Switcher {
            self.clear_switch();
        }
        self.commit_field();
        self.set_field(None);
        self.forget_password();
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.focus = None;
        self.soft = false;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.input == mine) {
            // The window that was in front may be the one that was just closed.
            let next = Some(self.before).filter(|w| wins::exists(*w)).or_else(|| self.st.wins.iter().find(|w| !w.minimized && wins::exists(w.hwnd)).map(|w| w.hwnd));
            if let Some(w) = next {
                wins::activate(w);
            }
        }
        self.before = 0;
        if self.game {
            if let Some(screen) = self.screen(p.monitor) {
                screen.vanish(true);
            }
        }
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
    }
    /// The window that a menu of ours closed or put away is gone, and Windows has given the keyboard back to us, who have no use for it. The
    /// next window gets it.
    fn pass_on(&mut self) {
        let idle = self.shown.panel.is_none() && self.shown.menu.is_none() && self.passing.is_none() && self.pasting.is_none() && !liquidows_control::shown();
        if !idle || !self.st.cfg.bar.menu_bar() || self.run.hands_off || !self.screens.iter().any(|s| s.input == wins::foreground()) {
            return;
        }
        if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && wins::exists(w.hwnd)).map(|w| w.hwnd) {
            wins::activate(h);
        }
    }
    /// Nothing was chosen from it. A menu bar is used for a moment in the middle of something else, so whoever had the keyboard gets it back.
    pub fn dismiss_menu(&mut self) {
        let open = self.shown.menu.is_some();
        self.close_menu();
        let ours = |h: isize| self.screens.iter().any(|s| s.input == h);
        if open && self.st.cfg.bar.menu_bar() && self.shown.panel.is_none() && !self.run.hands_off && ours(wins::foreground()) && wins::exists(self.before) {
            wins::activate(std::mem::take(&mut self.before));
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.clear_tray_menu();
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.focus = None;
        self.shown.menu = Some(Panel { what, monitor, from: rect(x, y, 0.0, 0.0) });
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                if wins::foreground() != h {
                    self.before = liquidows_control::beyond(wins::foreground());
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        if self.to.notes.is_none() {
            // Read before they were switched off.
            return;
        }
        match e {
            notify::Event::Denied => (self.st.notes_denied, self.heard) = (true, false),
            notify::Event::All(v, new) => {
                (self.st.notes_denied, self.heard, self.alive) = (false, true, true);
                self.answered.retain(|id| v.iter().any(|n| n.id == *id));
                self.st.notes = v;
                self.st.notes.retain(|n| !self.answered.contains(&n.id));
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                // Somebody has given up, or it was answered elsewhere.
                let there = |id: u32| id == 0 || self.st.notes.iter().any(|n| n.id == id);
                self.st.calls.retain(|c| c.window.is_some() || there(c.note.id));
                self.waiting.retain(|n| there(n.id));
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    pub fn quiet(&self) -> bool {
        self.st.cfg.alerts.do_not_disturb || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        // A balloon and the notification made of it differ in their spaces.
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        self.said.retain(|s| s.1.elapsed() < Duration::from_secs(4));
        let again = self.said.iter().any(|s| s.0 == text) && n.kind != Kind::Call;
        self.said.push_back((text, Instant::now()));
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.agents.is_some() && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        // The number of somebody who calls is no code.
        if self.st.cfg.alerts.codes && n.kind != Kind::Call {
            if let Some(d) = liquidows_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                if !self.quiet() {
                    // The message it interrupts goes on afterwards.
                    self.put_back();
                    crate::uia::announce(self, &format!("{} {}", n.title, n.body));
                    self.plop();
                }
                return;
            }
        }
        if !self.st.cfg.alerts.in_pill || self.quiet() {
            return;
        }
        let windows = self.st.cfg.hushes().is_some() && self.st.hushed.hush.is_some() && self.st.hushed.shows(n.kind, &n.aumid);
        if n.kind == Kind::Call {
            // During a game it is left to Windows, as nobody could press anything here.
            if !self.game {
                self.called(n);
            }
            return;
        }
        if windows {
            return;
        }
        crate::uia::announce(self, &format!("{} {} {}", n.app, n.title, n.body));
        self.plop();
        let (now, held, read) = (Instant::now(), self.held(), self.pointed_at());
        match &mut self.st.toast {
            Some(t) if t.until > now => {
                let shown = t.since + COMES + BRIEFLY;
                let next = if now < shown { joined(&t.note, &n) } else { Some(n.clone()) };
                let next = next.filter(|_| !held && self.waiting.is_empty() && same_chat(&t.note, &n));
                if let Some(n) = next {
                    // The next line of the same chat.
                    *t = Toast { until: now + COMES + time(&self.st.cfg, &n), note: n, since: now, to: To::Sender };
                } else {
                    // Whoever is about to click on it gets what they see.
                    if !read {
                        t.until = t.until.min(shown).max(now);
                    }
                    self.wait(n);
                }
            }
            _ if held || !self.waiting.is_empty() => self.wait(n),
            _ => self.st.toast = Some(Toast { until: now + COMES + time(&self.st.cfg, &n), note: n, since: now, to: To::Sender }),
        }
        self.dirty |= topic::NOTES;
    }
    /// Somebody is calling. Who rings is decided now: whatever changes meanwhile, Windows neither begins nor stops in the middle.
    fn called(&mut self, n: notify::Note) {
        self.put_back();
        let rings = self.st.hushed.owes(Kind::Call, &n.aumid);
        // Something open may have grown out of the pill. If the call is nowhere else, it makes room.
        if !self.st.hushed.shows(Kind::Call, &n.aumid) && self.pill_is_open() {
            self.close(true);
        }
        crate::uia::announce(self, &format!("{} {}", n.title, n.body));
        let now = Instant::now();
        self.st.calls.retain(|c| c.until > now && c.note.id != n.id);
        self.st.calls.push(Caller { note: n, until: now + RINGS, rings, window: None });
        self.dirty |= topic::NOTES;
    }
    /// A window that may be a call, of a program that says nothing about it to Windows.
    fn attend(&mut self, window: isize) {
        if self.st.cfg.alerts.in_pill && !self.run.hands_off && self.attended.iter().all(|a| a.window != window) {
            self.attended.push(Attended { window, tell: calls::follow(window, self.link.post(Msg::Call)), hidden: false });
        }
    }
    fn call_news(&mut self, window: isize, news: calls::News) {
        self.look_at_lock();
        match news {
            // Left to its own window, which rings by itself. Nobody looks after it any longer.
            calls::News::Rings { .. } if self.quiet() || self.game || !self.st.cfg.alerts.in_pill => self.attended.retain(|a| a.window != window),
            calls::News::Rings { app, who, what, no } => {
                self.put_back();
                if self.alone() && self.pill_is_open() {
                    self.close(true);
                }
                crate::uia::announce(self, &format!("{who} {what}"));
                let button = |yes, label: &str| Button { label: label.into(), says: String::new(), link: false, yes: Some(yes) };
                let buttons = no.then(|| button(false, tr("Decline"))).into_iter().chain([button(true, tr("Accept"))]).collect();
                // Windows counts its own from the other end.
                let id = u32::MAX - (window as u32 & 0xFFFF);
                let note = notify::Note { id, app: self.st.app_name(&app), aumid: app, title: who, body: what, at: util::now(), kind: Kind::Call, buttons, ..Default::default() };
                self.st.calls.push(Caller { note, until: Instant::now() + RINGS, rings: false, window: Some(window) });
            }
            calls::News::Over | calls::News::Stuck => {
                self.later(Tick::Windows, 300);
                self.attended.retain(|a| a.window != window);
                self.st.calls.retain(|c| c.window != Some(window));
            }
        }
        self.dirty |= topic::NOTES;
    }
    /// Are calls to be seen in the pill and nowhere else?
    fn alone(&self) -> bool {
        self.st.cfg.hushes() == Some(Hush::All) && self.visible && self.failed == 0 && !self.game && !self.quiet()
    }
    /// The window of a call makes room for the pill, as long as it really is there.
    fn make_room(&mut self) {
        let out = self.alone() && !self.pill_is_open() && self.screens.iter().any(|s| s.shows(Island::Pill));
        let shown = self.st.call().and_then(|c| c.window).filter(|_| out);
        let mut other = false;
        for a in &mut self.attended {
            let hide = shown == Some(a.window);
            if hide != a.hidden && a.tell.send(calls::Cmd::Hide(hide)).is_ok() {
                a.hidden = hide;
                other = true;
            }
        }
        if other {
            // Windows does not say that a window can be seen no more, or again. The bar is not to lead there.
            self.later(Tick::Windows, 300);
        }
    }
    /// Somebody has decided about a call that has a window of its own.
    pub fn tell_call(&mut self, window: isize, what: calls::Cmd) {
        // It comes to the front, so whatever is open goes. Turning it down changes nothing.
        if !matches!(what, calls::Cmd::Answer(false)) {
            self.expect();
            self.close(false);
        }
        if let Some(a) = self.attended.iter_mut().find(|a| a.window == window) {
            let _ = a.tell.send(what);
            // It knows by itself whether the window is needed now.
            a.hidden = false;
        }
        self.st.calls.retain(|c| c.window != Some(window));
        self.dirty |= topic::NOTES;
    }
    /// Has a panel grown out of the pill? Then there is none.
    fn pill_is_open(&self) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| crate::overlay::grows_from(&self.st, &p.what) == Some(Island::Pill))
    }
    fn pointed_at(&self) -> bool {
        matches!(self.hover, Some((_, Slot::Bar(Island::Pill), _)))
    }
    /// A code is on offer, and has not been for long.
    fn new_code(&self) -> bool {
        let (now, secs) = (Instant::now(), Duration::from_secs(self.st.cfg.alerts.seconds as u64));
        self.st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE))
    }
    /// The pill has something more pressing to say, or cannot be seen. What comes meanwhile waits.
    fn held(&self) -> bool {
        !self.visible || self.st.call().is_some() || self.new_code() || self.pill_is_open()
    }
    fn wait(&mut self, n: notify::Note) {
        // One for each chat, the latest at the end.
        let old = self.waiting.iter().position(|w| same_chat(w, &n)).and_then(|i| self.waiting.remove(i));
        self.waiting.push_back(old.and_then(|o| joined(&o, &n)).unwrap_or(n));
        if self.waiting.len() > WAITING {
            self.waiting.pop_front();
        }
    }
    /// What the pill is saying makes room and is said again later.
    fn put_back(&mut self) {
        if let Some(t) = self.st.toast.take_if(|t| t.until > Instant::now() && t.to == To::Sender) {
            self.waiting.push_front(t.note);
        }
    }
    /// Those that came together are told one after the other.
    fn next_waiting(&mut self) {
        // Whoever has the list in front of them sees them there. What has no number is not in it.
        if self.visible && self.panel() == Some(&What::Home) && self.st.tab == Tab::Notes && self.st.cfg.home.notifications {
            self.waiting.retain(|n| n.id == 0);
        }
        if self.waiting.is_empty() || self.st.toast.as_ref().is_some_and(|t| t.until > Instant::now()) || self.held() {
            return;
        }
        if self.quiet() {
            return self.waiting.clear();
        }
        let Some(n) = self.waiting.pop_front() else { return };
        let time = if self.waiting.is_empty() { time(&self.st.cfg, &n) } else { BRIEFLY };
        self.st.toast = Some(Toast { note: n, since: Instant::now(), until: Instant::now() + COMES + time, to: To::Sender });
        self.dirty |= topic::NOTES;
    }
    /// How much Windows is to keep to itself: only while we hear of notifications, and calls only while they can be taken here.
    fn hush(&mut self) {
        let can = self.heard && self.alive && self.failed < GIVE_BACK && !self.run.trial && !self.run.hands_off;
        let most = !self.visible || self.game || self.quiet();
        let want = self.st.cfg.hushes().filter(|_| can).map(|h| if most { Hush::Most } else { h });
        // Not in the middle of a call: whoever has begun to ring goes on.
        let calls = want.is_some() && self.hush.is_some() && self.st.call().is_some();
        if want != self.hush && !calls {
            self.hush = want;
            banners::want(want);
        }
    }
    /// Is everybody still there who has to be, for Windows to be quiet and to be loud again?
    fn look_after(&mut self) {
        if self.run.trial {
            return;
        }
        if self.turns.1.elapsed() > Duration::from_secs(10) {
            let turns = notify::turns();
            // None yet: nobody has listened so far.
            self.alive = turns != self.turns.0 || turns == 0;
            self.turns = (turns, Instant::now());
        }
        self.look_at_lock();
        banners::look();
        // It may be on its way just now.
        self.unguarded = if crate::guard::there() { 0 } else { self.unguarded + 1 };
        if self.unguarded > 1 {
            self.unguarded = 0;
            crate::guard::start();
        }
    }
    /// Ask, instead of relying on having been told.
    fn look_at_lock(&mut self) {
        let on = power::locked();
        if on != self.locked {
            self.locked = on;
            self.seen();
        }
    }
    /// The display was switched, or the computer locked.
    fn seen(&mut self) {
        self.screen_time();
        self.visible = self.display && !self.locked;
        // Whoever comes back is told the latest, not everything.
        while self.visible && self.waiting.len() > RECENT {
            self.waiting.pop_front();
        }
        self.dirty |= topic::CLOCK;
    }
    /// Let a drop be heard, for what comes by itself. Says whether it may be. Not in a game or over a film, but for somebody who has only
    /// locked the computer.
    fn plop(&mut self) -> bool {
        let seen = !self.game && self.screens.iter().any(|s| !self.covered.contains(&s.m.id));
        if !self.st.cfg.alerts.sound || !seen || self.run.hands_off {
            return false;
        }
        // One for all when several arrive together.
        if self.plopped.is_none_or(|t| t.elapsed() > Duration::from_millis(1500)) {
            self.plopped = Some(Instant::now());
            os::plop::play();
        }
        true
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        self.put_back();
        // What we said before is old by now.
        self.waiting.retain(|n| n.app != liquidows_core::APP);
        let n = notify::Note { id: 0, app: liquidows_core::APP.into(), aumid: String::new(), title: title.into(), body: body.into(), at: util::now(), ..Default::default() };
        self.st.toast = Some(Toast { note: n, since: Instant::now(), until: Instant::now() + COMES + Duration::from_secs(self.st.cfg.alerts.seconds as u64), to: To::Sender });
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    fn tray_in_panel(&self) -> bool {
        matches!(self.panel(), Some(What::Quick(Quick::Tray) | What::Glance))
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 || self.run.hands_off {
            return;
        }
        let panel = self.tray_in_panel();
        if panel && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        // On the bar nothing waits to be closed, so a slow program may take its time.
        self.later(Tick::TrayMenu, if panel { 500 } else { 3000 });
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    /// Is the menu of a tray icon open, or about to be? The bar does not leave from under it.
    fn in_tray_menu(&self) -> bool {
        self.tray_menu.as_ref().is_some_and(|m| matches!(m.focus, MenuFocus::Waiting) || wins::menu_of(m.pid, |h| self.st.wins.iter().any(|w| w.hwnd == h)))
    }
    fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.cancel(Tick::TrayMenu);
    }

    fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }

    /// Quit the program an icon belongs to. One that was asked and stayed is ended.
    pub fn send_off(&mut self, window: isize) {
        let pid = wins::pid(util::hwnd(window));
        let now = match self.st.leaving.get(&pid) {
            Some(Leaving::Asked) => return,
            // The second click of a double click is not a second thought.
            Some(Leaving::Stayed(t)) if t.elapsed() < Duration::from_secs(1) => return,
            Some(l) => l.ends(),
            None => false,
        };
        if pid == 0 || self.run.hands_off {
            return;
        }
        self.st.leaving.insert(pid, Leaving::Asked);
        self.dirty |= topic::TRAY;
        let exe = util::process_path(pid).unwrap_or_default();
        let known = self.st.apps.iter().find(|a| !exe.is_empty() && a.target.eq_ignore_ascii_case(&exe)).map(|a| a.name.clone());
        let link = self.link.clone();
        util::thread("leave", move || {
            let name = known.unwrap_or_else(|| wins::describe(&exe));
            let how = leave::quit(pid, now);
            if how == leave::Left::Gone {
                // Its icon first, so that its row is not there for a moment as if nothing had happened.
                tray::tidy();
            }
            link.send(Msg::Left(pid, name, how));
        });
    }
    fn left(&mut self, pid: u32, name: &str, how: leave::Left) {
        self.st.leaving.remove(&pid);
        self.dirty |= topic::TRAY;
        let still = tr("{} is still open").replace("{}", name);
        match how {
            leave::Left::Gone => {
                if self.st.toast.as_ref().is_some_and(|t| t.note.id == 0 && t.note.app == liquidows_core::APP && t.note.title == still) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
            }
            leave::Left::Stays(window) => {
                self.st.leaving.insert(pid, Leaving::Stayed(Instant::now()));
                self.later(Tick::Leaving, 60_500);
                // What it asks is to be seen, unless somebody has turned to other things by now.
                if let Some(w) = window.filter(|_| self.tray_in_panel()) {
                    self.close(false);
                    wins::activate(w);
                }
                self.say(&still, tr("Press ✕ again to end it"));
            }
            leave::Left::Denied => self.say(tr("Windows did not allow it"), name),
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let b = t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                self.st.leaving.retain(|pid, _| v.iter().any(|i| tray::owner_pid(i) == *pid));
                let rows = |v: &[tray::Icon]| v.iter().filter(|i| i.available()).map(|i| (i.hwnd, i.uid)).collect::<Vec<_>>();
                let (old, new) = (rows(&self.st.tray), rows(&v));
                if old != new {
                    self.tray_moved = Some(Instant::now());
                    // The keyboard is kept by place, and that is another program now. One more at the end moves nobody.
                    if !new.starts_with(&old) && self.tray_in_panel() {
                        self.show_focus(None);
                    }
                }
                for i in v.iter().filter(|i| i.available() && i.tip.is_empty()) {
                    // One that does not say what it is goes by the name of its program.
                    if let Some(exe) = util::process_path(tray::owner_pid(i)).filter(|exe| !self.st.names.contains_key(exe)) {
                        self.st.names.insert(exe.clone(), util::file_stem(&exe));
                        jobs::describe(&self.link, exe);
                    }
                }
                self.st.tray = v;
                self.dirty |= topic::TRAY;
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note { id: 0, app, aumid: id, title, body, at: util::now(), ..Default::default() });
                }
            }
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => self.say(
                        &format!("{name}: {}", tr("limit nearly used up")),
                        &format!("{what}: {}, {}", limit(w.used), tr("resets in {}").replace("{}", &liquidows_core::i18n::span(w.resets_at - now))),
                    ),
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = liquidows_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        self.plop();
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own = own.to_string();
        match news {
            Some(News::Updated) => self.say_update(&tr("Liquidows is now {}").replace("{}", &own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Liquidows {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    pub fn look_for_update(&mut self) {
        if !self.st.update.busy() {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            crate::update::look(&self.link);
        }
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing => u.looked = Some(util::local_now()),
            Answer::Silence => {
                if asked {
                    u.stage = Stage::Failed(tr("GitHub does not answer").into());
                }
                self.later(Tick::Update, 30 * 60_000);
            }
        }
        self.dirty |= topic::UPDATE;
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Liquidows {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        if !self.plop() {
            unsafe { _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK) };
        }
        let len = liquidows_core::i18n::exact(t.total);
        self.say(if t.focus { tr("Focus is over") } else { tr("Time is up") }, &len);
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        if was.look != now.look || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        if was.general.size != now.general.size
            || was.bar.edge != now.bar.edge
            || was.bar.menu_bar() != now.bar.menu_bar()
            || was.bar.free_pill() != now.bar.free_pill()
            || was.bar.all_screens != now.bar.all_screens
        {
            let open = self.shown.panel.clone();
            self.start_over();
            // Stay in the settings while trying things out.
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        }
        let g = |c: &Config| {
            let g = &c.general;
            (g.replace_taskbar, g.win_key, g.alt_tab, g.media_keys, g.clips_key && c.feeds.clipboard, c.home.notifications, c.bar.reserve_space, (c.bar.hide, c.bar.menu_hide))
        };
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if now.reads_notifications() != self.to.notes.is_some() {
            self.to.notes = now.reads_notifications().then(|| notify::start(self.link.post(Msg::Notes)));
            self.st.notes.clear();
            self.st.notes_denied = false;
            self.heard = false;
            // A new one listens now. The old one has stopped because it was told to.
            (self.alive, self.turns) = (true, (notify::turns(), Instant::now()));
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai {
            self.after(Tick::Limits, 0);
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if (was.bar.order != now.bar.order || was.bar.disk != now.bar.disk) && now.bar.order.contains(&Island::Disk) {
            self.later(Tick::Stats, 0);
        }
        if was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify || was.bar.icon_size != now.bar.icon_size {
            self.after(Tick::Restyle, 0);
        }
        self.dirty = topic::ALL;
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.screen_time();
        self.save();
        audio::stop_listening();
        keys::stop();
        tray::stop();
        self.screens.clear();
        os::plop::ring(None);
        self.attended.clear();
        calls::put_back();
        if !self.run.trial {
            taskbar::give_back(Duration::ZERO);
            banners::give_back(Duration::from_secs(1));
            taskbar::finish(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

/// From the same program and under the same title, which is the name of whoever writes.
fn same_chat(a: &notify::Note, b: &notify::Note) -> bool {
    (&a.aumid, &a.title) == (&b.aumid, &b.title)
}
/// Two that came so close together that nobody can have read the first. The pill has one line for both, so not if they are long.
fn joined(a: &notify::Note, b: &notify::Note) -> Option<notify::Note> {
    if a.body.is_empty() || a.body == b.body {
        return Some(b.clone());
    }
    let body = format!("{}\n{}", a.body, b.body);
    // Chinese, Japanese and Korean take twice the room.
    let wide: usize = body.chars().map(|c| 1 + (c >= '\u{1100}') as usize).sum();
    (wide <= LINE).then(|| notify::Note { body, ..b.clone() })
}
/// How long it stays when nothing else waits.
fn time(cfg: &Config, n: &notify::Note) -> Duration {
    let secs = Duration::from_secs(cfg.alerts.seconds as u64);
    if n.kind == Kind::Reminder {
        secs.max(REMINDS)
    } else {
        secs
    }
}
/// Whether Liquidows should step aside for a game.
/// While already stepped aside, keep hands off as long as a native Windows shell overlay (Start
/// menu, Search, Task View) holds foreground focus so a second `Win` press closes the native menu
/// instead of opening Liquidows's bar and Start menu underneath it.
fn step_aside_game(enabled: bool, was_game: bool, covered: bool, front_is_game: bool, front_is_shell_overlay: bool) -> bool {
    enabled && (covered && front_is_game || was_game && front_is_shell_overlay)
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    App::new(run)?.main_loop();
    Ok(())
}

fn active_levels(listening: bool, playing: bool, incoming: [f32; os::audio::BANDS]) -> Option<[f32; os::audio::BANDS]> {
    (listening && playing).then_some(incoming)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_lines_of_a_chat_become_one() {
        let note = |title: &str, body: &str, id| notify::Note { id, aumid: "chat".into(), title: title.into(), body: body.into(), ..Default::default() };
        let (a, b) = (note("Ada", "Are you coming?", 1), note("Ada", "I am outside", 2));
        assert!(same_chat(&a, &b) && !same_chat(&a, &note("Jan", "Hi", 3)));
        let both = joined(&a, &b).unwrap();
        assert_eq!((both.body.as_str(), both.id), ("Are you coming?\nI am outside", 2), "a click answers the latest");
        assert_eq!(joined(&a, &note("Ada", "Are you coming?", 4)).unwrap().body, "Are you coming?");
        // There would be nothing to see of the second one.
        assert_eq!(joined(&note("Ada", "I have been standing in front of the house for a while", 5), &b), None);
        assert_eq!(joined(&note("Ada", "家の前でもうしばらく待っています", 6), &note("Ada", "早く来てください", 7)), None);
    }
    #[test]
    fn a_reminder_stays_longer() {
        let cfg = Config::default();
        let of = |kind| time(&cfg, &notify::Note { kind, ..Default::default() });
        assert!(of(Kind::Reminder) > of(Kind::Plain) && of(Kind::Plain).as_secs() == cfg.alerts.seconds as u64);
    }

    #[test]
    fn step_aside_survives_native_start_menu_until_focus_leaves() {
        // Enter game mode when a fullscreen game covers a screen.
        assert!(step_aside_game(true, false, true, true, false));
        // Native Start opens over a borderless fullscreen game (still covered) -> stay stepped aside.
        assert!(step_aside_game(true, true, true, false, true));
        // Native Start opens after an exclusive fullscreen game minimizes (not covered) -> stay stepped aside.
        assert!(step_aside_game(true, true, false, false, true));
        // Focus leaves native Start for the desktop or a regular app -> exit game mode.
        assert!(!step_aside_game(true, true, false, false, false));
        assert!(!step_aside_game(true, true, true, false, false));
        // Native Start opened outside a game (or over a non-game fullscreen video) -> never enter game mode.
        assert!(!step_aside_game(true, false, false, false, true));
        assert!(!step_aside_game(true, false, true, false, true));
        // Disabling the setting exits game mode immediately even while native Start is open.
        assert!(!step_aside_game(false, true, true, true, false));
        assert!(!step_aside_game(false, true, true, false, true));
    }
    #[test]
    fn stale_levels_after_pause_are_ignored() {
        let live = [0.7, 0.5, 0.9, 0.4, 0.6];
        assert_eq!(active_levels(true, true, live), Some(live));
        assert_eq!(active_levels(false, false, live), None);
        assert_eq!(active_levels(true, false, live), None);
        assert_eq!(active_levels(false, true, live), None);
    }
    fn bat(percent: u8, charging: bool, plugged: bool, saver: bool, minutes: Option<u32>) -> power::Battery {
        power::Battery { percent, charging, plugged, saver, minutes }
    }

    #[test]
    fn power_source_changed_tracks_ac_saver_and_presence() {
        let dc = Some(bat(80, false, false, false, Some(240)));
        let ac = Some(bat(80, false, true, false, Some(240)));
        assert!(power_source_changed(dc, ac));
        assert!(power_source_changed(ac, dc));

        let dc_saver = Some(bat(80, false, false, true, Some(240)));
        assert!(power_source_changed(dc, dc_saver));
        assert!(power_source_changed(dc_saver, dc));

        assert!(power_source_changed(None, dc));
        assert!(power_source_changed(dc, None));
    }

    #[test]
    fn power_source_changed_ignores_level_charging_or_none() {
        let base = Some(bat(80, false, false, false, Some(240)));
        assert!(!power_source_changed(base, Some(bat(79, false, false, false, Some(240)))));
        assert!(!power_source_changed(base, Some(bat(80, false, false, false, Some(230)))));
        assert!(!power_source_changed(base, Some(bat(80, true, false, false, Some(240)))));
        assert!(!power_source_changed(base, Some(bat(81, true, false, false, None))));
        assert!(!power_source_changed(None, None));
    }
}
