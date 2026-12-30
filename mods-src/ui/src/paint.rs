//! Drawing with Direct2D: rounded shapes, gradients and text, in the units of a screen 1080 high.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_BRUSH_PROPERTIES1, D2D1_BITMAP_PROPERTIES1, D2D1_BRUSH_PROPERTIES, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    ID2D1Bitmap, D2D1_LAYER_PARAMETERS1,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, ID2D1Brush, ID2D1DeviceContext,
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
    ID2D1GradientStopCollection, ID2D1PathGeometry,
};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn has(self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[0] < self.right() && p[1] >= self.y && p[1] < self.bottom()
    }
    pub fn inset(self, by: f32) -> Self {
        Self::new(self.x + by, self.y + by, self.w - 2.0 * by, self.h - 2.0 * by)
    }
    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

pub(crate) type Color = [f32; 4];

pub(crate) const fn rgb(hex: u32, alpha: f32) -> Color {
    [(hex >> 16 & 255) as f32 / 255.0, (hex >> 8 & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0, alpha]
}

// ------------------------------------------------------------------ the player's colour

/// Vice City's pink.
pub(crate) const DEFAULT_HUE: u32 = 330;
static HUE: AtomicU32 = AtomicU32::new(DEFAULT_HUE);

pub(crate) fn set_hue(degrees: u32) {
    HUE.store(degrees % 360, Ordering::Relaxed);
}

pub(crate) fn hue() -> u32 {
    HUE.load(Ordering::Relaxed)
}

/// Everything is written down here around one yellow (46 degrees). This turns it into the player's
/// colour; how far apart the tones are grows, so that the gradients stay gradients. Greys stay.
fn themed(c: Color) -> Color {
    themed_as(c, hue() as f32)
}

fn themed_as(c: Color, wanted: f32) -> Color {
    let (high, low) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let spread = high - low;
    if spread < 0.004 {
        return c;
    }
    let mut light = (high + low) / 2.0;
    let full = (spread / (1.0 - (2.0 * light - 1.0).abs()).max(0.001)).min(1.0);
    let hue = 60.0
        * if high == c[0] {
            ((c[1] - c[2]) / spread).rem_euclid(6.0)
        } else if high == c[1] {
            (c[2] - c[0]) / spread + 2.0
        } else {
            (c[0] - c[1]) / spread + 4.0
        };
    let hue = (wanted + (hue - 46.0) * 4.0).rem_euclid(360.0);
    let mut out = from_hsl(hue, full, light);
    // (The writing on a filled button is dark, and blue is much darker than yellow.)
    while light > 0.4 && light < 0.9 && bright(out) < 0.32 {
        light += 0.02;
        out = from_hsl(hue, full, light);
    }
    [out[0], out[1], out[2], c[3]]
}

pub(crate) fn from_hsl(hue: f32, full: f32, light: f32) -> Color {
    let chroma = (1.0 - (2.0 * light - 1.0).abs()) * full;
    let part = hue / 60.0;
    let other = chroma * (1.0 - (part.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match part as u32 {
        0 => (chroma, other, 0.0),
        1 => (other, chroma, 0.0),
        2 => (0.0, chroma, other),
        3 => (0.0, other, chroma),
        4 => (other, 0.0, chroma),
        _ => (chroma, 0.0, other),
    };
    let low = light - chroma / 2.0;
    [r + low, g + low, b + low, 1.0]
}

/// How bright a colour looks, 0 to 1.
fn bright(c: Color) -> f32 {
    let line = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * line(c[0]) + 0.7152 * line(c[1]) + 0.0722 * line(c[2])
}

pub(crate) const AMBER: u32 = 0xFFAE00;
pub(crate) const YELLOW: u32 = 0xFFCB14;
pub(crate) const LEMON: u32 = 0xFFE14D;
pub(crate) const WHITE: Color = rgb(0xFFFFFF, 1.0);
pub(crate) const TEXT: Color = rgb(0xFFFBF0, 1.0);
pub(crate) const DIM: Color = rgb(0xF2EAD6, 0.62);
pub(crate) const FAINT: Color = rgb(0xF2EAD6, 0.40);
pub(crate) const ACCENT: Color = rgb(LEMON, 1.0);

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Face {
    Text,
    Mono,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy)]
pub(crate) struct Style {
    pub size: f32,
    pub weight: i32,
    pub face: Face,
    pub italic: bool,
    pub align: Align,
    pub color: Color,
    pub wrap: bool,
    /// Between the letters.
    pub space: f32,
}

pub(crate) const fn style(size: f32, weight: i32, color: Color) -> Style {
    Style { size, weight, face: Face::Text, italic: false, align: Align::Left, color, wrap: false, space: 0.0 }
}

/// Small capitals of the kind "RIGHT NOW".
pub(crate) const fn mono(size: f32, color: Color) -> Style {
    Style { size, weight: 500, face: Face::Mono, italic: false, align: Align::Left, color, wrap: false, space: 1.1 }
}

impl Style {
    pub const fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
    pub const fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }
    pub const fn plain(mut self) -> Self {
        self.space = 0.0;
        self
    }
}

type FormatKey = (u32, i32, Face, bool, Align, bool);

/// The fonts, kept between the drawings.
pub(crate) struct Fonts {
    write: IDWriteFactory,
    text: HSTRING,
    mono: HSTRING,
    formats: RefCell<HashMap<FormatKey, IDWriteTextFormat>>,
    /// For who sees badly. Only while a view that has room for it is drawn.
    pub large: Cell<bool>,
}

impl Fonts {
    pub fn new() -> Result<Self> {
        // SAFETY: DirectWrite's factory and questions to it.
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut all = None;
            write.GetSystemFontCollection(&mut all, false)?;
            let first = |names: &[&str]| {
                let has = |name: &&&str| {
                    let (mut index, mut exists) = (0, false.into());
                    all.as_ref().is_some_and(|c| c.FindFamilyName(&HSTRING::from(**name), &mut index, &mut exists).is_ok() && exists.as_bool())
                };
                HSTRING::from(*names.iter().find(has).unwrap_or(&names[names.len() - 1]))
            };
            let text = first(&["Segoe UI Variable Text", "Segoe UI"]);
            let mono = first(&["Cascadia Mono", "Consolas"]);
            Ok(Self { write, text, mono, formats: RefCell::default(), large: Cell::new(false) })
        }
    }

    fn format(&self, s: Style) -> Result<IDWriteTextFormat> {
        let key = ((s.size * 100.0) as u32, s.weight, s.face, s.italic, s.align, s.wrap);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        let family = if s.face == Face::Mono { &self.mono } else { &self.text };
        let slant = if s.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
        // SAFETY: a format of this factory's.
        unsafe {
            let f = self.write.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT(s.weight),
                slant,
                DWRITE_FONT_STRETCH_NORMAL,
                s.size,
                w!("pt-BR"),
            )?;
            f.SetTextAlignment(match s.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if s.wrap {
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            } else {
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let dots = self.write.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &dots)?;
            }
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }

    fn layout(&self, text: &str, s: Style, wide: f32) -> Result<IDWriteTextLayout> {
        let units: Vec<u16> = text.encode_utf16().collect();
        // (The small letters are the ones that are hard to read.)
        let more = if !self.large.get() { 1.0 } else if s.size <= 16.0 { 1.28 } else { 1.1 };
        let s = Style { size: s.size * more, ..s };
        let format = self.format(s)?;
        // SAFETY: a layout of this factory's; the range is the whole text.
        unsafe {
            let layout = self.write.CreateTextLayout(&units, &format, wide.max(1.0), 4000.0)?;
            if s.space != 0.0
                && let Ok(more) = layout.cast::<IDWriteTextLayout1>()
            {
                let range = DWRITE_TEXT_RANGE { startPosition: 0, length: units.len() as u32 };
                more.SetCharacterSpacing(0.0, s.space, 0.0, range)?;
            }
            Ok(layout)
        }
    }

    /// How wide and high the text becomes.
    pub fn measure(&self, text: &str, s: Style, wide: f32) -> [f32; 2] {
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: room for the answer.
        match self.layout(text, s, wide) {
            Ok(l) if unsafe { l.GetMetrics(&mut m) }.is_ok() => [m.widthIncludingTrailingWhitespace, m.height],
            _ => [0.0, s.size * 1.35],
        }
    }
}

