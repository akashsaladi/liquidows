//! The graphics card: takes the picture behind the panel and draws the glass over it.
use crate::jelly::Jelly;
use crate::model::{Model, ROOM, TILES};
use crate::paint::Painter;
use std::cell::Cell;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;

/// As many tiles as the shader takes.
const MOST: usize = 16;

pub struct Gpu {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub behind: ID3D11Texture2D,
    seen: ID3D11ShaderResourceView,
    /// The same picture where the processor can read it.
    copy: ID3D11Texture2D,
    words: ID3D11ShaderResourceView,
    painter: Painter,
    vals: ID3D11Buffer,
    /// The picture behind is newer than its smaller copies.
    pub fresh: Cell<bool>,
    pub size: (u32, u32),
    /// The panel itself inside of that: its left upper corner and size.
    pub panel: (i32, i32, u32, u32),
    scale: f32,
}

pub fn texture(dev: &ID3D11Device, (w, h): (u32, u32), mips: u32, usage: D3D11_USAGE, bind: u32, cpu: u32, misc: u32) -> Result<ID3D11Texture2D> {
    let d = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: mips,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: usage,
        BindFlags: bind,
        CPUAccessFlags: cpu,
        MiscFlags: misc,
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&d, None, Some(&mut t))? };
    Ok(t.unwrap())
}

