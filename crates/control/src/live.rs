//! The thread that draws. While the panel is closed it waits and holds no picture of the screen.
use crate::gpu::{output, texture, touched, Gpu};
use crate::jelly::Jelly;
use crate::model::{Model, TILES};
use crate::{shared, source, WENT};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, PostMessageW};

pub enum Do {
    /// Somebody may be about to open it.
    Warm,
    /// Somebody is opening it.
    Peek,
    Open,
    /// `true`: back into where it came from. Otherwise it only fades, because something takes its place.
    Close(bool),
    /// What the tiles show has changed.
    Lay,
    /// The program ends.
    End,
}

/// Words and picture are in place already.
struct Ahead {
    at: Instant,
    /// What the picture adds up to.
    sum: u64,
}
struct Stage {
    g: Gpu,
    chain: IDXGISwapChain2,
    /// Says when the last picture has been taken and it is time for the next.
    ready: HANDLE,
    /// Seconds from one picture of the screen to the next.
    beat: f32,
    /// The corner of the panel that is in a corner of the screen: on the left, at the bottom.
    corner: (bool, bool),
    comp: IDCompositionDevice,
    visual: IDCompositionVisual,
    _target: IDCompositionTarget,
    out: IDXGIOutput1,
    /// The screen stands on its side.
    turned: bool,
    area: RECT,
    on: RECT,
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.ready) };
    }
}

/// How long this screen shows a picture.
pub(crate) fn beat(out: &IDXGIOutput1) -> f32 {
    let mut mode = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    let own = unsafe { out.GetDesc().is_ok_and(|d| EnumDisplaySettingsW(PCWSTR(d.DeviceName.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode).as_bool()) };
    // 0 and 1 stand for whatever the hardware does.
    if own && mode.dmDisplayFrequency > 1 {
        return 1.0 / mode.dmDisplayFrequency as f32;
    }
    let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let ok = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut t).is_ok() };
    // Read as copies, because the parts of this are packed.
    let (n, d) = ({ t.rateRefresh.uiNumerator } as f32, { t.rateRefresh.uiDenominator } as f32);
    let rate = if ok && d > 0.0 { n / d } else { 0.0 };
    1.0 / if (20.0..1000.0).contains(&rate) { rate } else { 60.0 }
}

impl Stage {
    fn new(h: HWND, scale: f32, panel: (i32, i32, u32, u32), corner: (bool, bool)) -> Result<Stage> {
        unsafe {
            let mut on = RECT::default();
            GetWindowRect(h, &mut on)?;
            let size = ((on.right - on.left) as u32, (on.bottom - on.top) as u32);
            let (adapter, out, area) = output(h)?;
            let g = Gpu::new(Some(&adapter), size, panel, scale)?;
            let f: IDXGIFactory2 = adapter.GetParent()?;
            let d = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 3,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
                ..Default::default()
            };
            let chain: IDXGISwapChain2 = f.CreateSwapChainForComposition(&g.dev, &d, None)?.cast()?;
            chain.SetMaximumFrameLatency(1)?;
            let ready = chain.GetFrameLatencyWaitableObject();
            let _ = g.dev.cast::<IDXGIDevice>()?.SetGPUThreadPriority(5);
            let comp: IDCompositionDevice = DCompositionCreateDevice(&g.dev.cast::<IDXGIDevice>()?)?;
            let target = comp.CreateTargetForHwnd(h, true)?;
            let visual = comp.CreateVisual()?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            comp.Commit()?;
            let turned = !matches!(out.GetDesc()?.Rotation, DXGI_MODE_ROTATION_IDENTITY | DXGI_MODE_ROTATION_UNSPECIFIED);
            Ok(Stage { g, turned, chain, ready, beat: beat(&out), corner, comp, visual, _target: target, out, area, on })
        }
    }

    /// Become visible, or the other way round, and `shrink` a little meanwhile: quick at first, with a soft landing.
    fn appear(&self, open: bool, shrink: f32, time: f32) -> Result<()> {
        unsafe {
            let go = |from: f32, to: f32| -> Result<IDCompositionAnimation> {
                let (x, d, t) = (self.comp.CreateAnimation()?, to - from, time);
                x.AddCubic(0.0, from, 3.0 * d / t, -3.0 * d / (t * t), d / (t * t * t))?;
                x.End(t as f64, to)?;
                Ok(x)
            };
            let (size, seen) = if open { (go(1.0, 1.0)?, go(0.0, 1.0)?) } else { (go(1.0, 1.0 - shrink)?, go(1.0, 0.0)?) };
            let s = self.comp.CreateScaleTransform()?;
            s.SetCenterX2((self.g.panel.0 + if self.corner.0 { 0 } else { self.g.panel.2 as i32 }) as f32)?;
            s.SetCenterY2((self.g.panel.1 + if self.corner.1 { self.g.panel.3 as i32 } else { 0 }) as f32)?;
            s.SetScaleX(&size)?;
            s.SetScaleY(&size)?;
            let e = self.comp.CreateEffectGroup()?;
            e.SetOpacity(&seen)?;
            self.visual.SetTransform(&s)?;
            self.visual.SetEffect(&e)?;
            self.comp.Commit()
        }
    }

    fn show(&self) -> Result<()> {
        unsafe {
            let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            self.g.draw(&back)?;
            self.chain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }
    fn peek(&self) -> Result<Ahead> {
        let at = Instant::now();
        self.g.lay(&shared())?;
        self.g.fetch(self.on)?;
        Ok(Ahead { at, sum: self.g.sum()? })
    }
    /// Paint and draw everything once where nobody sees it. The first time fonts are loaded and the driver finishes the shader.
    fn rehearse(&self) -> Result<()> {
        let m = shared();
        self.g.lay(&m)?;
        self.g.shape(&Jelly::new(true, source().unwrap_or_default()), &m);
        drop(m);
        unsafe {
            self.g.draw(&self.chain.GetBuffer(0)?)?;
            self.g.ctx.Flush();
        }
        Ok(())
    }
}

