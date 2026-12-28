//! The same glass for everything else: each pane gets a picture of what is to be seen through it, at rest and at its place on
//! the screen. The compositor shows it inside the pane and moves both, so nothing here has to keep up with a movement.
//!
//! One thread per screen looks at that screen, without our own windows, and draws again what something has changed under.
use crate::gpu::{output, texture};
use crate::model::UNIT;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;

/// A piece of glass on a screen, in pixels from its corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub id: u64,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub radius: f32,
}
/// Hears which pane has a new picture: a swap chain, as a raw pointer whose reference goes along.
pub type Ready = Arc<dyn Fn(u64, usize) + Send + Sync>;

/// While panes set out for other places, reading the screen would hold them up.
const MOVING: Duration = Duration::from_millis(450);
/// No more often than this does what is behind the glass change. More would not be seen, only paid for.
const PACE: Duration = Duration::from_millis(33);
/// With nothing to show for so long everything on the graphics card is given back. Making it anew takes a second, and a bar that
/// hides comes back many times in that.
const LINGER: Duration = Duration::from_secs(180);

pub struct Panes(Sender<Vec<Pane>>);
impl Panes {
    /// For the screen that `window` is on, `scale` pixels to a point.
    pub fn new(window: isize, scale: f32, ready: Ready) -> Panes {
        let (tx, rx) = channel();
        liquidows_platform::util::thread("panes", move || watch(HWND(window as _), scale * UNIT, &rx, &ready));
        Panes(tx)
    }
    /// All there are now. What is not among them is forgotten.
    pub fn set(&self, all: Vec<Pane>) {
        let _ = self.0.send(all);
    }
}