impl Drop for Gpu {
    /// The driver puts off giving memory back until it is told to.
    fn drop(&mut self) {
        unsafe {
            self.ctx.ClearState();
            self.ctx.Flush();
            if let Ok(d) = self.dev.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
}

impl Gpu {
    /// `size`: all it may draw on. `panel`: where the panel is in there.
    pub fn new(adapter: Option<&IDXGIAdapter>, size: (u32, u32), panel: (i32, i32, u32, u32), scale: f32) -> Result<Gpu> {
        unsafe {
            let (mut dev, mut ctx) = (None, None);
            let kind = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
            // One thread draws, so the driver needs no threads of its own.
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            D3D11CreateDevice(adapter, kind, HMODULE::default(), flags, Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev.unwrap(), ctx.unwrap());

            // Smaller copies of the picture serve as the blur.
            let bind = (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32;
            let behind = texture(&dev, size, 5, D3D11_USAGE_DEFAULT, bind, 0, D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32)?;
            let mut seen = None;
            dev.CreateShaderResourceView(&behind, None, Some(&mut seen))?;
            let seen = seen.unwrap();
            let copy = texture(&dev, (panel.2, panel.3), 1, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, 0)?;

            let (mut vs, mut ps) = (None, None);
            dev.CreateVertexShader(include_bytes!(concat!(env!("OUT_DIR"), "/vs.cso")), None, Some(&mut vs))?;
            dev.CreatePixelShader(include_bytes!(concat!(env!("OUT_DIR"), "/ps.cso")), None, Some(&mut ps))?;
            let s = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut smp = None;
            dev.CreateSamplerState(&s, Some(&mut smp))?;
            let b = D3D11_BUFFER_DESC { ByteWidth: 48 + 48 * MOST as u32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            let mut vals = None;
            dev.CreateBuffer(&b, None, Some(&mut vals))?;
            let vals = vals.unwrap();

            let sheet = texture(&dev, (panel.2, panel.3), 1, D3D11_USAGE_DEFAULT, bind, 0, 0)?;
            let mut words = None;
            dev.CreateShaderResourceView(&sheet, None, Some(&mut words))?;
            let words = words.unwrap();
            let painter = Painter::new(&sheet, scale)?;

            // Nothing else is ever drawn, so all of this is set once.
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(vs.as_ref(), None);
            ctx.PSSetShader(ps.as_ref(), None);
            ctx.PSSetSamplers(0, Some(&[smp]));
            ctx.PSSetConstantBuffers(0, Some(&[Some(vals.clone())]));
            // Only around the drops, so that the rest of a large window costs nothing.
            let r = D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, ScissorEnable: true.into(), DepthClipEnable: true.into(), ..Default::default() };
            let mut raster = None;
            dev.CreateRasterizerState(&r, Some(&mut raster))?;
            ctx.RSSetState(raster.as_ref());
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            Ok(Gpu { dev, ctx, behind, seen, copy, words, painter, vals, fresh: Cell::new(true), size, panel, scale })
        }
    }

    pub fn draw(&self, to: &ID3D11Texture2D) -> Result<()> {
        unsafe {
            let mut target = None;
            self.dev.CreateRenderTargetView(to, None, Some(&mut target))?;
            if self.fresh.take() {
                self.ctx.GenerateMips(&self.seen);
            }
            if let Some(t) = &target {
                self.ctx.ClearRenderTargetView(t, &[0.0; 4]);
            }
            self.ctx.OMSetRenderTargets(Some(&[target]), None);
            self.ctx.PSSetShaderResources(0, Some(&[Some(self.seen.clone()), Some(self.words.clone())]));
            self.ctx.Draw(3, 0);
            self.ctx.PSSetShaderResources(0, Some(&[None, None]));
            self.ctx.OMSetRenderTargets(None, None);
        }
        Ok(())
    }

    /// Paint the words again.
    pub fn lay(&self, m: &Model) -> Result<()> {
        self.painter.paint(m)
    }
    /// Tell the shader what the tiles look like right now.
    pub fn shape(&self, j: &Jelly, m: &Model) {
        let k = self.scale;
        let (ox, oy) = (self.panel.0 as f32, self.panel.1 as f32);
        let mut v = [0f32; 12 + 12 * MOST];
        v[..4].copy_from_slice(&[self.size.0 as f32, self.size.1 as f32, k, TILES.len() as f32]);
        let [x, y, light, melt] = j.light();
        v[4..8].copy_from_slice(&[x * k + ox, y * k + oy, light, melt * k]);
        v[8 + 12 * MOST..][..2].copy_from_slice(&[self.panel.2 as f32, self.panel.3 as f32]);
        for (i, (t, r, _)) in TILES.iter().enumerate() {
            let l = j.look(i);
            v[8 + i * 4..][..4].copy_from_slice(&[l.cx * k + ox, l.cy * k + oy, l.hw * k, l.hh * k]);
            v[8 + (MOST + i) * 4..][..3].copy_from_slice(&[l.radius * k, m.lit(*t) as u8 as f32, l.words]);
            v[8 + (2 * MOST + i) * 4..][..4].copy_from_slice(&[(r.x + ROOM + r.w / 2.0) * k, (r.y + ROOM + r.h / 2.0) * k, r.w / 2.0 * k, r.h / 2.0 * k]);
        }
        let b = j.bounds().map(|x| x * k);
        let around = RECT {
            left: ((b[0] + ox) as i32).clamp(0, self.size.0 as i32),
            top: ((b[1] + oy) as i32).clamp(0, self.size.1 as i32),
            right: ((b[2] + ox) as i32 + 1).clamp(0, self.size.0 as i32),
            bottom: ((b[3] + oy) as i32 + 1).clamp(0, self.size.1 as i32),
        };
        unsafe {
            self.ctx.UpdateSubresource(&self.vals, 0, None, v.as_ptr().cast(), 0, 0);
            self.ctx.RSSetScissorRects(Some(&[around]));
        }
    }

    pub fn fetch(&self, on: RECT) -> Result<()> {
        self.fresh.set(true);
        fetch(&self.ctx, &self.behind, self.size, (on.left, on.top))
    }
    /// Copy the part of the screen that lies under the window.
    pub fn take(&self, screen: &ID3D11Texture2D, on: RECT, area: RECT) {
        let c = RECT { left: on.left.max(area.left), top: on.top.max(area.top), right: on.right.min(area.right), bottom: on.bottom.min(area.bottom) };
        if c.left >= c.right || c.top >= c.bottom {
            return;
        }
        let b = D3D11_BOX { left: (c.left - area.left) as u32, top: (c.top - area.top) as u32, front: 0, right: (c.right - area.left) as u32, bottom: (c.bottom - area.top) as u32, back: 1 };
        self.fresh.set(true);
        unsafe { self.ctx.CopySubresourceRegion(&self.behind, 0, (c.left - on.left) as u32, (c.top - on.top) as u32, 0, screen, 0, Some(&b)) };
    }
}

impl Gpu {
    /// A number that stands for the picture behind the panel. Showing the glass counts as a change of the screen
    /// for Windows, so without a look at the picture itself every drawing would ask for the next one.
    pub fn sum(&self) -> Result<u64> {
        let mut n = 0xcbf2_9ce4_8422_2325u64;
        let (x, y, w, h) = self.panel;
        // No part of it lies outside of what it is copied from.
        let (x, y) = (x.max(0) as u32, y.max(0) as u32);
        let b = D3D11_BOX { left: x, top: y, front: 0, right: (x + w).min(self.size.0), bottom: (y + h).min(self.size.1), back: 1 };
        unsafe {
            self.ctx.CopySubresourceRegion(&self.copy, 0, 0, 0, 0, &self.behind, 0, Some(&b));
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&self.copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            for y in 0..h as usize {
                let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize) as *const u32, w as usize);
                for p in row {
                    n = (n ^ *p as u64).wrapping_mul(0x0100_0000_01b3).rotate_left(5);
                }
            }
            self.ctx.Unmap(&self.copy, 0);
        }
        Ok(n)
    }
}

/// The part of the screen under the window, the way any program can ask for it.
pub fn fetch(ctx: &ID3D11DeviceContext, to: &ID3D11Texture2D, size: (u32, u32), (left, top): (i32, i32)) -> Result<()> {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let info =
        BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let made = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let done = made.and_then(|b| {
            let was = SelectObject(mem, b.into());
            let r = BitBlt(mem, 0, 0, w, h, Some(screen), left, top, SRCCOPY);
            let _ = GdiFlush();
            if r.is_ok() && !bits.is_null() {
                ctx.UpdateSubresource(to, 0, None, bits, w as u32 * 4, 0);
            }
            SelectObject(mem, was);
            let _ = DeleteObject(b.into());
            r
        });
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        done
    }
}

