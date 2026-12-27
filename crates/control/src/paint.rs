//! Words and icons. Painted only when they change, into a picture the glass is laid under.
use crate::model::{Tile::*, *};
use liquidows_core::i18n::tr;
use liquidows_platform::image::Pixels;
use windows::core::{w, Interface, Result, BOOL, PCWSTR};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows_numerics::{Matrix3x2, Vector2};

const PIXELS: D2D1_PIXEL_FORMAT = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };

#[derive(Clone, Copy)]
enum Ink {
    /// Less than 1 makes what is behind brighter instead of covering it; the shader sees to that.
    White(f32),
    /// On white.
    Blue,
}
use Ink::*;

/// One part of an outline. Angles in degrees, clockwise from the right.
enum Fig<'a> {
    Line(&'a [(f32, f32)], bool),
    Arc(f32, f32, f32, f32, f32),
    /// A slice of a disc.
    Pie(f32, f32, f32, f32, f32),
    Disc(f32, f32, f32),
    Round(f32, f32, f32, f32, f32),
}
use Fig::*;

pub struct Painter {
    f: ID2D1Factory,
    to: ID2D1RenderTarget,
    ink: ID2D1SolidColorBrush,
    pen: ID2D1StrokeStyle,
    bold: IDWriteTextFormat,
    thin: IDWriteTextFormat,
    link: IDWriteTextFormat,
    /// Signs of Windows, large and small.
    signs: [IDWriteTextFormat; 2],
}

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn area(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

impl Painter {
    /// `scale` is the number of pixels to a unit.
    pub fn new(on: &ID3D11Texture2D, scale: f32) -> Result<Painter> {
        unsafe {
            let f: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let p = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: PIXELS, dpiX: 96.0 * scale, dpiY: 96.0 * scale, ..Default::default() };
            let to = f.CreateDxgiSurfaceRenderTarget(&on.cast::<IDXGISurface>()?, &p)?;
            to.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let ink = to.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let round = D2D1_CAP_STYLE_ROUND;
            let pen =
                f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: round, endCap: round, dashCap: round, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 4.0, ..Default::default() }, None)?;

            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // The first of these that this computer has.
            let mut all = None;
            write.GetSystemFontCollection(&mut all, false)?;
            let has = |n: &PCWSTR| {
                let (mut i, mut yes) = (0, BOOL(0));
                all.as_ref().is_some_and(|c| c.FindFamilyName(*n, &mut i, &mut yes).is_ok()) && yes.as_bool()
            };
            let name = [w!("Inter"), w!("Inter Variable"), w!("Segoe UI Variable Text")].into_iter().find(has).unwrap_or(w!("Segoe UI"));
            let font = |size, weight| -> Result<IDWriteTextFormat> {
                let t = write.CreateTextFormat(name, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
                t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                Ok(t)
            };
            let link = font(17.2, DWRITE_FONT_WEIGHT_NORMAL)?;
            link.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let icons = [w!("Segoe Fluent Icons")].into_iter().find(has).unwrap_or(w!("Segoe MDL2 Assets"));
            let sign = |size| -> Result<IDWriteTextFormat> {
                let t = write.CreateTextFormat(icons, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
                t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                t.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                Ok(t)
            };
            let signs = [sign(36.0)?, sign(23.0)?];
            Ok(Painter { signs, bold: font(18.3, DWRITE_FONT_WEIGHT_SEMI_BOLD)?, thin: font(16.4, DWRITE_FONT_WEIGHT_NORMAL)?, link, f, to, ink, pen })
        }
    }

    fn dip(&self, i: Ink) {
        let c = |r, g, b, a| D2D1_COLOR_F { r, g, b, a };
        let c = match i {
            White(a) => c(1.0, 1.0, 1.0, a),
            Blue => c(0.06, 0.56, 0.66, 1.0),
        };
        unsafe { self.ink.SetColor(&c) };
    }
    /// The words are in the middle of a line at `y`, and end where `w` does.
    fn text(&self, s: &str, f: &IDWriteTextFormat, x: f32, y: f32, w: f32, i: Ink) {
        self.dip(i);
        let s: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.to.DrawText(&s, f, &area(x, y - 14.9, w, 28.0), &self.ink, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL) }
    }
    /// A sign of Windows with its middle there.
    fn sign(&self, s: char, small: bool, (x, y): (f32, f32), i: Ink) {
        self.dip(i);
        let mut b = [0; 2];
        unsafe { self.to.DrawText(s.encode_utf16(&mut b), &self.signs[small as usize], &area(x - 30.0, y - 30.0, 60.0, 60.0), &self.ink, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) }
    }
    /// Words too long for their place fade out at its end.
    fn fading(&self, s: &str, f: &IDWriteTextFormat, x: f32, y: f32, w: f32, i: Ink) {
        const STEPS: i32 = 9;
        let end = x + w;
        let long: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            for k in 0..=STEPS {
                let (from, to) = if k == 0 { (x, end - 3.0 * STEPS as f32) } else { (end - 3.0 * (STEPS - k + 1) as f32, end - 3.0 * (STEPS - k) as f32) };
                let left = 1.0 - k as f32 / (STEPS + 1) as f32;
                self.dip(match i {
                    White(a) => White(a * left),
                    Blue => Blue,
                });
                self.to.PushAxisAlignedClip(&area(from, y - 14.9, to - from, 28.0), D2D1_ANTIALIAS_MODE_ALIASED);
                self.to.DrawText(&long, f, &area(x, y - 14.9, 2000.0, 28.0), &self.ink, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                self.to.PopAxisAlignedClip();
            }
        }
    }

    /// Outlines around a middle. What lies in two of them is a hole.
    fn path(&self, (cx, cy): (f32, f32), figs: &[Fig]) -> Result<ID2D1PathGeometry> {
        let on = |cx: f32, cy: f32, r: f32, a: f32| v(cx + r * a.to_radians().cos(), cy + r * a.to_radians().sin());
        unsafe {
            let p = self.f.CreatePathGeometry()?;
            let s = p.Open()?;
            let arc = |to: Vector2, r: f32, large: bool| {
                s.AddArc(&D2D1_ARC_SEGMENT {
                    point: to,
                    size: D2D_SIZE_F { width: r, height: r },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                })
            };
            for f in figs {
                match *f {
                    Line(pts, closed) => {
                        s.BeginFigure(v(cx + pts[0].0, cy + pts[0].1), D2D1_FIGURE_BEGIN_FILLED);
                        pts[1..].iter().for_each(|p| s.AddLine(v(cx + p.0, cy + p.1)));
                        s.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
                    }
                    Arc(x, y, r, a, b) => {
                        s.BeginFigure(on(cx + x, cy + y, r, a), D2D1_FIGURE_BEGIN_FILLED);
                        arc(on(cx + x, cy + y, r, b), r, b - a > 180.0);
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    Pie(x, y, r, a, b) => {
                        s.BeginFigure(v(cx + x, cy + y), D2D1_FIGURE_BEGIN_FILLED);
                        s.AddLine(on(cx + x, cy + y, r, a));
                        arc(on(cx + x, cy + y, r, b), r, b - a > 180.0);
                        s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    }
                    Disc(x, y, r) => {
                        s.BeginFigure(v(cx + x - r, cy + y), D2D1_FIGURE_BEGIN_FILLED);
                        arc(v(cx + x + r, cy + y), r, false);
                        arc(v(cx + x - r, cy + y), r, false);
                        s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    }
                    Round(x, y, w, h, r) => {
                        let (x, y) = (cx + x, cy + y);
                        s.BeginFigure(v(x + r, y), D2D1_FIGURE_BEGIN_FILLED);
                        s.AddLine(v(x + w - r, y));
                        arc(v(x + w, y + r), r, false);
                        s.AddLine(v(x + w, y + h - r));
                        arc(v(x + w - r, y + h), r, false);
                        s.AddLine(v(x + r, y + h));
                        arc(v(x, y + h - r), r, false);
                        s.AddLine(v(x, y + r));
                        arc(v(x + r, y), r, false);
                        s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    }
                }
            }
            s.Close()?;
            Ok(p)
        }
    }
    fn fill(&self, at: (f32, f32), i: Ink, figs: &[Fig]) -> Result<()> {
        self.dip(i);
        let p = self.path(at, figs)?;
        unsafe { self.to.FillGeometry(&p, &self.ink, None) };
        Ok(())
    }
    fn draw(&self, at: (f32, f32), i: Ink, w: f32, figs: &[Fig]) -> Result<()> {
        self.dip(i);
        let p = self.path(at, figs)?;
        unsafe { self.to.DrawGeometry(&p, &self.ink, w, &self.pen) };
        Ok(())
    }
    /// Filled, with the corners a little round.
    fn puffy(&self, at: (f32, f32), i: Ink, w: f32, figs: &[Fig]) -> Result<()> {
        self.fill(at, i, figs)?;
        self.draw(at, i, w, figs)
    }

    fn cover(&self, p: &Pixels, x: f32, y: f32, side: f32, round: f32) -> Result<()> {
        unsafe {
            let d = D2D1_BITMAP_PROPERTIES { pixelFormat: PIXELS, dpiX: 96.0, dpiY: 96.0 };
            let b = self.to.CreateBitmap(D2D_SIZE_U { width: p.w, height: p.h }, Some(p.bgra.as_ptr().cast()), p.w * 4, &d)?;
            let brush = self.to.CreateBitmapBrush(&b, None, None)?;
            // The middle of it, if it is not square.
            let k = side / p.w.min(p.h) as f32;
            brush.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x - (p.w as f32 * k - side) / 2.0, M32: y - (p.h as f32 * k - side) / 2.0 });
            self.to.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: area(x, y, side, side), radiusX: round, radiusY: round }, &brush);
        }
        Ok(())
    }

    pub fn paint(&self, m: &Model) -> Result<()> {
        unsafe {
            self.to.BeginDraw();
            self.to.Clear(Some(&D2D1_COLOR_F::default()));
        }
        for (t, r, _) in TILES {
            let (x, y) = (r.x + ROOM, r.y + ROOM);
            let mid = (x + r.w / 2.0, y + r.h / 2.0);
            let on = if m.lit(t) { Blue } else { White(1.0) };
            match t {
                Wifi => {
                    let on = m.wifi == Some(true);
                    let at = (x + 45.0, y + 46.0);
                    self.fill(at, if on { White(1.0) } else { White(0.15) }, &[Disc(0.0, 0.0, 26.2)])?;
                    let i = if on { Blue } else { White(1.0) };
                    self.fill(at, i, &[Pie(0.0, 7.6, 5.6, 226.0, 314.0)])?;
                    self.draw(at, i, 3.0, &[Arc(0.0, 7.6, 9.6, 228.0, 312.0), Arc(0.0, 7.6, 15.2, 228.0, 312.0)])?;
                    self.text("Wi-Fi", &self.bold, x + 81.0, y + 33.5, 112.0, White(1.0));
                    let state = match m.wifi {
                        Some(true) if !m.network.is_empty() => &m.network,
                        Some(true) => tr("Not connected"),
                        Some(false) => tr("Off"),
                        None => tr("Not available"),
                    };
                    self.fading(state, &self.thin, x + 81.0, y + 57.5, 106.0, White(0.33));
                }
                Media => self.media(m, x, y)?,
                Bluetooth => {
                    let on = m.bluetooth == Some(true);
                    let at = (x + 45.0, y + 46.0);
                    self.fill(at, if on { White(1.0) } else { White(0.15) }, &[Disc(0.0, 0.0, 26.2)])?;
                    let i = if on { Blue } else { White(1.0) };
                    self.draw(at, i, 2.4, &[Line(&[(-8.2, -6.8), (8.0, 6.9), (0.0, 13.4), (0.0, -13.4), (8.0, -6.9), (-8.2, 6.8)], false)])?;
                    self.text("Bluetooth", &self.bold, x + 81.0, y + 33.5, 116.0, White(1.0));
                    let state = match m.bluetooth {
                        Some(true) if !m.device.is_empty() => &m.device,
                        Some(true) => tr("Not connected"),
                        Some(false) => tr("Off"),
                        None => tr("Not available"),
                    };
                    self.fading(state, &self.thin, x + 81.0, y + 57.5, 106.0, White(0.33));
                }
                Focus => {
                    let at = (x + 45.0, y + 46.0);
                    self.fill(at, White(if m.focus { 1.0 } else { 0.15 }), &[Disc(0.0, 0.0, 26.2)])?;
                    self.moon(at, if m.focus { Blue } else { White(1.0) })?;
                    self.text(tr("Focus"), &self.bold, x + 81.0, y + 45.5, 112.0, White(1.0));
                }
                Background => {
                    let place = |k: usize| x + SLOT.0 + SLOT.1 * k as f32;
                    for (k, (_, p)) in m.icons.iter().take(m.placed()).enumerate() {
                        self.cover(p, place(k) - 13.0, y + 22.0, 26.0, 4.0)?;
                    }
                    if m.icons.len() > m.placed() {
                        let cx = place(m.placed());
                        self.fill((cx, y + 35.0), White(0.17), &[Disc(0.0, 0.0, 16.5)])?;
                        self.text(&format!("+{}", m.icons.len() - m.placed()), &self.link, cx - 20.0, y + 35.4, 40.0, White(1.0));
                    }
                    self.text(&format!("{} · {}", tr("In the background"), m.icons.len()), &self.link, x + 8.0, y + 68.0, r.w - 16.0, White(0.42));
                }
                Brightness => {
                    self.text(tr("Brightness"), &self.bold, x + 22.0, y + 26.5, 300.0, White(1.0));
                    let dim = if m.bright.is_some() { 1.0 } else { 0.4 };
                    let (low, high) = ((x + 30.5, y + 60.0), (x + 389.5, y + 60.0));
                    self.fill(low, White(dim), &[Disc(0.0, 0.0, 4.8)])?;
                    self.fill(high, White(dim), &[Disc(0.0, 0.0, 4.9)])?;
                    for k in 0..8 {
                        let (s, c) = (k as f32 * 45f32).to_radians().sin_cos();
                        self.fill(low, White(dim), &[Disc(8.6 * c, 8.6 * s, 0.95)])?;
                        self.draw(high, White(dim), 1.7, &[Line(&[(7.7 * c, 7.7 * s), (9.0 * c, 9.0 * s)], false)])?;
                    }
                    self.bar(x, y, BRIGHT_BAR, m.bright.map_or(0.0, |b| b.1))?;
                }
                Volume => {
                    self.text(tr("Volume"), &self.bold, x + 22.0, y + 26.5, 300.0, White(1.0));
                    let speaker = [(-6.0, -3.2), (-2.6, -3.2), (3.6, -7.4), (3.6, 7.4), (-2.6, 3.2), (-6.0, 3.2)];
                    self.puffy((x + 31.0, y + 60.0), White(1.0), 1.4, &[Line(&speaker, true)])?;
                    if m.muted {
                        self.draw((x + 31.0, y + 60.0), White(1.0), 1.8, &[Line(&[(-9.0, -9.0), (9.0, 9.0)], false)])?;
                    }
                    let loud = (x + 337.0, y + 60.0);
                    self.puffy(loud, White(1.0), 1.4, &[Line(&speaker, true)])?;
                    self.draw(loud, White(1.0), 1.7, &[Arc(3.0, 0.0, 5.6, -36.0, 36.0), Arc(3.0, 0.0, 9.8, -40.0, 40.0), Arc(3.0, 0.0, 14.0, -42.0, 42.0)])?;
                    self.bar(x, y, VOLUME_BAR, if m.muted { 0.0 } else { m.volume })?;
                    let at = (x + 384.0, y + 60.0);
                    self.fill(at, White(0.17), &[Disc(0.0, 0.0, 17.5)])?;
                    // A loudspeaker: where the sound comes from.
                    self.draw(at, White(1.0), 1.7, &[Round(-5.6, -8.8, 11.2, 17.6, 2.6), Disc(0.0, 2.8, 2.9)])?;
                    self.fill(at, White(1.0), &[Disc(0.0, -4.6, 1.3)])?;
                }
                Dark => {
                    self.draw(mid, White(1.0), 3.6, &[Disc(0.0, 0.0, 18.7)])?;
                    self.fill(mid, White(1.0), &[Pie(0.0, 0.0, 19.0, 90.0, 270.0), Pie(0.0, 0.0, 8.0, 90.0, 270.0)])?;
                    self.fill(mid, White(1.0), &[Pie(0.0, 0.0, 8.0, -90.0, 90.0)])?;
                }
                Microphone => {
                    let on = if m.silent.is_none() { White(0.4) } else { on };
                    self.fill(mid, on, &[Round(-6.2, -20.0, 12.4, 23.0, 6.2)])?;
                    self.draw(mid, on, 2.9, &[Arc(0.0, -3.0, 11.6, 0.0, 180.0), Line(&[(0.0, 8.8), (0.0, 17.0)], false), Line(&[(-6.4, 17.4), (6.4, 17.4)], false)])?;
                    if m.silent == Some(true) {
                        self.draw(mid, on, 2.9, &[Line(&[(-16.0, -16.0), (16.0, 16.0)], false)])?;
                    }
                }
                Saver => {
                    let on = if m.saver.is_none() { White(0.4) } else { on };
                    // A battery with a leaf in it.
                    self.draw(mid, on, 2.8, &[Round(-20.0, -11.0, 36.0, 22.0, 5.6)])?;
                    self.fill(mid, on, &[Round(18.6, -4.4, 3.4, 8.8, 1.7)])?;
                    self.leaf(mid, on)?;
                }
                Screenshot => {
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                        let c = |x: f32, y: f32| (x * sx, y * sy);
                        self.draw(mid, White(0.36), 4.2, &[Line(&[c(8.4, 18.3), c(14.6, 18.3), c(17.2, 17.2), c(18.3, 14.6), c(18.3, 8.4)], false)])?;
                    }
                    self.fill(mid, White(1.0), &[Round(-12.8, -7.8, 25.6, 17.6, 3.2), Disc(0.0, 1.0, 5.7), Disc(8.6, -3.8, 1.2)])?;
                    self.fill(mid, White(1.0), &[Disc(0.0, 1.0, 3.7), Line(&[(-7.0, -7.7), (-4.2, -10.9), (4.2, -10.9), (7.0, -7.7)], true)])?;
                }
                Quiet => self.sign('\u{EA8F}', false, mid, on),
                Picker => self.sign('\u{EF3C}', false, mid, on),
                Night => self.sign('\u{F08C}', false, mid, on),
                Cast => self.sign('\u{EC15}', false, mid, on),
                Tile::Base => {
                    if let Some((s, words)) = &m.battery {
                        self.sign(*s, true, (x + 36.0, mid.1), White(1.0));
                        self.fading(words, &self.thin, x + 58.0, mid.1, 146.0, White(0.6));
                    }
                    for (f, at) in FEET {
                        let s = match f {
                            Foot::Access => '\u{E776}',
                            Foot::Lock => '\u{E72E}',
                            Foot::Settings => '\u{E713}',
                            _ => '\u{E7E8}',
                        };
                        self.sign(s, true, (x + at, mid.1), White(1.0));
                    }
                }
            }
        }
        unsafe { self.to.EndDraw(None, None) }
    }

    /// Two arcs that meet in a tip, and the stalk.
    fn leaf(&self, (cx, cy): (f32, f32), i: Ink) -> Result<()> {
        unsafe {
            let p = self.f.CreatePathGeometry()?;
            let s = p.Open()?;
            let arc = |to| {
                s.AddArc(&D2D1_ARC_SEGMENT {
                    point: to,
                    size: D2D_SIZE_F { width: 9.4, height: 9.4 },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                })
            };
            let (a, b) = (v(cx - 8.6, cy + 4.6), v(cx + 5.0, cy - 5.4));
            s.BeginFigure(a, D2D1_FIGURE_BEGIN_FILLED);
            arc(b);
            arc(a);
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            s.Close()?;
            self.dip(i);
            self.to.FillGeometry(&p, &self.ink, None);
        }
        self.draw((cx, cy), i, 1.7, &[Line(&[(-11.6, 6.8), (-7.6, 3.8)], false)])
    }
    /// A disc that another one has bitten into.
    fn moon(&self, (cx, cy): (f32, f32), i: Ink) -> Result<()> {
        unsafe {
            let p = self.f.CreatePathGeometry()?;
            let s = p.Open()?;
            let arc = |to, r, dir, size| s.AddArc(&D2D1_ARC_SEGMENT { point: to, size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: dir, arcSize: size });
            let (a, b) = (v(cx - 3.6, cy - 12.4), v(cx + 12.4, cy + 3.8));
            s.BeginFigure(a, D2D1_FIGURE_BEGIN_FILLED);
            arc(b, 12.6, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_ARC_SIZE_LARGE);
            arc(a, 11.8, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_ARC_SIZE_SMALL);
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            s.Close()?;
            self.dip(i);
            self.to.FillGeometry(&p, &self.ink, None);
        }
        Ok(())
    }

    fn bar(&self, x: f32, y: f32, (from, long): (f32, f32), value: f32) -> Result<()> {
        let at = (x + from, y + 60.0);
        self.fill(at, White(0.16), &[Round(0.0, -5.9, long, 11.8, 5.9)])?;
        if value > 0.0 {
            // Never shorter than it is high, or it would not be round.
            self.fill(at, White(1.0), &[Round(0.0, -5.9, (long * value).max(11.8), 11.8, 5.9)])?;
        }
        Ok(())
    }

    fn media(&self, m: &Model, x: f32, y: f32) -> Result<()> {
        let (title, artist) = m.song.as_ref().map_or((tr("Nothing is playing"), ""), |s| (&s.title, &s.artist));
        if let Some(c) = m.song.as_ref().and_then(|s| s.cover.as_ref()) {
            self.cover(c, x + 19.0, y + 19.0, 61.0, 17.0)?;
        } else {
            let at = (x + 49.5, y + 49.5);
            self.fill(at, White(0.15), &[Round(-30.5, -30.5, 61.0, 61.0, 17.0)])?;
            self.draw(at, White(0.9), 2.6, &[Line(&[(-6.0, 9.0), (-6.0, -10.0), (10.0, -13.0), (10.0, 6.0)], false)])?;
            self.fill(at, White(0.9), &[Disc(-9.4, 9.4, 4.4), Disc(6.6, 6.4, 4.4)])?;
        }
        self.fading(title, &self.bold, x + 19.0, y + 104.5, 164.0, White(1.0));
        self.fading(artist, &self.thin, x + 19.0, y + 128.5, 164.0, White(0.33));
        let i = White(if m.song.is_some() { 1.0 } else { 0.45 });
        for (cx, s) in [(43.5, -1.0), (157.5, 1.0)] {
            for dx in [-13.4, 1.0] {
                let dx = if s > 0.0 { dx } else { -dx };
                self.puffy((x + cx, y + 163.0), i, 1.8, &[Line(&[(dx, -7.2), (dx + 12.4 * s, 0.0), (dx, 7.2)], true)])?;
            }
        }
        let play = (x + 102.0, y + 163.0);
        if m.song.as_ref().is_some_and(|s| s.playing) {
            self.fill(play, i, &[Round(-10.0, -13.0, 7.4, 26.0, 2.2), Round(2.6, -13.0, 7.4, 26.0, 2.2)])
        } else {
            self.puffy(play, i, 2.6, &[Line(&[(-11.2, -13.0), (12.0, 0.0), (-11.2, 13.0)], true)])
        }
    }
}