/// When each picture of a movement was handed over, in milliseconds since the one before, and how long making it took. For `examples/pace.rs`.
pub static PACE: std::sync::Mutex<Vec<(f32, f32)>> = std::sync::Mutex::new(Vec::new());

/// Pictures that come late are seen, so neither saving power nor other work comes first on this thread.
pub(crate) fn hurry(on: bool) {
    unsafe {
        let control = if on { THREAD_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
        let p = THREAD_POWER_THROTTLING_STATE { Version: THREAD_POWER_THROTTLING_CURRENT_VERSION, ControlMask: control, StateMask: 0 };
        let _ = SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &p as *const _ as _, size_of_val(&p) as u32);
        let _ = SetThreadPriority(GetCurrentThread(), if on { THREAD_PRIORITY_HIGHEST } else { THREAD_PRIORITY_NORMAL });
    }
}

/// Runs until the other end of `rx` is gone. Returns how often the glass was drawn.
pub fn run(h: HWND, scale: f32, panel: (i32, i32, u32, u32), corner: (bool, bool), rx: Receiver<Do>) -> Result<u32> {
    hurry(true);
    let mut drawn = 0;
    let mut stage: Option<Stage> = None;
    let mut ahead = None::<Ahead>;
    loop {
        match rx.recv() {
            Err(_) | Ok(Do::End) => return Ok(drawn),
            Ok(Do::Open) => {}
            Ok(Do::Warm) => {
                if stage.is_none() {
                    stage = Stage::new(h, scale, panel, corner).and_then(|s| s.rehearse().map(|()| s)).ok();
                }
                continue;
            }
            Ok(Do::Peek) => {
                ahead = stage.as_ref().and_then(|s| s.peek().ok());
                continue;
            }
            Ok(_) => {
                // The words are not right any more.
                ahead = None;
                continue;
            }
        }
        let mut ahead = ahead.take().filter(|a| a.at.elapsed() < Duration::from_millis(700));
        // The graphics card may have gone away since the last time. Then everything on it is made again.
        for again in [true, false] {
            if stage.is_none() {
                stage = Some(Stage::new(h, scale, panel, corner)?);
            }
            match open(stage.as_ref().unwrap(), ahead.take(), &rx, &mut drawn) {
                Ok(true) => break,
                Ok(false) => return Ok(drawn),
                Err(e) => {
                    eprintln!("{e}");
                    stage = None;
                    if !crate::shown() {
                        break;
                    }
                    if !again {
                        // Then the window goes too, and does not stay there unseen.
                        return Err(e);
                    }
                }
            }
        }
        unsafe { PostMessageW(Some(h), WENT, WPARAM(0), LPARAM(0))? };
    }
}

