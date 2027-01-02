//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use liquidows_compose::painter::Shared;
use liquidows_core::config::{Edge, Island};
use liquidows_core::layout::{fit_apps, grow, row, Item, Placed};
use liquidows_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

/// The line of the menu bar and what lies on it.
pub const MENU: f32 = 28.0;
/// It reaches over the edges of the screen, so that only its lower edge is to be seen.
const OVER: f32 = 24.0;
/// The widest a pill gets that has nothing urgent to say. Its place is kept, or the menus beside it would jump with every song.
pub const QUIET: f32 = 200.0;
/// Between the menu bar and what hangs below it: a hair, so that the two belong together.
pub const BELOW: f32 = 2.0;

/// How much of a screen is kept free at this edge.
pub fn strip(st: &State, edge: Edge) -> f32 {
    if st.cfg.bar.menu_bar() && matches!(edge, Edge::Top | Edge::Setup) {
        MENU
    } else {
        STRIP
    }
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    if st.cfg.bar.menu_bar() {
        return menu_bar(st, sh, ctx, grown);
    }
    if st.cfg.bar.edge == Edge::Setup {
        return apart(st, sh, ctx, grown);
    }
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    // Along the bar everything is one row, whichever way that runs.
    let edge = st.cfg.bar.edge;
    let (long, deep) = if edge.upright() { (ctx.h, ctx.w) } else { (ctx.w, ctx.h) };
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { edge.along(bar::size(st, sh, *ctx, *i)) } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, long - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = edge.along(bar::size(st, sh, *ctx, Island::Apps));
    }
    // At the end of the row, the button for the desktop goes to the corner, where Windows has its own. The rest stays in the middle.
    let corner = items.pop_if(|i| i.kind == Island::ShowDesktop).map(|i| Placed { kind: i.kind, x: (long - MARGIN - i.w).floor(), w: i.w });
    let mut placed = row(&items, long, GAP);
    let corner = corner.filter(|c| {
        let room = placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
        if !room {
            items.push(Item { kind: c.kind, w: c.w });
            placed = row(&items, long, GAP);
        }
        room
    });
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, edge.along(s), hold, long, GAP, MARGIN);
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    placed.extend(corner.filter(|c| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x)));
    let line = if edge.far() { deep - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let across = |s: (f32, f32)| if edge.upright() { s.0 } else { s.1 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => across(s),
            _ if p.kind == Island::Pill => across(bar::size(st, sh, *ctx, p.kind)),
            _ => bar::H,
        };
        // Panels grow away from the edge.
        let from = if edge.far() { line + rest / 2.0 - h } else { line - rest / 2.0 };
        (p.kind, if edge.upright() { rect(from, p.x, h, p.w) } else { rect(p.x, from, p.w, h) })
    };
    placed.into_iter().map(place).collect()
}