pub(crate) enum Fill<'a> {
    Plain(Color),
    /// From the left top corner to the right bottom one of the rectangle.
    Slant(&'a [(f32, Color)]),
    /// Left to right.
    Across(&'a [(f32, Color)]),
    /// The same, but the colours are really these.
    Exact(&'a [(f32, Color)]),
}

pub(crate) const GOLD: [(f32, Color); 3] = [(0.0, rgb(AMBER, 1.0)), (0.55, rgb(YELLOW, 1.0)), (1.0, rgb(LEMON, 1.0))];

pub(crate) struct Painter<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub fonts: &'a Fonts,
}

// SAFETY (all of it): calls to a Direct2D context between its BeginDraw and EndDraw. What fails to
// be made is not drawn.
impl Painter<'_> {
    fn stops(&self, stops: &[(f32, Color)], turn: fn(Color) -> Color) -> Result<ID2D1GradientStopCollection> {
        let stops: Vec<_> = stops
            .iter()
            .map(|&(position, c)| (position, turn(c)))
            .map(|(position, c)| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] } })
            .collect();
        // (By way of the plain render target: the context's own method of this name is another.)
        let target: &windows::Win32::Graphics::Direct2D::ID2D1RenderTarget = self.dc;
        unsafe { target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
    }

    fn brush(&self, fill: &Fill, over: Rect) -> Result<ID2D1Brush> {
        let (stops, from, to) = match fill {
            Fill::Plain(c) => {
                let c = themed(*c);
                return unsafe { self.dc.CreateSolidColorBrush(&D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: c[3] }, None) }?.cast();
            }
            Fill::Slant(s) => (s, [over.x, over.y], [over.right(), over.bottom()]),
            Fill::Across(s) | Fill::Exact(s) => (s, [over.x, over.y], [over.right(), over.y]),
        };
        let turn: fn(Color) -> Color = if matches!(fill, Fill::Exact(_)) { |c| c } else { themed };
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: from[0], Y: from[1] },
            endPoint: Vector2 { X: to[0], Y: to[1] },
        };
        unsafe { self.dc.CreateLinearGradientBrush(&line, None, &self.stops(stops, turn)?) }?.cast()
    }

    pub fn fill(&self, r: Rect, radius: f32, fill: Fill) {
        if let Ok(b) = self.brush(&fill, r) {
            let shape = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
            unsafe { self.dc.FillRoundedRectangle(&shape, &b) };
        }
    }

    /// Takes away what was drawn there: it lies behind what comes now.
    pub fn clear(&self, r: Rect, radius: f32) {
        unsafe { self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY) };
        self.fill(r, radius, Fill::Plain([0.0; 4]));
        unsafe { self.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER) };
    }

    pub fn line(&self, r: Rect, radius: f32, wide: f32, fill: Fill) {
        if let Ok(b) = self.brush(&fill, r) {
            let shape = D2D1_ROUNDED_RECT { rect: r.inset(wide / 2.0).d2d(), radiusX: radius, radiusY: radius };
            unsafe { self.dc.DrawRoundedRectangle(&shape, &b, wide, None) };
        }
    }

    /// A light that fades towards the edge of an ellipse, inside the rounded rectangle `within`.
    pub fn glow(&self, center: [f32; 2], reach: [f32; 2], color: Color, within: Rect, radius: f32) {
        let gone = [color[0], color[1], color[2], 0.0];
        let shape = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: Vector2 { X: center[0], Y: center[1] },
            gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
            radiusX: reach[0],
            radiusY: reach[1],
        };
        // (Slow at both ends: neither the middle nor the edge is to be seen as a line.)
        let of = |part: f32| [color[0], color[1], color[2], color[3] * part];
        let all = [(0.0, color), (0.15, of(0.90)), (0.3, of(0.67)), (0.45, of(0.42)), (0.6, of(0.21)), (0.75, of(0.08)), (0.88, of(0.02)), (1.0, gone)];
        if let Ok(stops) = self.stops(&all, themed)
            && let Ok(b) = unsafe { self.dc.CreateRadialGradientBrush(&shape, None, &stops) }
        {
            let shape = D2D1_ROUNDED_RECT { rect: within.d2d(), radiusX: radius, radiusY: radius };
            unsafe { self.dc.FillRoundedRectangle(&shape, &b) };
        }
    }

    pub fn dot(&self, center: [f32; 2], radius: f32, fill: Fill) {
        let r = Rect::new(center[0] - radius, center[1] - radius, radius * 2.0, radius * 2.0);
        if let Ok(b) = self.brush(&fill, r) {
            let e = D2D1_ELLIPSE { point: Vector2 { X: center[0], Y: center[1] }, radiusX: radius, radiusY: radius };
            unsafe { self.dc.FillEllipse(&e, &b) };
        }
    }

    /// 128 x 128 points, blue green red alpha, the colours already multiplied.
    fn bitmap(&self, points: &[u8]) -> Option<ID2D1Bitmap> {
        if points.len() != SIDE * SIDE * 4 {
            return None;
        }
        let kind = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let size = D2D_SIZE_U { width: SIDE as u32, height: SIDE as u32 };
        // (128 rows of 128 * 4 bytes, as was looked at.)
        unsafe { self.dc.CreateBitmap(size, Some(points.as_ptr().cast()), SIDE as u32 * 4, &kind) }.ok()?.cast().ok()
    }

    /// A picture file, as it is. None: it cannot be read, or is too large for a small sign.
    pub fn read_picture(&self, file: &str) -> Option<ID2D1Bitmap> {
        unsafe {
            let make: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let from = make.CreateDecoderFromFilename(&HSTRING::from(file), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
            let first = from.GetFrame(0).ok()?;
            let (mut w, mut h) = (0, 0);
            first.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 || w > 2048 || h > 2048 {
                return None;
            }
            let as_ours = make.CreateFormatConverter().ok()?;
            as_ours.Initialize(&first, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            self.dc.CreateBitmapFromWicBitmap(&as_ours, None).ok()?.cast().ok()
        }
    }

    pub fn picture(&self, picture: &ID2D1Bitmap, r: Rect, strength: f32) {
        unsafe { self.dc.DrawBitmap(picture, Some(&r.d2d()), strength, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) };
    }

    /// TOJI's sign, the sleeping cat, in the player's colour. The file only says how thick it is where.
    pub fn sign(&self, r: Rect) {
        static CAT: &[u8; SIDE * SIDE] = include_bytes!("toji-128.a8");
        let (from, to) = (themed(rgb(AMBER, 1.0)), themed(rgb(LEMON, 1.0)));
        let mut points = Vec::with_capacity(SIDE * SIDE * 4);
        for (i, &thick) in CAT.iter().enumerate() {
            let part = (i % SIDE + i / SIDE) as f32 / (2 * SIDE - 2) as f32;
            let one = |c: usize| ((from[c] + (to[c] - from[c]) * part) * thick as f32) as u8;
            points.extend([one(2), one(1), one(0), thick]);
        }
        if let Some(picture) = self.bitmap(&points) {
            unsafe { self.dc.DrawBitmap(&picture, Some(&r.d2d()), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) };
        }
    }

    /// A picture of those 128 x 128 points, cut round. False: it cannot be drawn.
    pub fn portrait(&self, center: [f32; 2], radius: f32, points: &[u8]) -> bool {
        let Some(picture) = self.bitmap(points) else { return false };
        let scale = radius * 2.0 / SIDE as f32;
        let place = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: center[0] - radius, M32: center[1] - radius };
        let how = D2D1_BITMAP_BRUSH_PROPERTIES1 { interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ..Default::default() };
        let what = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: place };
        let Ok(brush) = (unsafe { self.dc.CreateBitmapBrush(&picture, Some(&how), Some(&what)) }) else { return false };
        let e = D2D1_ELLIPSE { point: Vector2 { X: center[0], Y: center[1] }, radiusX: radius, radiusY: radius };
        unsafe { self.dc.FillEllipse(&e, &brush) };
        true
    }
    /// A heart, its middle at the place: a square on its corner and a disc on each of its upper sides.
    /// Red, whatever colour the player chose. `lean`: how far it is turned to the right, in degrees.
    pub fn heart(&self, at: [f32; 2], radius: f32, lean: f32) {
        let red = D2D1_COLOR_F { r: 0.93, g: 0.09, b: 0.16, a: 1.0 };
        let Ok(b) = (unsafe { self.dc.CreateSolidColorBrush(&red, None) }) else { return };
        let d = radius * std::f32::consts::FRAC_1_SQRT_2;
        let (sin, cos) = lean.to_radians().sin_cos();
        let point = |x: f32, y: f32| Vector2 { X: at[0] + x * cos - y * sin, Y: at[1] + x * sin + y * cos };
        unsafe {
            self.dc.DrawLine(point(-d, -d), point(d, d), &b, 2.0 * radius, None);
            for x in [-d, d] {
                self.dc.FillEllipse(&D2D1_ELLIPSE { point: point(x, -d), radiusX: radius, radiusY: radius }, &b);
            }
        }
    }

    /// A part of a circle's line, from the top clockwise; 1.0 is all of it.
    pub fn ring(&self, at: [f32; 2], radius: f32, wide: f32, part: f32, color: Color) {
        let part = part.clamp(0.0, 1.0);
        let Ok(b) = self.brush(&Fill::Plain(color), Rect::default()) else { return };
        if part >= 0.999 {
            let e = D2D1_ELLIPSE { point: Vector2 { X: at[0], Y: at[1] }, radiusX: radius, radiusY: radius };
            unsafe { self.dc.DrawEllipse(&e, &b, wide, None) };
            return;
        }
        if part <= 0.001 {
            return;
        }
        let (sin, cos) = (part * std::f32::consts::TAU).sin_cos();
        let shape = || -> Result<ID2D1PathGeometry> {
            unsafe {
                let shape = self.dc.GetFactory()?.CreatePathGeometry()?;
                let pen = shape.Open()?;
                pen.BeginFigure(Vector2 { X: at[0], Y: at[1] - radius }, D2D1_FIGURE_BEGIN_HOLLOW);
                pen.AddArc(&D2D1_ARC_SEGMENT {
                    point: Vector2 { X: at[0] + radius * sin, Y: at[1] - radius * cos },
                    size: D2D_SIZE_F { width: radius, height: radius },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: if part > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                });
                pen.EndFigure(D2D1_FIGURE_END_OPEN);
                pen.Close()?;
                Ok(shape)
            }
        };
        if let Ok(shape) = shape() {
            unsafe { self.dc.DrawGeometry(&shape, &b, wide, None) };
        }
    }

    /// A piece of a puzzle, for what is added to the rest. Its colour does not follow that of the menu.
    pub fn puzzle(&self, r: Rect, strength: f32) {
        let color = D2D1_COLOR_F { r: 1.0, g: 0.77, b: 0.36, a: strength };
        let k = r.w / 24.0;
        let point = |x: f32, y: f32| Vector2 { X: r.x + x * k, Y: r.y + y * k };
        let shape = || -> Result<ID2D1PathGeometry> {
            unsafe {
                let shape = self.dc.GetFactory()?.CreatePathGeometry()?;
                let pen = shape.Open()?;
                let bend = |x: f32, y: f32, radius: f32, out: bool, large: bool| {
                    pen.AddArc(&D2D1_ARC_SEGMENT {
                        point: point(x, y),
                        size: D2D_SIZE_F { width: radius * k, height: radius * k },
                        rotationAngle: 0.0,
                        sweepDirection: if out { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                        arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    });
                };
                pen.BeginFigure(point(3.5, 7.0), D2D1_FIGURE_BEGIN_FILLED);
                // Above and at the right a knob, below and at the left a hole for one.
                pen.AddLine(point(7.5, 7.0));
                bend(11.5, 7.0, 3.0, true, true);
                pen.AddLine(point(15.5, 7.0));
                bend(17.0, 8.5, 1.5, true, false);
                pen.AddLine(point(17.0, 12.5));
                bend(17.0, 16.5, 3.0, true, true);
                pen.AddLine(point(17.0, 20.5));
                bend(15.5, 22.0, 1.5, true, false);
                pen.AddLine(point(11.3, 22.0));
                bend(7.7, 22.0, 2.5, false, true);
                pen.AddLine(point(3.5, 22.0));
                bend(2.0, 20.5, 1.5, true, false);
                pen.AddLine(point(2.0, 16.3));
                bend(2.0, 12.7, 2.5, false, true);
                pen.AddLine(point(2.0, 8.5));
                bend(3.5, 7.0, 1.5, true, false);
                pen.EndFigure(D2D1_FIGURE_END_CLOSED);
                pen.Close()?;
                Ok(shape)
            }
        };
        if let (Ok(shape), Ok(b)) = (shape(), unsafe { self.dc.CreateSolidColorBrush(&color, None) }) {
            unsafe { self.dc.FillGeometry(&shape, &b, None) };
        }
    }

    pub fn stroke(&self, from: [f32; 2], to: [f32; 2], wide: f32, color: Color) {
        if let Ok(b) = self.brush(&Fill::Plain(color), Rect::default()) {
            unsafe { self.dc.DrawLine(Vector2 { X: from[0], Y: from[1] }, Vector2 { X: to[0], Y: to[1] }, &b, wide, None) };
        }
    }

    /// A small arrow head of two lines. `turn`: 0 right, 1 down, 2 left, 3 up.
    pub fn arrow(&self, at: [f32; 2], size: f32, turn: u8, color: Color) {
        let point = |a: f32, b: f32| match turn {
            0 => [at[0] + a, at[1] + b],
            1 => [at[0] + b, at[1] + a],
            2 => [at[0] - a, at[1] + b],
            _ => [at[0] + b, at[1] - a],
        };
        let (h, w) = (size / 2.0, size / 4.0);
        self.stroke(point(-w, -h), point(w, 0.0), 1.6, color);
        self.stroke(point(w, 0.0), point(-w, h), 1.6, color);
    }

    /// Draws the text from the rectangle's top and returns how high it became.
    pub fn text(&self, text: &str, r: Rect, mut s: Style) -> f32 {
        // (What is only a little weaker becomes nearly as clear as the rest; what is grey stays grey.)
        if self.fonts.large.get() && s.color[3] >= 0.35 {
            s.color[3] = s.color[3].max(0.82);
        }
        self.text_with(text, r, s, Fill::Plain(s.color))
    }

    pub fn text_with(&self, text: &str, r: Rect, s: Style, fill: Fill) -> f32 {
        let Ok(layout) = self.fonts.layout(text, s, r.w) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = layout.GetMetrics(&mut m);
            let over = Rect::new(r.x + m.left, r.y, m.width.max(1.0), m.height.max(1.0));
            if let Ok(b) = self.brush(&fill, over) {
                self.dc.DrawTextLayout(Vector2 { X: r.x, Y: r.y }, &layout, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            }
        }
        m.height
    }

    /// One line in the middle of the rectangle's height.
    pub fn middle(&self, text: &str, r: Rect, s: Style) {
        let high = self.fonts.measure(text, s, r.w)[1];
        self.text(text, Rect::new(r.x, r.y + (r.h - high) / 2.0, r.w, r.h), s);
    }

    /// All that `draw` draws, as one picture that can be seen through.
    pub fn faded(&self, r: Rect, strength: f32, draw: impl FnOnce()) {
        if strength >= 1.0 {
            return draw();
        }
        let how = D2D1_LAYER_PARAMETERS1 {
            contentBounds: r.d2d(),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: strength.max(0.0),
            ..Default::default()
        };
        // SAFETY: a layer without a mask, taken away again right after.
        unsafe {
            self.dc.PushLayer(&how, None);
            draw();
            self.dc.PopLayer();
        }
    }

    pub fn clipped(&self, r: Rect, draw: impl FnOnce()) {
        unsafe {
            self.dc.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            draw();
            self.dc.PopAxisAlignedClip();
        }
    }
}

/// The side of the pictures that are given as points.
const SIDE: usize = 128;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_can_be_read_and_greys_stay() {
        let ink = rgb(0x171203, 1.0);
        for hue in 0..360 {
            for tone in [AMBER, YELLOW, LEMON] {
                let ground = bright(themed_as(rgb(tone, 1.0), hue as f32));
                let written = bright(themed_as(ink, hue as f32));
                assert!((ground + 0.05) / (written + 0.05) > 4.5, "{hue}: {ground} {written}");
            }
            assert_eq!(themed_as(rgb(0x808080, 0.5), hue as f32), rgb(0x808080, 0.5));
        }
        // Yellow stays the yellow it was, nearly.
        let same = themed_as(rgb(YELLOW, 1.0), 46.0);
        assert!((0..3).all(|i| (same[i] - rgb(YELLOW, 1.0)[i]).abs() < 0.08), "{same:?}");
        // And the default is a pink: red first, then blue, then green.
        let pink = themed_as(rgb(YELLOW, 1.0), DEFAULT_HUE as f32);
        assert!(pink[0] > pink[2] && pink[2] > pink[1], "{pink:?}");
    }
}