fn meet(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Did anything change under the window? `on` is measured from the corner of the screen.
pub fn touched(dup: &IDXGIOutputDuplication, info: &DXGI_OUTDUPL_FRAME_INFO, on: RECT) -> bool {
    if info.TotalMetadataBufferSize == 0 {
        return true;
    }
    let room = info.TotalMetadataBufferSize;
    let mut got = 0;
    unsafe {
        let mut moves = vec![DXGI_OUTDUPL_MOVE_RECT::default(); room as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>() + 1];
        let n = (moves.len() * size_of::<DXGI_OUTDUPL_MOVE_RECT>()) as u32;
        if dup.GetFrameMoveRects(n, moves.as_mut_ptr(), &mut got).is_err() {
            return true;
        }
        if moves.iter().take(got as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>()).any(|m| meet(&m.DestinationRect, &on)) {
            return true;
        }
        let mut dirty = vec![RECT::default(); room as usize / size_of::<RECT>() + 1];
        let n = (dirty.len() * size_of::<RECT>()) as u32;
        dup.GetFrameDirtyRects(n, dirty.as_mut_ptr(), &mut got).is_err() || dirty.iter().take(got as usize / size_of::<RECT>()).any(|r| meet(r, &on))
    }
}

/// The screen a window is on, and the graphics card that shows it.
pub fn output(h: HWND) -> Result<(IDXGIAdapter, IDXGIOutput1, RECT)> {
    unsafe {
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let f: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in (0..).map_while(|i| f.EnumAdapters(i).ok()) {
            for o in (0..).map_while(|i| a.EnumOutputs(i).ok()) {
                let d = o.GetDesc()?;
                if d.Monitor == mon {
                    return Ok((a, o.cast()?, d.DesktopCoordinates));
                }
            }
        }
        Err(DXGI_ERROR_NOT_FOUND.into())
    }
}