/// From opening to closing. `false` when the program ends.
fn open(s: &Stage, mut ahead: Option<Ahead>, rx: &Receiver<Do>, drawn: &mut u32) -> Result<bool> {
    let (mut dup, mut shown, mut last) = (None::<IDXGIOutputDuplication>, false, ahead.as_ref().map_or(0, |a| a.sum));
    let calm = !liquidows_platform::util::system_look().animations;
    let mut jelly = Jelly::new(calm, source().unwrap_or_default());
    let mut leaving = None::<Instant>;
    let began = Instant::now();
    // When the last picture of the movement was begun. Nothing while it rests.
    let mut then = None::<Instant>;
    // Words that have changed on the way are painted on arrival.
    let mut later = false;
    if ahead.is_none() {
        s.g.lay(&shared())?;
    }
    let pace = || PACE.lock().unwrap_or_else(|e| e.into_inner());
    pace().clear();
    let mut last_shown = Instant::now();
    loop {
        let mut lay = false;
        loop {
            match rx.try_recv() {
                Ok(Do::Lay) => lay = true,
                Ok(Do::Warm | Do::Peek) => {}
                Ok(Do::Open) if leaving.take().is_some() => jelly.turn(false),
                Ok(Do::Open) => {}
                Ok(Do::Close(true)) if shown && !calm => {
                    leaving = Some(Instant::now());
                    dup = None;
                    jelly.turn(true);
                }
                Ok(Do::Close(_)) => {
                    s.appear(false, 0.06, 0.16)?;
                    std::thread::sleep(Duration::from_millis(175));
                    return Ok(true);
                }
                Err(TryRecvError::Empty) => break,
                Ok(Do::End) | Err(TryRecvError::Disconnected) => return Ok(false),
            }
        }
        if shown && jelly.arriving() && (leaving.is_some() || shared().pressed.is_none()) {
            later |= std::mem::take(&mut lay);
        } else {
            lay |= std::mem::take(&mut later);
        }
        if lay {
            let m = shared();
            if leaving.is_none() {
                let held = m.pressed.and_then(|t| TILES.iter().position(|x| x.0 == t));
                jelly.touch(held, m.finger);
            }
            s.g.lay(&m)?;
        }
        // The block it has become again is there underneath, so this one can go.
        if leaving.is_some_and(|t| jelly.gone() || t.elapsed() > Duration::from_millis(600)) {
            s.appear(false, 0.0, 0.09)?;
            std::thread::sleep(Duration::from_millis(100));
            return Ok(true);
        }
        // While something moves the glass keeps the picture it has: reading the screen again would hold up the next one.
        let moving = shown && !jelly.still();
        let changed = ahead.take().is_some() || !moving && look(s, &mut dup, &mut last, !shown)?;
        // Without a picture of the screen, after a while, it comes anyway.
        let first = !shown && (changed || began.elapsed() > Duration::from_millis(600));
        if first || (shown && (lay || changed || moving)) {
            unsafe { WaitForSingleObjectEx(s.ready, 100, false) };
            // Its window may still be on the way.
            let asked = Instant::now();
            while first && !crate::up() && asked.elapsed() < Duration::from_millis(200) {
                std::thread::sleep(Duration::from_millis(1));
            }
            let work = Instant::now();
            if moving {
                // Pictures are shown at a steady beat, so the drops move by whole beats, whenever this thread gets its turn.
                let beats = then.map_or(1.0, |t| (t.elapsed().as_secs_f32() / s.beat).round().clamp(1.0, 4.0));
                jelly.step(beats * s.beat);
            }
            then = moving.then(Instant::now);
            s.g.shape(&jelly, &shared());
            s.show()?;
            if moving && pace().len() < 600 {
                pace().push((last_shown.elapsed().as_secs_f32() * 1e3, work.elapsed().as_secs_f32() * 1e3));
            }
            last_shown = Instant::now();
            *drawn += 1;
        }
        if first {
            shown = true;
            s.appear(true, 0.0, 0.08)?;
        }
    }
}