/// The bar taken apart: a dock below, the pill in the middle above, and what is before and after it in the corners there.
fn apart(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    ctx.apps = fit_apps(st.tasks_on(ctx.monitor).len(), bar::SLOT, 10.0 + bar::SLOT, ctx.w - MARGIN * 2.0);
    let line = MARGIN + bar::PILL_H / 2.0;
    let own = bar::size(st, sh, *ctx, Island::Pill);
    let middle = |s: (f32, f32)| rect(((ctx.w - s.0) / 2.0).round(), MARGIN, s.0, s.1);
    let mut out = vec![(Island::Pill, middle(grown.filter(|g| g.0 == Island::Pill).map_or(own, |g| g.1)))];
    // Each corner has what the pill at rest leaves of its side.
    let room = middle(own).x - GAP - MARGIN;
    let c = *ctx;
    for before in [true, false] {
        let mut side: Vec<(Island, f32)> = order
            .iter()
            .enumerate()
            .filter(|(n, i)| (*n < mid) == before && !matches!(i, Island::Pill | Island::Apps))
            .map(|(_, i)| (*i, bar::size(st, sh, c, *i).0))
            .filter(|i| i.0 != Island::Tray || i.1 > 0.0)
            .collect();
        if !before {
            side.reverse();
        }
        // From the corner towards the pill. Too tight: who is closest to that goes first.
        while side.iter().map(|i| i.1 + GAP).sum::<f32>() - GAP > room {
            let Some(k) = side.iter().rposition(|i| !i.0.fixed()) else { break };
            side.remove(k);
        }
        let mut x = MARGIN;
        for (i, w) in side {
            out.push((i, rect(if before { x } else { ctx.w - x - w }, line - bar::H / 2.0, w, bar::H)));
            x += w + GAP;
        }
    }
    // An open panel covers its neighbours otherwise.
    let pill = out[0].1;
    out.retain(|(i, r)| *i == Island::Pill || r.right() + GAP <= pill.x || r.x >= pill.right() + GAP);
    let s = bar::size(st, sh, *ctx, Island::Apps);
    if order.contains(&Island::Apps) {
        out.push((Island::Apps, rect(((ctx.w - s.0) / 2.0).round(), ctx.h - MARGIN - bar::PILL_H / 2.0 - s.1 / 2.0, s.0, s.1)));
    }
    out
}
/// The menu bar: one line of glass from side to side with everything on it, in the order it has otherwise, and the dock below. What the pill
/// has to say, and what opens out of it, hangs under that line.
fn menu_bar(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    ctx.apps = fit_apps(st.tasks_on(ctx.monitor).len(), bar::SLOT, 10.0 + bar::SLOT, ctx.w - MARGIN * 2.0);
    ctx.folded = false;
    let room = (ctx.w - QUIET) / 2.0 - GAP - MARGIN;
    let wide = |ctx: Ctx, i: Island| bar::size(st, sh, ctx, i).0;
    let on_side = |ctx: Ctx, before: bool| -> Vec<(Island, f32)> {
        let own = order.iter().enumerate().filter(|(n, i)| (*n < mid) == before && !matches!(i, Island::Pill | Island::Apps)).map(|(_, i)| *i);
        let all: Vec<Island> = if before { [Island::Front].into_iter().chain(own).collect() } else { [Island::Glance].into_iter().chain(own).collect() };
        all.into_iter().map(|i| (i, wide(ctx, i))).filter(|i| i.1 > 0.0).collect()
    };
    let long = |v: &[(Island, f32)]| v.iter().map(|i| i.1).sum::<f32>();
    let (mut left, mut right) = (on_side(*ctx, true), on_side(*ctx, false));
    if long(&left) > room {
        // The menus fit into one, which is better than to lose something.
        ctx.folded = true;
        left = on_side(*ctx, true);
    }
    // From the corner towards the pill. Too tight: who is closest to that goes first. It is all at a glance too.
    for (side, near_end) in [(&mut left, true), (&mut right, false)] {
        while long(side) > room {
            let free = |i: &(Island, f32)| !i.0.fixed() && !i.0.built_in();
            let k = if near_end { side.iter().rposition(free) } else { side.iter().position(free) };
            let Some(k) = k else { break };
            side.remove(k);
        }
    }
    let y = (MENU - bar::LINE_H) / 2.0;
    let mut out = vec![(Island::Strip, rect(-OVER, -OVER, ctx.w + 2.0 * OVER, MENU + OVER))];
    let mut x = MARGIN;
    for (i, w) in left {
        out.push((i, rect(x, y, w, bar::LINE_H)));
        x += w;
    }
    let mut x = ctx.w - MARGIN - long(&right);
    for (i, w) in right {
        out.push((i, rect(x, y, w, bar::LINE_H)));
        x += w;
    }
    let free = st.cfg.bar.free_pill();
    let (s, hangs) = match grown.filter(|g| g.0 == Island::Pill) {
        Some(g) => (g.1, true),
        None => (bar::size(st, sh, *ctx, Island::Pill), st.pill().speaks()),
    };
    out.push((
        Island::Pill,
        rect(
            ((ctx.w - s.0) / 2.0).round(),
            if free {
                BELOW
            } else if hangs {
                MENU + BELOW
            } else {
                y
            },
            s.0,
            s.1,
        ),
    ));
    if order.contains(&Island::Apps) {
        let s = bar::size(st, sh, *ctx, Island::Apps);
        out.push((Island::Apps, rect(((ctx.w - s.0) / 2.0).round(), ctx.h - MARGIN - bar::PILL_H / 2.0 - s.1 / 2.0, s.0, s.1)));
    }
    out
}

