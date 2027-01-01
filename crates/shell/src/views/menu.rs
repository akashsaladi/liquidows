//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use liquidows_compose::painter::Shared;
use liquidows_core::commands::{chord, Command, Kind};
use liquidows_core::i18n::tr;
use liquidows_core::rect;
use liquidows_core::removal::{self, Remove};
use liquidows_core::stash::StashKind;
use liquidows_platform::wins;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
    /// The keys that do the same.
    keys: String,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// Leaves the place of the icon empty.
const NONE: char = '\0';

/// How many windows of a program its menu lists.
const WINDOWS: usize = 9;
/// Between the words and the keys.
const KEYS: f32 = 26.0;

pub fn title(t: Title) -> &'static str {
    match t {
        Title::File => tr("File"),
        Title::Edit => tr("Edit"),
        Title::View => tr("View"),
        Title::Window => tr("Window"),
        Title::All => tr("Menus"),
    }
}

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false, keys: String::new() });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true, keys: String::new() });
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(liquidows_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false, keys: String::new() };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Bar => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Liquidows"), Act::Open(What::Update)), None];
            }
            v.extend([
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Mark => vec![
            i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
            i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
            i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
            None,
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
            None,
            // Whoever does not like it finds the way back right here.
            i(g::BACK, tr("Back to the old bar"), Act::Set(std::rc::Rc::new(|c| c.bar.menu = false))),
            i(g::CLOSE, tr("Quit Liquidows"), Act::Quit),
        ],
        Menu::Title(Title::All) => {
            let mut v = vec![];
            for t in Title::EACH {
                let part = items(st, monitor, &Menu::Title(t));
                if !v.is_empty() && !part.is_empty() {
                    v.push(None);
                }
                v.extend(part);
            }
            v
        }
        Menu::Title(t) => {
            let Some(w) = st.front() else { return vec![] };
            let (h, kind) = (w.hwnd, Kind::of(&wins::class_of(w.hwnd)));
            // Windows does not let others press keys in a program that runs as administrator.
            let deaf = wins::elevated(w.pid) && !wins::elevated(std::process::id());
            let by_keys = |glyph, label: &str, c: Command| {
                let k = chord(c, kind).filter(|_| !deaf)?;
                Some(Some(Item { glyph, label: label.into(), act: Act::Command(h, c), bad: false, keys: k.name() }))
            };
            let groups: Vec<Vec<Option<Option<Item>>>> = match t {
                Title::File => vec![
                    vec![by_keys(g::ADD, tr("New"), Command::New), by_keys(g::FOLDER, tr("Open…"), Command::Open)],
                    vec![by_keys(g::SAVE, tr("Save"), Command::Save), by_keys(g::PRINT, tr("Print…"), Command::Print)],
                    vec![Some(i(g::CLOSE, tr("Close window"), Act::CloseWindow(h)))],
                ],
                Title::Edit => vec![
                    vec![by_keys(g::UNDO, tr("Undo"), Command::Undo), by_keys(g::REDO, tr("Redo"), Command::Redo)],
                    vec![by_keys(g::CUT, tr("Cut"), Command::Cut), by_keys(g::COPY, tr("Copy"), Command::Copy), by_keys(g::PASTE, tr("Paste"), Command::Paste)],
                    vec![by_keys(g::ALL, tr("Select all"), Command::SelectAll), by_keys(g::SEARCH, tr("Find…"), Command::Find)],
                ],
                Title::View => vec![
                    vec![by_keys(g::LARGER, tr("Zoom in"), Command::ZoomIn), by_keys(g::SMALLER, tr("Zoom out"), Command::ZoomOut), by_keys(NONE, tr("Actual size"), Command::ActualSize)],
                    vec![by_keys(g::FULL, tr("Full screen"), Command::FullScreen)],
                ],
                _ => {
                    let own = st.owner.get(&h);
                    let others = st.wins.iter().filter(|x| st.owner.get(&x.hwnd) == own && own.is_some()).take(WINDOWS);
                    vec![
                        vec![Some(i(g::MINIMIZE, tr("Minimize"), Act::Minimize(h))), Some(i(g::MAXIMIZE, tr("Maximize"), Act::Maximize(h)))],
                        others.map(|x| Some(i(if x.hwnd == h { g::CHECK } else { NONE }, if x.title.is_empty() { tr("Window") } else { &x.title }, Act::Window(x.hwnd)))).collect(),
                        vec![Some(i(g::SCREEN, tr("Show desktop"), Act::ShowDesktop))],
                    ]
                }
            };
            let mut v = vec![];
            for g in groups {
                let some: Vec<_> = g.into_iter().flatten().collect();
                if !v.is_empty() && !some.is_empty() {
                    v.push(None);
                }
                v.extend(some);
            }
            if v.is_empty() {
                let why = tr("It runs as administrator and takes no commands from here");
                v.push(Some(Item { glyph: QUESTION, label: why.into(), act: Act::None, bad: false, keys: String::new() }));
            }
            v
        }
        Menu::Language => {
            let now = st.cfg.general.language.as_str();
            let line = |code: &str, label: &str| {
                let chosen = code.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut liquidows_core::config::Config| c.general.language = chosen.clone()));
                i(if now == code { g::CHECK } else { NONE }, label, act)
            };
            let mut v = vec![line(liquidows_core::i18n::AUTO, tr("Auto"))];
            v.extend(liquidows_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let keys = |i: &Item| if i.keys.is_empty() { 0.0 } else { sh.measure(&i.keys, 12.0, 400, None).0 + KEYS };
    let w = v.iter().flatten().map(|i| keys(i) + sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, ui.ctx.monitor, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if i.glyph != NONE {
            ui.p.icon(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        if !i.keys.is_empty() {
            let w = ui.p.measure(&i.keys, 12.0, 400) + 2.0;
            ui.right(&i.keys, q.cut_right(w), 12.0, 400, c.faint);
        }
        ui.text(&i.label, q, 13.0, 400, col);
    }
}