/// Wait a moment for the screen to change. Says whether it did behind the panel.
fn look(s: &Stage, dup: &mut Option<IDXGIOutputDuplication>, last: &mut u64, first: bool) -> Result<bool> {
    let fetch = |last: &mut u64| -> Result<bool> {
        s.g.fetch(s.on)?;
        let sum = s.g.sum()?;
        Ok(std::mem::replace(last, sum) != sum)
    };
    if first {
        // Copied, because Windows hands over a picture only when something changes, and on a screen that rests nothing does.
        // While the screen is locked there is none.
        return Ok(fetch(last).unwrap_or_else(|_| {
            std::thread::sleep(Duration::from_millis(30));
            false
        }));
    }
    if s.turned {
        // Such a screen would be handed over lying down.
        std::thread::sleep(Duration::from_millis(250));
        return fetch(last);
    }
    unsafe {
        let Some(d) = &*dup else {
            // Not possible for a moment while the screen is locked or changes its size.
            match s.out.DuplicateOutput(&s.g.dev) {
                Ok(d) => {
                    *dup = Some(d);
                    // What has changed since the last time will not be reported.
                    return fetch(last);
                }
                Err(e) if s.g.dev.GetDeviceRemovedReason().is_err() => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
            return Ok(false);
        };
        let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        match d.AcquireNextFrame(40, &mut info, &mut res) {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            Err(_) => {
                *dup = None;
                return Ok(false);
            }
        }
        let (on, area) = (s.on, s.area);
        // Only under the panel: what else moves near the bar is no reason to draw.
        let (x, y, w, h) = s.g.panel;
        let (left, top) = (on.left - area.left + x, on.top - area.top + y);
        let here = RECT { left, top, right: left + w as i32, bottom: top + h as i32 };
        let mut changed = false;
        // What comes first after the start is empty: nothing has been shown yet, and glass over that would be black.
        let real = info.LastPresentTime != 0;
        if let (true, Some(r)) = (real && touched(d, &info, here), &res) {
            s.g.take(&r.cast()?, on, area);
            let sum = s.g.sum()?;
            changed = sum != *last;
            *last = sum;
        }
        drop(res);
        d.ReleaseFrame()?;
        Ok(changed)
    }
}

/// The control centre over a picture, as a picture. The one behind has its width and height in front of its pixels.
pub fn shot(over: &str, file: &str, scale: f32, m: &Model, j: &Jelly) -> Result<()> {
    let bg = std::fs::read(over).map_err(|_| E_FAIL)?;
    let num = |i: usize| bg.get(i..i + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
    let size = (num(0), num(4));
    let (w, h) = (size.0 as usize, size.1 as usize);
    let bg = bg.get(8..8 + w * h * 4).ok_or(E_FAIL)?;
    let g = Gpu::new(None, size, (0, 0, size.0, size.1), scale)?;
    g.lay(m)?;
    g.shape(j, m);
    let mut px = bg.to_vec();
    unsafe {
        g.ctx.UpdateSubresource(&g.behind, 0, None, bg.as_ptr().cast(), w as u32 * 4, 0);
        let to = texture(&g.dev, size, 1, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0, 0)?;
        g.draw(&to)?;
        let read = texture(&g.dev, size, 1, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, 0)?;
        g.ctx.CopyResource(&read, &to);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        g.ctx.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        for y in 0..h {
            let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w * 4);
            for (o, p) in px[y * w * 4..][..w * 4].as_chunks_mut::<4>().0.iter_mut().zip(row.as_chunks::<4>().0) {
                for k in 0..3 {
                    o[k] = (p[k] as u32 + o[k] as u32 * (255 - p[3] as u32) / 255).min(255) as u8;
                }
            }
        }
        g.ctx.Unmap(&read, 0);
    }
    let mut out = b"BM".to_vec();
    out.extend((54 + px.len() as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(54u32.to_le_bytes());
    out.extend(40u32.to_le_bytes());
    out.extend((w as i32).to_le_bytes());
    out.extend((-(h as i32)).to_le_bytes());
    out.extend([1, 0, 32, 0]);
    out.extend([0; 24]);
    out.extend(px);
    std::fs::write(file, out).map_err(|_| E_FAIL.into())
}