/// The edge that something belongs to which comes out of there.
pub fn near(st: &State, ctx: Ctx, from: Rect) -> Edge {
    match st.cfg.bar.edge {
        Edge::Setup if from.cy() > ctx.h / 2.0 => Edge::Bottom,
        Edge::Setup => Edge::Top,
        e => e,
    }
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let edge = near(st, ctx, from);
    if edge.upright() {
        let inset = MARGIN + bar::PILL_H + gap;
        let (w, h) = (size.0.min((ctx.w - inset - MARGIN).max(1.0)), size.1.min((ctx.h - 2.0 * MARGIN).max(1.0)));
        let y = (from.cy() - h / 2.0).clamp(MARGIN, (ctx.h - h - MARGIN).max(MARGIN));
        return rect(if edge.far() { ctx.w - inset - w } else { inset }, y, w, h);
    }
    let inset = if edge != Edge::Bottom && st.cfg.bar.menu_bar() { MENU + BELOW } else { MARGIN + bar::pill_height(st) + gap };
    // A pill of its own reaches further down than the line.
    let inset = if edge != Edge::Bottom && st.cfg.bar.free_pill() { inset.max(from.bottom() + BELOW) } else { inset };
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if edge.far() { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let edge = near(st, ctx, from);
    if edge.upright() {
        let y = (from.cy() - s.1 / 2.0).clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN));
        let right = ctx.w - MARGIN - bar::PILL_H;
        let x = if edge.far() { from.x.min(right + 3.0) - gap - s.0 } else { from.right().max(MARGIN + bar::PILL_H - 3.0) + gap };
        return rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), y, s.0, s.1);
    }
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if !edge.far() && st.cfg.bar.menu_bar() {
        MENU + BELOW
    } else if edge.far() {
        from.y.min(bottom + 3.0) - gap - s.1
    } else {
        from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap
    };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    if st.cfg.bar.menu_bar() && y < MENU {
        // It hangs from the word that was clicked, like the menus of any program.
        return rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), MENU + BELOW, s.0, s.1.min((ctx.h - MENU - BELOW - MARGIN).max(1.0)));
    }
    let line = match near(st, ctx, rect(x, y, 0.0, 0.0)) {
        Edge::Bottom => (y > ctx.h - STRIP).then_some((x, ctx.h - STRIP)),
        Edge::Top | Edge::Setup => (y < STRIP).then_some((x, STRIP)),
        Edge::Left => (x < STRIP).then_some((STRIP, y)),
        Edge::Right => (x > ctx.w - STRIP).then_some((ctx.w - STRIP, y)),
    };
    if let Some((x, y)) = line {
        return above(st, ctx, rect(x, y, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// In the corner next to the bar, which takes `bar` of that side: `away` from all of them.
pub fn corner(ctx: Ctx, edge: Edge, bar: f32, away: f32, s: (f32, f32)) -> Rect {
    let mut free = rect(away, away, ctx.w - 2.0 * away, ctx.h - 2.0 * away);
    match edge {
        Edge::Bottom => drop(free.cut_bottom(bar)),
        Edge::Top | Edge::Setup => drop(free.cut_top(bar)),
        Edge::Left => drop(free.cut_left(bar)),
        Edge::Right => drop(free.cut_right(bar)),
    }
    let (w, h) = (s.0.min(free.w.max(1.0)), s.1.min(free.h.max(1.0)));
    let (x, y) = edge.corner();
    rect(free.x + (free.w - w) * x, free.y + (free.h - h) * y, w, h)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use liquidows_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = liquidows_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, folded: false, alone: false, clear: false, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = liquidows_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(liquidows_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for (edge, grown) in
                [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right].iter().flat_map(|e| [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))].map(|g| (*e, g)))
            {
                let (mut ctx, mut st) = screen(w, h);
                st.cfg.bar.edge = edge;
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{edge:?} {i:?} {r:?} on {w}x{h}");
                }
                for (a, b) in v.iter().zip(v.iter().skip(1)) {
                    let (a, b) = (a.1, b.1);
                    assert!(if edge.upright() { a.bottom() < b.y } else { a.right() < b.x }, "{edge:?} {a:?} {b:?}");
                }
            }
        }
    }
    #[test]
    fn the_setup_has_a_dock_below_and_the_pill_in_the_middle_above() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0), (800.0, 600.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 500.0)))] {
                let (mut ctx, mut st) = screen(w, h);
                st.cfg.bar.edge = Edge::Setup;
                st.cfg.bar.order = vec![Island::Memory, Island::Cpu, Island::Pill, Island::Apps, Island::Network, Island::Ai, Island::Status];
                let v = islands(&st, &sh, &mut ctx, grown);
                let of = |i: Island| v.iter().find(|p| p.0 == i).map(|p| p.1);
                let (pill, dock) = (of(Island::Pill).unwrap(), of(Island::Apps).unwrap());
                assert!((pill.cx() - w / 2.0).abs() <= 1.0 && pill.y == MARGIN, "{pill:?}");
                assert!((dock.cx() - w / 2.0).abs() <= 1.0 && dock.y > h - STRIP, "{dock:?}");
                if grown.is_none() {
                    assert_eq!(of(Island::Status).unwrap().right(), w - MARGIN);
                    assert!(of(Island::Memory).is_none_or(|r| r.x == MARGIN));
                }
                if w >= 1900.0 {
                    assert_eq!(v.len(), 7, "there is room for all of them");
                }
                for (n, (i, a)) in v.iter().enumerate() {
                    assert!(a.x >= 0.0 && a.right() <= w && a.y >= 0.0 && a.bottom() <= h, "{i:?} {a:?} on {w}x{h}");
                    for (j, b) in &v[n + 1..] {
                        assert!(a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y, "{i:?} and {j:?} on {w}x{h}");
                    }
                }
                // Whatever comes out of the dock is above it, everything else below the row at the top.
                let start = popover(&st, ctx, dock, (640.0, 400.0));
                assert!(start.bottom() + 10.0 <= dock.y && start.y >= MARGIN);
                assert!(above(&st, ctx, pill, (200.0, 100.0), 10.0).y > MARGIN + bar::PILL_H);
            }
        }
    }
    #[test]
    fn the_menu_bar_has_everything_in_one_line() {
        let sh = shared();
        for (w, h) in [(2560.0, 1440.0), (1920.0, 1080.0), (1536.0, 864.0), (1366.0, 768.0), (1080.0, 1920.0), (800.0, 600.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 500.0)))] {
                let (mut ctx, mut st) = screen(w, h);
                st.cfg.bar.edge = Edge::Setup;
                st.cfg.bar.menu = true;
                st.cfg.bar.pill_apart = false;
                st.cfg.bar.order = vec![Island::Disk, Island::Memory, Island::Cpu, Island::Pill, Island::Apps, Island::Status, Island::Ai, Island::ShowDesktop];
                let v = islands(&st, &sh, &mut ctx, grown);
                let of = |i: Island| v.iter().find(|p| p.0 == i).map(|p| p.1);
                let (strip, pill) = (of(Island::Strip).unwrap(), of(Island::Pill).unwrap());
                assert!(v[0].0 == Island::Strip && strip.x < 0.0 && strip.right() > w && strip.bottom() == MENU, "it lies under all others");
                assert!((pill.cx() - w / 2.0).abs() <= 1.0);
                assert_eq!(pill.y > MENU, grown.is_some(), "what opens hangs below");
                assert_eq!(of(Island::Front).unwrap().x, MARGIN);
                assert_eq!(of(Island::ShowDesktop).or(of(Island::Status)).unwrap().right(), w - MARGIN);
                let places: Vec<_> = v.iter().filter(|p| !matches!(p.0, Island::Strip | Island::Apps | Island::Pill)).collect();
                for p in &places {
                    assert!(p.1.x >= 0.0 && p.1.right() <= w && p.1.y >= 0.0 && p.1.bottom() <= MENU, "{p:?} on {w}x{h}");
                }
                for (a, b) in places.iter().zip(places.iter().skip(1)) {
                    assert!(a.1.right() <= b.1.x, "{a:?} {b:?} on {w}x{h}");
                }
                if w >= 1000.0 {
                    let quiet = ((w - QUIET) / 2.0, (w + QUIET) / 2.0);
                    assert!(places.iter().all(|p| p.1.right() <= quiet.0 || p.1.x >= quiet.1), "the pill has its place on {w}x{h}");
                }
                if w >= 1500.0 {
                    let order: Vec<_> = places.iter().map(|p| p.0).collect();
                    use Island::*;
                    assert_eq!(order, [Front, Disk, Memory, Cpu, Glance, Status, Ai, ShowDesktop], "the order is the one in the settings");
                }
                // A menu hangs from its word, and everything else is below the line too.
                assert_eq!((at(&st, ctx, 60.0, 20.0, (200.0, 300.0)).x, at(&st, ctx, 60.0, 20.0, (200.0, 300.0)).y), (60.0, MENU + BELOW));
                assert!(at(&st, ctx, w - 5.0, 20.0, (200.0, 300.0)).right() <= w - MARGIN);
                assert!(above(&st, ctx, of(Island::Front).unwrap(), (200.0, 100.0), 10.0).y > MENU);
                assert!(popover(&st, ctx, of(Island::Apps).unwrap(), (640.0, 400.0)).bottom() < of(Island::Apps).unwrap().y);
            }
        }
    }
    #[test]
    fn a_pill_of_its_own_is_at_the_edge() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.0, 864.0);
        (st.cfg.bar.edge, st.cfg.bar.menu) = (Edge::Setup, true);
        for grown in [None, Some((Island::Pill, (456.0, 500.0)))] {
            let v = islands(&st, &sh, &mut ctx, grown);
            let pill = v.iter().find(|i| i.0 == Island::Pill).unwrap().1;
            assert_eq!(pill.y, BELOW);
            assert!((pill.cx() - 768.0).abs() <= 1.0 && pill.h >= bar::PILL_H);
            // The line is there all the same, and keeps the middle free.
            assert!(v.iter().filter(|i| !matches!(i.0, Island::Strip | Island::Apps | Island::Pill)).all(|i| i.1.right() <= 668.0 || i.1.x >= 868.0));
        }
    }
    #[test]
    fn what_is_urgent_does_not_move_the_menus() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.0, 864.0);
        (st.cfg.bar.edge, st.cfg.bar.menu) = (Edge::Setup, true);
        st.cfg.bar.pill_apart = false;
        let rest = islands(&st, &sh, &mut ctx, None);
        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(60));
        let loud = islands(&st, &sh, &mut ctx, None);
        for (a, b) in rest.iter().zip(&loud) {
            assert_eq!(a.0, b.0);
            assert!(a.0 == Island::Pill || a.1 == b.1, "{a:?} {b:?}");
        }
        assert!(loud.iter().any(|i| i.0 == Island::Pill && i.1.y > MENU));
    }
    #[test]
    fn the_corner_holds_any_panel() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (320.0, 480.0)] {
            let (ctx, _) = screen(w, h);
            for bar in [0.0, 60.0] {
                for size in [(384.0, 440.0), (384.0, 900.0)] {
                    for edge in Edge::ALL {
                        let r = corner(ctx, *edge, bar, 12.0, size);
                        assert!(r.x >= 11.9 && r.y >= 11.9 && r.right() <= w - 11.9 && r.bottom() <= h - 11.9, "{edge:?} {r:?} on {w}x{h}");
                        match edge {
                            Edge::Bottom => assert_eq!((r.right(), r.bottom()), (w - 12.0, h - bar - 12.0)),
                            Edge::Top | Edge::Setup => assert_eq!((r.right(), r.y), (w - 12.0, bar + 12.0)),
                            Edge::Left => assert_eq!((r.x, r.bottom()), (bar + 12.0, h - 12.0)),
                            Edge::Right => assert_eq!((r.right(), r.bottom()), (w - bar - 12.0, h - 12.0)),
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_every_edge() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top | Edge::Setup => assert!(r.y >= island.bottom() + 10.0),
                                Edge::Left => assert!(r.x >= island.right() + 10.0),
                                Edge::Right => assert!(r.right() + 10.0 <= island.x),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Anywhere else, and without room to stand apart, it is one of the row.
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
        st.cfg.bar.order.rotate_left(1);
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
