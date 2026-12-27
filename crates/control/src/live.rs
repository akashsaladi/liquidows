//! The thread that draws. While the panel is closed it waits and holds no picture of the screen.
use crate::gpu::{output, texture, touched, Gpu};
use crate::jelly::Jelly;
use crate::model::{Model, TILES};
use crate::{shared, source, READY, WENT};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, PostMessageW};

pub enum Do {
    Open,
    /// `true`: back into where it came from. Otherwise it only fades, because something takes its place.
    Close(bool),
    /// What the tiles show has changed.
    Lay,
    /// The program ends.
    End,
}

struct Stage {
    g: Gpu,
    chain: IDXGISwapChain1,
    comp: IDCompositionDevice,
    visual: IDCompositionVisual,
    _target: IDCompositionTarget,
    out: IDXGIOutput1,
    area: RECT,
    on: RECT,
}

impl Stage {
    fn new(h: HWND, scale: f32, panel: (i32, i32, u32, u32)) -> Result<Stage> {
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
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let chain = f.CreateSwapChainForComposition(&g.dev, &d, None)?;
            let comp: IDCompositionDevice = DCompositionCreateDevice(&g.dev.cast::<IDXGIDevice>()?)?;
            let target = comp.CreateTargetForHwnd(h, true)?;
            let visual = comp.CreateVisual()?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            comp.Commit()?;
            Ok(Stage { g, chain, comp, visual, _target: target, out, area, on })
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
            s.SetCenterX2(self.g.size.0 as f32)?;
            s.SetCenterY2(self.g.panel.1 as f32)?;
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
}

/// Runs until the other end of `rx` is gone. Returns how often the glass was drawn.
pub fn run(h: HWND, scale: f32, panel: (i32, i32, u32, u32), rx: Receiver<Do>) -> Result<u32> {
    let mut drawn = 0;
    let mut stage: Option<Stage> = None;
    loop {
        match rx.recv() {
            Err(_) | Ok(Do::End) => return Ok(drawn),
            Ok(Do::Open) => {}
            Ok(_) => continue,
        }
        // The graphics card may have gone away since the last time. Then everything on it is made again.
        for _ in 0..2 {
            if stage.is_none() {
                stage = Some(Stage::new(h, scale, panel)?);
            }
            match open(stage.as_ref().unwrap(), h, &rx, &mut drawn) {
                Ok(true) => break,
                Ok(false) => return Ok(drawn),
                Err(e) => {
                    eprintln!("{e}");
                    stage = None;
                }
            }
        }
        unsafe { PostMessageW(Some(h), WENT, WPARAM(0), LPARAM(0))? };
    }
}

/// From opening to closing. `false` when the program ends.
fn open(s: &Stage, h: HWND, rx: &Receiver<Do>, drawn: &mut u32) -> Result<bool> {
    let (mut dup, mut shown, mut last) = (None::<IDXGIOutputDuplication>, false, 0);
    let calm = !liquidows_platform::util::system_look().animations;
    let mut jelly = Jelly::new(calm, source().unwrap_or_default());
    let mut leaving = None::<Instant>;
    let (began, mut then) = (Instant::now(), Instant::now());
    s.g.lay(&shared())?;
    loop {
        let mut lay = false;
        loop {
            match rx.try_recv() {
                Ok(Do::Lay) => lay = true,
                Ok(Do::Open) if leaving.take().is_some() => jelly.turn(false),
                Ok(Do::Open) => {}
                Ok(Do::Close(true)) if shown && !calm => {
                    leaving = Some(Instant::now());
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
        // While something moves every picture counts; otherwise wait for the screen to change.
        let moving = shown && !jelly.still();
        let changed = look(s, &mut dup, &mut last, if moving { 0 } else { 40 })?;
        // Without a picture of the screen, after a while, it comes anyway.
        let first = !shown && (changed || began.elapsed() > Duration::from_millis(600));
        if first {
            then = Instant::now();
        }
        if moving {
            jelly.step(then.elapsed().as_secs_f32());
        }
        then = Instant::now();
        if first || (shown && (lay || changed || moving)) {
            s.g.shape(&jelly, &shared());
            s.show()?;
            *drawn += 1;
        }
        if first {
            shown = true;
            s.appear(true, 0.0, 0.12)?;
            unsafe { PostMessageW(Some(h), READY, WPARAM(0), LPARAM(0))? };
        }
    }
}

/// Wait a moment for the screen to change. Says whether it did behind the panel.
fn look(s: &Stage, dup: &mut Option<IDXGIOutputDuplication>, last: &mut u64, wait: u32) -> Result<bool> {
    unsafe {
        let Some(d) = &*dup else {
            // Not possible for a moment while the screen is locked or changes its size.
            match s.out.DuplicateOutput(&s.g.dev) {
                Ok(d) => *dup = Some(d),
                Err(e) if s.g.dev.GetDeviceRemovedReason().is_err() => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
            *last = 0;
            return Ok(false);
        };
        let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        match d.AcquireNextFrame(wait, &mut info, &mut res) {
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
        if let (true, Some(r)) = (*last == 0 || (info.LastPresentTime != 0 && touched(d, &info, here)), &res) {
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