fn watch(on: HWND, scale: f32, rx: &Receiver<Vec<Pane>>, ready: &Ready) {
    let mut panes: Vec<Pane> = vec![];
    let mut eye: Option<Eye> = None;
    let mut failed = 0;
    loop {
        // Nothing is on show: nothing runs.
        if panes.is_empty() {
            if let Some(e) = &mut eye {
                e.close();
            }
            match rx.recv_timeout(if eye.is_some() { LINGER } else { Duration::from_secs(1 << 30) }) {
                Ok(p) => panes = p,
                Err(RecvTimeoutError::Timeout) => {
                    eye = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        loop {
            match rx.try_recv() {
                Ok(p) => panes = p,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        if panes.is_empty() {
            continue;
        }
        let r = match &mut eye {
            Some(e) => e.turn(&panes, ready),
            None => Eye::new(on, scale).map(|e| eye = Some(e)),
        };
        match r {
            Ok(()) => failed = 0,
            Err(e) => {
                // The card went away, or the screen did. Later it may work again.
                eprintln!("glass: {e}");
                eye = None;
                failed += 1;
                std::thread::sleep(Duration::from_millis(200 * failed.min(50)));
            }
        }
    }
}

struct Shown {
    pane: Pane,
    chain: IDXGISwapChain1,
}
struct Eye {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    behind: ID3D11Texture2D,
    seen: ID3D11ShaderResourceView,
    /// A smaller copy where the processor can read it.
    small: ID3D11Texture2D,
    vals: ID3D11Buffer,
    make: IDXGIFactory2,
    out: IDXGIOutput1,
    size: (u32, u32),
    corner: (i32, i32),
    turned: bool,
    scale: f32,
    dup: Option<IDXGIOutputDuplication>,
    /// There is a picture of the screen.
    open: bool,
    shown: HashMap<u64, Shown>,
    moved: Instant,
    looked: Instant,
    /// When the screen was asked for, as long as it has not answered.
    asked: Option<Instant>,
    /// What the screen looked like under each pane.
    sums: HashMap<u64, u64>,
}
/// The smaller copy that is compared: an eighth of the width and height.
const LEVEL: u32 = 3;

impl Drop for Eye {
    fn drop(&mut self) {
        self.shown.clear();
        unsafe {
            self.ctx.ClearState();
            self.ctx.Flush();
            if let Ok(d) = self.dev.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
}

impl Eye {
    fn new(on: HWND, scale: f32) -> Result<Eye> {
        unsafe {
            let (adapter, out, area) = output(on)?;
            let size = ((area.right - area.left) as u32, (area.bottom - area.top) as u32);
            let (mut dev, mut ctx) = (None, None);
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), flags, Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.unwrap(), ctx.unwrap());
            let bind = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
            let behind = texture(&dev, size, LEVEL + 2, D3D11_USAGE_DEFAULT, bind, 0, D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32)?;
            let small = texture(&dev, ((size.0 >> LEVEL).max(1), (size.1 >> LEVEL).max(1)), 1, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, 0)?;
            let (mut seen, mut vs, mut ps, mut smp, mut vals, mut raster) = (None, None, None, None, None, None);
            dev.CreateShaderResourceView(&behind, None, Some(&mut seen))?;
            dev.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs.cso")), None, Some(&mut vs))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/pane.cso")), None, Some(&mut ps))?;
            let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
            dev.CreateSamplerState(
                &D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: clamp, AddressV: clamp, AddressW: clamp, MaxLOD: f32::MAX, ..Default::default() },
                Some(&mut smp),
            )?;
            // As large as the control centre's, which shares the shader file.
            let b = D3D11_BUFFER_DESC { ByteWidth: 48 + 48 * 16, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            dev.CreateBuffer(&b, None, Some(&mut vals))?;
            dev.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), ..Default::default() }, Some(&mut raster))?;
            let vals: ID3D11Buffer = vals.unwrap();
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(vs.as_ref(), None);
            ctx.PSSetShader(ps.as_ref(), None);
            ctx.PSSetSamplers(0, Some(&[smp]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(vals.clone())]));
            ctx.RSSetState(raster.as_ref());
            let turned = !matches!(out.GetDesc()?.Rotation, DXGI_MODE_ROTATION_IDENTITY | DXGI_MODE_ROTATION_UNSPECIFIED);
            let old = Instant::now() - Duration::from_secs(1);
            Ok(Eye {
                make: adapter.GetParent()?,
                behind,
                seen: seen.unwrap(),
                small,
                vals,
                out,
                size,
                corner: (area.left, area.top),
                turned,
                scale,
                dup: None,
                open: false,
                shown: HashMap::new(),
                moved: old,
                looked: old,
                asked: None,
                sums: HashMap::new(),
                dev,
                ctx,
            })
        }
    }
    fn close(&mut self) {
        self.dup = None;
        self.shown.clear();
        self.sums.clear();
        // Old by the time it is needed again.
        self.open = false;
    }

    /// Bring the panes in line and look at the screen for a moment.
    fn turn(&mut self, panes: &[Pane], ready: &Ready) -> Result<()> {
        self.shown.retain(|id, _| panes.iter().any(|p| p.id == *id));
        self.sums.retain(|id, _| panes.iter().any(|p| p.id == *id));
        if self.open {
            for p in panes {
                if self.shown.get(&p.id).is_none_or(|s| s.pane != *p) {
                    // Something sets out. The picture there is will do until it has arrived.
                    self.draw(p, ready)?;
                    self.moved = Instant::now();
                    self.dup = None;
                }
            }
        }
        if self.open && self.moved.elapsed() < MOVING {
            std::thread::sleep(Duration::from_millis(15));
            return Ok(());
        }
        std::thread::sleep(PACE.saturating_sub(self.looked.elapsed()));
        if !self.look()? {
            return Ok(());
        }
        self.looked = Instant::now();
        self.open = true;
        let now = self.sum(panes)?;
        for p in panes {
            if self.sums.get(&p.id) != now.get(&p.id) || !self.shown.contains_key(&p.id) {
                self.draw(p, ready)?;
            }
        }
        self.sums = now;
        Ok(())
    }

    /// Whether there is a new picture of the screen.
    fn look(&mut self) -> Result<bool> {
        // The first one at once. This way costs more, but does not have to wait until something changes.
        if self.turned || !self.open {
            std::thread::sleep(Duration::from_millis(if self.open { 200 } else { 0 }));
            crate::gpu::fetch(&self.ctx, &self.behind, self.size, self.corner)?;
            unsafe { self.ctx.GenerateMips(&self.seen) };
            return Ok(true);
        }
        unsafe {
            let Some(d) = &self.dup else {
                match self.out.DuplicateOutput(&self.dev) {
                    Ok(d) => (self.dup, self.asked) = (Some(d), Some(Instant::now())),
                    Err(e) if self.dev.GetDeviceRemovedReason().is_err() => return Err(e),
                    // Not possible while the screen is locked.
                    Err(_) => std::thread::sleep(Duration::from_millis(250)),
                }
                return Ok(false);
            };
            let (mut info, mut res) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            match d.AcquireNextFrame(30, &mut info, &mut res) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                    // While nothing moves on the screen there is no picture of it either. Then it is asked for in the other way.
                    if self.asked.take_if(|t| t.elapsed() > Duration::from_millis(60)).is_some() {
                        crate::gpu::fetch(&self.ctx, &self.behind, self.size, self.corner)?;
                        self.ctx.GenerateMips(&self.seen);
                        return Ok(true);
                    }
                    return Ok(false);
                }
                Err(_) => {
                    self.dup = None;
                    return Ok(false);
                }
            }
            // The first one after the start is empty, and a pointer that moves is no picture.
            let real = info.LastPresentTime != 0;
            if let (true, Some(r)) = (real, &res) {
                self.asked = None;
                self.ctx.CopySubresourceRegion(&self.behind, 0, 0, 0, 0, &r.cast::<ID3D11Texture2D>()?, 0, None);
                self.ctx.GenerateMips(&self.seen);
            }
            drop(res);
            d.ReleaseFrame()?;
            Ok(real)
        }
    }

    /// A number for what is under each pane. Showing glass counts as a change of the screen, so without a look at the
    /// picture every drawing would ask for the next.
    fn sum(&self, panes: &[Pane]) -> Result<HashMap<u64, u64>> {
        let (w, h) = ((self.size.0 >> LEVEL).max(1) as i32, (self.size.1 >> LEVEL).max(1) as i32);
        unsafe {
            self.ctx.CopySubresourceRegion(&self.small, 0, 0, 0, 0, &self.behind, LEVEL, None);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&self.small, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let all = panes.iter().map(|p| {
                // With what the edge bends in from outside, and the blur.
                let within = |v: i32, most: i32| (v >> LEVEL).clamp(0, most);
                let (l, t, r, b) = (within(p.x - 32, w), within(p.y - 32, h), within(p.x + p.w as i32 + 40, w), within(p.y + p.h as i32 + 40, h));
                let mut n = 0xcbf2_9ce4_8422_2325u64;
                for y in t..b {
                    let row = std::slice::from_raw_parts((m.pData as *const u8).add(y as usize * m.RowPitch as usize) as *const u32, w as usize);
                    for px in &row[l as usize..r.max(l) as usize] {
                        n = (n ^ *px as u64).wrapping_mul(0x0100_0000_01b3).rotate_left(5);
                    }
                }
                (p.id, n)
            });
            let all = all.collect();
            self.ctx.Unmap(&self.small, 0);
            Ok(all)
        }
    }

    fn draw(&mut self, p: &Pane, ready: &Ready) -> Result<()> {
        if p.w == 0 || p.h == 0 {
            return Ok(());
        }
        let fits = self.shown.get(&p.id).is_some_and(|s| (s.pane.w, s.pane.h) == (p.w, p.h));
        let chain = match self.shown.get(&p.id).filter(|_| fits) {
            Some(s) => s.chain.clone(),
            None => {
                let d = DXGI_SWAP_CHAIN_DESC1 {
                    Width: p.w,
                    Height: p.h,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                };
                unsafe { self.make.CreateSwapChainForComposition(&self.dev, &d, None)? }
            }
        };
        let mut v = [0f32; 12 + 12 * 16];
        v[..4].copy_from_slice(&[self.size.0 as f32, self.size.1 as f32, self.scale, 1.0]);
        v[4..6].copy_from_slice(&[p.x as f32, p.y as f32]);
        let half = (p.w as f32 / 2.0, p.h as f32 / 2.0);
        v[8..12].copy_from_slice(&[p.x as f32 + half.0, p.y as f32 + half.1, half.0, half.1]);
        v[8 + 16 * 4] = p.radius;
        unsafe {
            let (back, mut target): (ID3D11Texture2D, _) = (chain.GetBuffer(0)?, None);
            self.dev.CreateRenderTargetView(&back, None, Some(&mut target))?;
            self.ctx.UpdateSubresource(&self.vals, 0, None, v.as_ptr().cast(), 0, 0);
            self.ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: p.w as f32, Height: p.h as f32, MaxDepth: 1.0, ..Default::default() }]));
            self.ctx.PSSetShaderResources(0, Some(&[Some(self.seen.clone())]));
            self.ctx.OMSetRenderTargets(Some(&[target]), None);
            self.ctx.Draw(3, 0);
            self.ctx.OMSetRenderTargets(None, None);
            self.ctx.PSSetShaderResources(0, Some(&[None]));
            chain.Present(0, DXGI_PRESENT(0)).ok()?;
        }
        if !fits {
            ready(p.id, chain.clone().into_raw() as usize);
        }
        self.shown.insert(p.id, Shown { pane: *p, chain });
        Ok(())
    }
}
