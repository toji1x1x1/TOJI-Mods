//! The transparent window over the game's and the thread it lives on.
//!
//! It covers the whole game while something is open, so that no click falls through, and it has the
//! keyboard. What is seen is one composition visual: the blurred game, cut to the rounded shape, and
//! the drawing over it. Nothing is hooked in the game's own rendering.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

use windows::Foundation::TimeSpan;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Foundation::Size;
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    AnimationIterationBehavior, CompositionDrawingSurface, CompositionGraphicsDevice, CompositionRoundedRectangleGeometry, CompositionStretch, Compositor, ContainerVisual, RectangleClip, SpriteVisual,
};
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::{ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Interface, Result, h, w};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

use crate::guest::Sheet;
use crate::paint::{Fonts, Painter, Rect};
use crate::sound::{Sound, play};
use crate::views::{Ask, Event, Marker, Menu, Message, Panel, Reply, Rows, Tips, View, vk};
use crate::{DIALOG_OPEN, LIST_OPEN, ListEvent, READY, SOURCE, Sample, input, shared};

/// Around what is drawn, for nothing to be cut.
const MARGIN: f32 = 2.0;
/// How long the keys that closed a window may still be down before the game reads them.
const LET_GO_MS: u64 = 1500;
/// So long the menu takes to appear.
const MENU_COMES_MS: u64 = 380;
/// So long the game is in front again before what was open over it follows.
const BACK_MS: u64 = 180;

static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Has the thread look at what was asked of it.
pub(crate) fn wake() {
    let window = WINDOW.load(Ordering::Acquire);
    if window != 0 {
        // SAFETY: an empty message for our own window.
        unsafe {
            let _ = PostMessageW(Some(HWND(window as *mut _)), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}

pub(crate) fn start() {
    let begun = std::thread::Builder::new().name("toji-ui".into()).spawn(|| {
        let ended = std::panic::catch_unwind(|| {
            if let Err(e) = run() {
                tracing::warn!("toji ui: not available, the game's own screens are used: {e}");
            }
        });
        // Whatever happened, the game gets its input back.
        READY.store(false, Ordering::Release);
        input::block(false);
        input::keep_answers(false);
        LIST_OPEN.store(false, Ordering::Release);
        DIALOG_OPEN.store(false, Ordering::Release);
        let window = WINDOW.swap(0, Ordering::AcqRel);
        if window != 0 {
            // SAFETY: our own window, on its thread.
            unsafe {
                let _ = DestroyWindow(HWND(window as *mut _));
            }
        }
        if ended.is_err() {
            tracing::error!("toji ui: the window's thread ended by an error");
        }
    });
    if let Err(e) = begun {
        tracing::warn!("toji ui: no thread: {e}");
    }
}

// ------------------------------------------------------------------ the messages

thread_local! {
    /// What the window was told since the last look. (Not handled at once: messages also come in the middle of other work.)
    static HEARD: RefCell<Vec<Heard>> = const { RefCell::new(Vec::new()) };
}

enum Heard {
    Moved([f32; 2]),
    Down([f32; 2]),
    Up,
    Wheel(f32),
    Key(u32),
    Char(char),
}

fn hear(heard: Heard) {
    HEARD.with_borrow_mut(|all| {
        // (Of many movements only the last counts.)
        if let (Heard::Moved(_), Some(Heard::Moved(_))) = (&heard, all.last()) {
            all.pop();
        }
        all.push(heard);
    });
}

/// The key as the menu's with Alt, if there is such a one.
fn with_alt(key: u32, alt: bool) -> Option<u32> {
    let chord = crate::WITH_ALT | key;
    (alt && crate::MENU_KEYS.iter().any(|k| k.1 == chord)).then_some(chord)
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let at = || [(lparam.0 & 0xFFFF) as i16 as f32, (lparam.0 >> 16 & 0xFFFF) as i16 as f32];
    // SAFETY: calls about our own window, on its thread.
    unsafe {
        match message {
            WM_MOUSEMOVE => hear(Heard::Moved(at())),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(window);
                hear(Heard::Down(at()));
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                hear(Heard::Up);
            }
            WM_CAPTURECHANGED => hear(Heard::Up),
            WM_MOUSEWHEEL => hear(Heard::Wheel((wparam.0 >> 16 & 0xFFFF) as i16 as f32 / 120.0)),
            WM_KEYDOWN => {
                let key = wparam.0 as u32;
                let again = lparam.0 >> 30 & 1 != 0;
                // (A key held since before must not answer anything; moving on by holding is fine.)
                if !again || matches!(key, vk::LEFT | vk::UP | vk::RIGHT | vk::DOWN | vk::PAGE_UP | vk::PAGE_DOWN | vk::BACK) {
                    // (The right Alt comes this way, as Ctrl and Alt.)
                    hear(Heard::Key(with_alt(key, input::key(0x12)).unwrap_or(key)));
                }
            }
            WM_SYSKEYDOWN if with_alt(wparam.0 as u32, true).is_some() => {
                if lparam.0 >> 30 & 1 == 0 {
                    hear(Heard::Key(crate::WITH_ALT | wparam.0 as u32));
                }
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wparam.0 as u32).filter(|c| !c.is_control()) {
                    hear(Heard::Char(c));
                }
            }
            // Alt or F10 alone would open a menu there is not.
            WM_SYSCOMMAND if wparam.0 & 0xFFF0 == SC_KEYMENU as usize => {}
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(None, IDC_ARROW).ok());
                return LRESULT(1);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_CLOSE => {}
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

// ------------------------------------------------------------------ what it draws with

#[derive(Clone)]
struct Device {
    d2d: ID2D1Device,
}

impl Device {
    fn new() -> Result<Self> {
        crate::guest::forget_pictures();
        // SAFETY: devices of our own, beside the game's.
        unsafe {
            let make = |kind: D3D_DRIVER_TYPE| {
                let mut device = None;
                D3D11CreateDevice(
                    None,
                    kind,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    None,
                )
                .map(|()| device)
            };
            let device = make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| make(D3D_DRIVER_TYPE_WARP))?;
            let device = device.ok_or_else(windows::core::Error::empty)?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            Ok(Self { d2d: factory.CreateDevice(&device.cast::<IDXGIDevice>()?)? })
        }
    }
}

fn prepare(dc: &ID2D1DeviceContext, offset: [f32; 2], scale: f32) {
    // SAFETY: between BeginDraw and EndDraw.
    unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetTransform(&Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: offset[0], M32: offset[1] });
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.Clear(Some(&D2D1_COLOR_F::default()));
    }
}

/// Behind everything drawn, over the blurred game: while the window is resized the drawing may come
/// a moment later than the glass, and bright glass alone would flash.
pub(crate) const SHADE: ([u8; 3], f32) = ([12, 10, 12], 0.60);

/// Without the blur (Windows 10) the ground has to do alone.
const PLAIN_SHADE: f32 = 0.93;

/// The rounded shape everything is cut to.
enum Shape {
    Clip(RectangleClip),
    /// Windows 10 does not know the other one, and does not blur what is behind a window like ours.
    Older(CompositionRoundedRectangleGeometry),
}

impl Shape {
    fn new(compositor: &Compositor, on: &ContainerVisual, older: bool) -> Result<Self> {
        if !older && let Ok(clip) = compositor.CreateRectangleClip() {
            on.SetClip(&clip)?;
            return Ok(Self::Clip(clip));
        }
        let shape = compositor.CreateRoundedRectangleGeometry()?;
        on.SetClip(&compositor.CreateGeometricClipWithGeometry(&shape)?)?;
        Ok(Self::Older(shape))
    }

    fn set(&self, w: f32, h: f32, radius: f32) -> Result<()> {
        let round = Vector2 { X: radius, Y: radius };
        match self {
            Self::Clip(s) => {
                (s.SetLeft(0.0)?, s.SetTop(0.0)?, s.SetRight(w)?, s.SetBottom(h)?);
                s.SetTopLeftRadius(round)?;
                s.SetTopRightRadius(round)?;
                s.SetBottomLeftRadius(round)?;
                s.SetBottomRightRadius(round)
            }
            Self::Older(s) => {
                s.SetSize(Vector2 { X: w, Y: h })?;
                s.SetCornerRadius(round)
            }
        }
    }

    fn older(&self) -> bool {
        matches!(self, Self::Older(_))
    }
}

struct Stage {
    _device: Device,
    _graphics: CompositionGraphicsDevice,
    compositor: Compositor,
    _target: DesktopWindowTarget,
    /// Holds the two below; faded and moved as one.
    panel: ContainerVisual,
    /// The glass and its shade.
    back: ContainerVisual,
    shade: Option<SpriteVisual>,
    shape: Shape,
    picture: SpriteVisual,
    surface: CompositionDrawingSurface,
    /// Of the surface, which only ever grows: a new size empties it.
    size: SIZE,
    empty: bool,
}

impl Stage {
    /// `glass`: with the blurred game behind it.
    fn new(window: HWND, device: &Device, glass: bool) -> Result<Self> {
        Self::made(window, device, glass, false)
    }

    /// `older`: as on Windows 10.
    fn made(window: HWND, device: &Device, glass: bool, older: bool) -> Result<Self> {
        let compositor = Compositor::new()?;
        // SAFETY: the compositor's interfaces for desktop programs, with our own window.
        let (target, graphics) = unsafe {
            let yes = BOOL::from(true);
            let _ = DwmSetWindowAttribute(window, DWMWA_USE_HOSTBACKDROPBRUSH, (&raw const yes).cast(), 4);
            (
                compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(window, true)?,
                compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device.d2d)?,
            )
        };
        let root = compositor.CreateContainerVisual()?;
        root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        target.SetRoot(&root)?;
        let panel = compositor.CreateContainerVisual()?;
        panel.SetOpacity(0.0)?;
        root.Children()?.InsertAtTop(&panel)?;

        let back = compositor.CreateContainerVisual()?;
        let shape = Shape::new(&compositor, &back, older)?;
        panel.Children()?.InsertAtTop(&back)?;
        let mut shades = None;
        if glass {
            let all = Vector2 { X: 1.0, Y: 1.0 };
            let blur = compositor.CreateSpriteVisual()?;
            blur.SetRelativeSizeAdjustment(all)?;
            // (Without the blur the ground is dark enough alone.)
            if !shape.older() {
                match compositor.CreateHostBackdropBrush() {
                    Ok(brush) => blur.SetBrush(&brush)?,
                    Err(e) => tracing::info!("toji ui: no glass: {e}"),
                }
                back.Children()?.InsertAtTop(&blur)?;
            }
            let shade = compositor.CreateSpriteVisual()?;
            shade.SetRelativeSizeAdjustment(all)?;
            let ([r, g, b], alpha) = SHADE;
            shade.SetBrush(&compositor.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: r, G: g, B: b })?)?;
            shade.SetOpacity(alpha)?;
            back.Children()?.InsertAtTop(&shade)?;
            shades = Some(shade);
        }

        let size = SIZE { cx: 16, cy: 16 };
        let surface = graphics.CreateDrawingSurface(
            Size { Width: 16.0, Height: 16.0 },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let picture = compositor.CreateSpriteVisual()?;
        // (Point for point from the left top corner; what the visual does not reach is not seen.)
        let brush = compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        picture.SetBrush(&brush)?;
        panel.Children()?.InsertAtTop(&picture)?;
        Ok(Self { _device: device.clone(), _graphics: graphics, compositor, _target: target, panel, back, shade: shades, shape, picture, surface, size, empty: true })
    }

    fn move_to(&self, frame: Rect, k: f32) -> Result<()> {
        // (On whole points: the text would be soft otherwise.)
        self.panel.SetOffset(Vector3 { X: (frame.x * k).round(), Y: (frame.y * k).round(), Z: 0.0 })
    }

    /// `room`: how large the view may still become.
    fn draw(&mut self, view: &mut dyn View, fonts: &Fonts, frame: Rect, k: f32, room: [f32; 2]) -> Result<()> {
        let edge = (MARGIN.max(view.around()) * k).ceil();
        let (w, h) = (frame.w * k, frame.h * k);
        let size = SIZE { cx: (w + 2.0 * edge).ceil() as i32, cy: (h + 2.0 * edge).ceil() as i32 };
        let surface: ICompositionDrawingSurfaceInterop = self.surface.cast()?;
        // SAFETY: the surface is drawn on between its BeginDraw and EndDraw only.
        unsafe {
            if size.cx > self.size.cx || size.cy > self.size.cy {
                let most = |now: i32, wanted: i32, room: f32| now.max(wanted).max((room * k + 2.0 * edge).ceil() as i32);
                self.size = SIZE { cx: most(self.size.cx, size.cx, room[0]), cy: most(self.size.cy, size.cy, room[1]) };
                surface.Resize(self.size)?;
                self.empty = true;
            }
            // (The first drawing has to be of all of it.)
            let part = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            let mut offset = POINT::default();
            let dc: ID2D1DeviceContext = surface.BeginDraw((!self.empty).then_some(&raw const part), &mut offset)?;
            prepare(&dc, [offset.x as f32 + edge, offset.y as f32 + edge], k);
            view.draw(&Painter { dc: &dc, fonts });
            surface.EndDraw()?;
            self.empty = false;
        }
        self.picture.SetOffset(Vector3 { X: -edge, Y: -edge, Z: 0.0 })?;
        self.picture.SetSize(Vector2 { X: size.cx as f32, Y: size.cy as f32 })?;
        self.back.SetSize(Vector2 { X: w, Y: h })?;
        if let Some(shade) = &self.shade {
            let ground = if self.shape.older() { PLAIN_SHADE } else { SHADE.1 };
            shade.SetOpacity((ground * view.solid()).min(1.0))?;
        }
        self.shape.set(w, h, view.radius() * k)?;
        self.panel.SetSize(Vector2 { X: w, Y: h })?;
        self.panel.SetCenterPoint(Vector3 { X: w / 2.0, Y: h / 2.0, Z: 0.0 })
    }

    /// Comes or goes, softly.
    fn fade(&self, comes: bool, ms: u64) -> Result<()> {
        let lasts = TimeSpan { Duration: ms as i64 * 10_000 };
        let ease = self.compositor.CreateCubicBezierEasingFunction(Vector2 { X: 0.2, Y: 0.8 }, Vector2 { X: 0.2, Y: 1.0 })?;
        let seen = self.compositor.CreateScalarKeyFrameAnimation()?;
        seen.InsertKeyFrameWithEasingFunction(1.0, if comes { 1.0 } else { 0.0 }, &ease)?;
        seen.SetDuration(lasts)?;
        self.panel.StartAnimation(h!("Opacity"), &seen)?;
        let grows = self.compositor.CreateVector3KeyFrameAnimation()?;
        let small = Vector3 { X: 0.965, Y: 0.965, Z: 1.0 };
        let whole = Vector3 { X: 1.0, Y: 1.0, Z: 1.0 };
        if comes {
            grows.InsertKeyFrame(0.0, small)?;
        }
        grows.InsertKeyFrameWithEasingFunction(1.0, if comes { whole } else { small }, &ease)?;
        grows.SetDuration(lasts)?;
        self.panel.StartAnimation(h!("Scale"), &grows)
    }
}

// ------------------------------------------------------------------ what lies over the game and takes nothing from it

/// How far a message comes from, and how far it goes on as it leaves.
const COMES: f32 = 220.0;
const GOES: f32 = 36.0;
const GOING_MS: u64 = 350;
/// Above it, for the hearts.
const RISES: f32 = 56.0;

static NO_FLOATS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn floats_work() -> bool {
    !NO_FLOATS.load(Ordering::Acquire)
}

/// A window the mouse goes through, no larger than what it shows.
struct Float {
    window: HWND,
    stage: Stage,
    seen: bool,
    frame: Rect,
    scale: f32,
    hearts: Option<ContainerVisual>,
}

impl Float {
    fn new(device: &Device, glass: bool) -> Result<Self> {
        unsafe extern "system" fn nothing(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            // SAFETY: Windows' own answers.
            unsafe { DefWindowProcW(window, message, wparam, lparam) }
        }
        // SAFETY: a window of this thread's.
        unsafe {
            let module = GetModuleHandleW(None)?;
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(nothing),
                hInstance: module.into(),
                lpszClassName: w!("TojiBesideGame"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let look = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let window = CreateWindowExW(look, class.lpszClassName, w!("TOJI"), WS_POPUP, 0, 0, 16, 16, None, None, Some(module.into()), None)?;
            let _ = SetLayeredWindowAttributes(window, Default::default(), 255, LWA_ALPHA);
            let stage = Stage::new(window, device, glass)?;
            stage.panel.SetOpacity(1.0)?;
            Ok(Self { window, stage, seen: false, frame: Rect::default(), scale: 1.0, hearts: None })
        }
    }

    fn show(&mut self, view: &mut dyn View, fonts: &Fonts, over: RECT, room: [f32; 2], k: f32, again: bool) -> Result<()> {
        let frame = view.place(fonts, room);
        if again || (frame.w, frame.h) != (self.frame.w, self.frame.h) || !self.seen || k != self.scale {
            self.stage.draw(view, fonts, frame, k, [frame.w, frame.h])?;
        }
        let edge = (MARGIN.max(view.around()) * k).ceil() as i32;
        self.stage.panel.SetOffset(Vector3 { X: edge as f32, Y: edge as f32, Z: 0.0 })?;
        let (x, y) = (over.left + (frame.x * k).round() as i32 - edge, over.top + (frame.y * k).round() as i32 - edge);
        let (w, h) = ((frame.w * k).ceil() as i32 + 2 * edge, (frame.h * k).ceil() as i32 + 2 * edge);
        // SAFETY: our own window.
        unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)? };
        (self.seen, self.frame, self.scale) = (true, frame, k);
        Ok(())
    }

    /// A message: comes in from the right to its place on the left, or goes on to the left and away.
    fn slide(&mut self, view: &mut dyn View, hearts: bool, fonts: &Fonts, over: RECT, room: [f32; 2], k: f32) -> Result<()> {
        let frame = view.place(fonts, room);
        self.stage.draw(view, fonts, frame, k, [frame.w, frame.h])?;
        (self.frame, self.scale) = (frame, k);
        if let Some(old) = self.hearts.take() {
            self.stage.panel.Children()?.Remove(&old)?;
        }
        if hearts {
            self.hearts = Some(self.rise(fonts)?);
        }
        self.glide(true)?;
        let x = over.left + ((frame.x - GOES) * k).round() as i32;
        let y = over.top + ((frame.y - MARGIN - RISES) * k).round() as i32;
        let (w, h) = (((frame.w + GOES + COMES) * k).ceil() as i32, ((frame.h + 2.0 * MARGIN + RISES) * k).ceil() as i32);
        // SAFETY: our own window.
        unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW)? };
        self.seen = true;
        Ok(())
    }

    /// Little hearts that rise along the right edge, again and again.
    fn rise(&self, fonts: &Fonts) -> Result<ContainerVisual> {
        const SIZE: f32 = 32.0;
        /// Place across the edge, size, when the first time, how far it drifts, in points and milliseconds.
        const ALL: [(f32, f32, i64, f32); 6] =
            [(-6.0, 1.0, 250, 6.0), (20.0, 0.62, 700, -7.0), (2.0, 0.7, 1150, 9.0), (14.0, 0.85, 1600, 8.0), (30.0, 0.5, 2000, 7.0), (-2.0, 0.55, 2350, 6.0)];
        const LASTS_MS: i64 = 2600;
        let (make, k) = (&self.stage.compositor, self.scale);
        let side = (SIZE * k).ceil();
        let surface = self.stage._graphics.CreateDrawingSurface(
            Size { Width: side, Height: side },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let on: ICompositionDrawingSurfaceInterop = surface.cast()?;
        // SAFETY: the surface is drawn on between its BeginDraw and EndDraw only.
        unsafe {
            let mut offset = POINT::default();
            let dc: ID2D1DeviceContext = on.BeginDraw(None, &mut offset)?;
            prepare(&dc, [offset.x as f32, offset.y as f32], k);
            Painter { dc: &dc, fonts }.heart([SIZE / 2.0, SIZE / 2.0], 7.5, 0.0);
            on.EndDraw()?;
        }
        let all = make.CreateContainerVisual()?;
        let even = make.CreateLinearEasingFunction()?;
        for (x, much, first, drift) in ALL {
            let heart = make.CreateSpriteVisual()?;
            heart.SetBrush(&make.CreateSurfaceBrushWithSurface(&surface)?)?;
            heart.SetSize(Vector2 { X: side * much, Y: side * much })?;
            heart.SetOpacity(0.0)?;
            let at = |part: f32, sway: f32| Vector3 {
                X: (self.frame.w + x + drift * sway) * k,
                Y: (self.frame.h - 30.0 - (self.frame.h - 30.0 + RISES - 6.0) * part) * k,
                Z: 0.0,
            };
            let (wait, lasts) = (TimeSpan { Duration: first * 10_000 }, TimeSpan { Duration: LASTS_MS * 10_000 });
            let moves = make.CreateVector3KeyFrameAnimation()?;
            for (t, sway) in [(0.0, 0.0), (0.25, 1.0), (0.5, 0.0), (0.75, -1.0), (1.0, 0.0)] {
                moves.InsertKeyFrameWithEasingFunction(t, at(t, sway), &even)?;
            }
            let seen = make.CreateScalarKeyFrameAnimation()?;
            for (t, much) in [(0.0, 0.0), (0.18, 1.0), (0.6, 0.9), (1.0, 0.0)] {
                seen.InsertKeyFrame(t, much)?;
            }
            (moves.SetDuration(lasts)?, seen.SetDuration(lasts)?);
            (moves.SetDelayTime(wait)?, seen.SetDelayTime(wait)?);
            (moves.SetIterationBehavior(AnimationIterationBehavior::Forever)?, seen.SetIterationBehavior(AnimationIterationBehavior::Forever)?);
            heart.StartAnimation(h!("Offset"), &moves)?;
            heart.StartAnimation(h!("Opacity"), &seen)?;
            all.Children()?.InsertAtTop(&heart)?;
        }
        self.stage.panel.Children()?.InsertAtTop(&all)?;
        Ok(all)
    }

    fn glide(&self, comes: bool) -> Result<()> {
        let (panel, make, k) = (&self.stage.panel, &self.stage.compositor, self.scale);
        let ease = if comes { [0.16, 1.0, 0.3, 1.0] } else { [0.5, 0.0, 0.8, 0.4] };
        let ease = make.CreateCubicBezierEasingFunction(Vector2 { X: ease[0], Y: ease[1] }, Vector2 { X: ease[2], Y: ease[3] })?;
        let lasts = TimeSpan { Duration: if comes { 6_500_000 } else { GOING_MS as i64 * 10_000 } };
        let at = |x: f32| Vector3 { X: (x * k).round(), Y: ((MARGIN + RISES) * k).round(), Z: 0.0 };
        let moves = make.CreateVector3KeyFrameAnimation()?;
        moves.InsertKeyFrame(0.0, at(if comes { GOES + COMES } else { GOES }))?;
        moves.InsertKeyFrameWithEasingFunction(1.0, at(if comes { GOES } else { 0.0 }), &ease)?;
        moves.SetDuration(lasts)?;
        let seen = make.CreateScalarKeyFrameAnimation()?;
        seen.InsertKeyFrame(0.0, if comes { 0.0 } else { 1.0 })?;
        seen.InsertKeyFrameWithEasingFunction(1.0, if comes { 1.0 } else { 0.0 }, &ease)?;
        seen.SetDuration(lasts)?;
        panel.StartAnimation(h!("Offset"), &moves)?;
        panel.StartAnimation(h!("Opacity"), &seen)
    }

    fn hide(&mut self) {
        if std::mem::take(&mut self.seen) {
            // SAFETY: our own window.
            unsafe {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }
}

impl Drop for Float {
    fn drop(&mut self) {
        // SAFETY: our own window, on its thread.
        unsafe {
            let _ = DestroyWindow(self.window);
        }
    }
}

// ------------------------------------------------------------------ the thread

enum Open {
    Menu(Menu),
    Ask(Ask),
    Rows(Rows),
}

/// How large the windows beside the menu are: as the player chose for all of them, and larger for who
/// sees badly, as they have no larger letters of their own.
fn aid() -> f32 {
    crate::menu_size() as f32 / 100.0 * if crate::low_vision() { 1.25 } else { 1.0 }
}

impl Open {
    fn view(&mut self) -> &mut dyn View {
        match self {
            Open::Menu(v) => v,
            Open::Ask(v) => v,
            Open::Rows(v) => v,
        }
    }

    /// The menu goes softly to its size, the others have it at once.
    fn size(&self) -> f32 {
        if let Open::Menu(v) = self { v.size() } else { aid() }
    }
}

/// A question beside the game, which goes on.
struct Offer {
    ask: Ask,
    float: Float,
    since: u64,
    /// The answers whose keys are down, as bits.
    down: u8,
    drawn: bool,
}

/// Which answers are being given: 1 and 2 (left and right on the pad), and the last one by Esc (down).
fn answers_down(count: usize, key: impl Fn(i32) -> bool, pad: u16) -> u8 {
    let mut down = 0;
    for i in 0..count.min(3) {
        let given = if i + 1 == count {
            key(vk::ESC as i32) || pad & 0x0002 != 0
        } else {
            key(0x31 + i as i32) || key(0x61 + i as i32) || pad & [0x0004, 0x0008][i] != 0
        };
        down |= u8::from(given) << i;
    }
    down
}

#[cfg(test)]
#[test]
fn each_answer_beside_the_game_has_its_own_key() {
    let by = |vk: i32| answers_down(3, move |k| k == vk, 0);
    assert_eq!([by(0x31), by(0x62), by(0x1B), by(0x33), by(0x57)], [1, 2, 4, 0, 0]);
    let pad = |b| answers_down(3, |_| false, b);
    assert_eq!([pad(4), pad(8), pad(2), pad(0x1000)], [1, 2, 4, 0]);
    assert_eq!(crate::input::PAD_ANSWERS, 4 | 8 | 2);
}

struct App {
    offer: Option<Offer>,
    /// It was answered; its key may still be down.
    offer_ended: Option<u64>,
    window: HWND,
    device: Device,
    stage: Stage,
    panel: Option<Float>,
    marker: Option<Float>,
    message: Option<Float>,
    /// The windows of an add-on, those of glass first. What each shows is beside it.
    guests: [Vec<(Float, Sheet)>; 2],
    /// What they were made from, and where the game was then.
    guest: Option<(std::sync::Arc<Vec<crate::Mark>>, RECT, u32)>,
    /// When the message is to leave, and whether it is leaving already (then: when it is gone).
    message_ends: Option<(Instant, bool)>,
    /// When the game was last in front. (For a moment nobody is, as a dialog closes.)
    seen_in_front: Option<Instant>,
    /// What the panel shows now.
    shown: Panel,
    tips: Option<Float>,
    tips_shown: Tips,
    /// After a failure they are not tried any more.
    no_floats: bool,
    fonts: Fonts,
    game: HWND,
    /// Where the game's picture lies on the desktop.
    over: RECT,
    open: Option<Open>,
    frame: Rect,
    drawn: bool,
    /// Another program is in front meanwhile.
    away: bool,
    /// Since when the game is in front again, while what is open waits to follow it.
    back: Option<u64>,
    opened: u64,
    /// Closed, but the keys that did it are still down.
    leaving: Option<u64>,
    home_down: bool,
    /// How often the menu key did nothing.
    refused: u8,
    /// The first pages were shown by themselves.
    invited: bool,
    /// What is opened now is to take its time.
    slowly: bool,
    /// How long what is leaving takes to fade.
    goes_ms: u64,
    pad: u16,
    pad_since: u64,
    failed: u32,
    begun: Instant,
    bridge: input::Bridge,
    /// The game shows a menu of its own.
    menus: bool,
}

fn run() -> Result<()> {
    let places = input::install();
    // SAFETY: this thread's own window and its message loop.
    unsafe {
        // (A window that is as large as the game's in points, not in Windows' scaled ones.)
        let _ = SetThreadDpiAwarenessContext();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        let _queue: DispatcherQueueController = CreateDispatcherQueueController(options)?;
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(procedure),
            hInstance: module.into(),
            lpszClassName: w!("TojiOverGame"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let window = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.lpszClassName,
            w!("TOJI"),
            WS_POPUP,
            0,
            0,
            16,
            16,
            None,
            None,
            Some(module.into()),
            None,
        )?;
        WINDOW.store(window.0 as isize, Ordering::Release);
        let device = Device::new()?;
        let mut app = App {
            offer: None,
            offer_ended: None,
            window,
            stage: Stage::new(window, &device, true)?,
            device,
            panel: None,
            marker: None,
            message: None,
            guests: Default::default(),
            guest: None,
            message_ends: None,
            seen_in_front: None,
            shown: Panel::default(),
            tips: None,
            tips_shown: Tips::default(),
            no_floats: false,
            fonts: Fonts::new()?,
            game: HWND::default(),
            over: RECT::default(),
            open: None,
            frame: Rect::default(),
            drawn: false,
            away: false,
            back: None,
            opened: 0,
            leaving: None,
            home_down: true,
            refused: 0,
            invited: false,
            slowly: false,
            goes_ms: 110,
            pad: 0,
            pad_since: 0,
            failed: 0,
            begun: Instant::now(),
            bridge: input::Bridge::default(),
            menus: false,
        };
        READY.store(true, Ordering::Release);
        tracing::info!("toji ui: ready; the input is kept from the game in {places} places");
        loop {
            let moves = app.marker.as_ref().is_some_and(|m| m.seen);
            let wait = if app.open.is_some() || app.leaving.is_some() || moves || app.menus || app.offer.is_some() || app.offer_ended.is_some() || app.guest.is_some() { 12 } else { 35 };
            MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return Ok(());
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            app.turn();
        }
    }
}

#[cfg(test)]
#[test]
fn only_the_menus_figures_go_with_alt() {
    assert_eq!(with_alt(0x31, true), Some(crate::SMALL_KEYBOARD));
    assert!(with_alt(0x31, false).is_none() && with_alt(0x32, true).is_none() && with_alt(0x73, true).is_none());
}

#[test]
fn the_window_can_be_made_on_windows_10_too() {
    // SAFETY: a window of this thread's, never shown.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let options =
            DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE };
        let _queue: DispatcherQueueController = CreateDispatcherQueueController(options).unwrap();
        let device = Device::new().unwrap();
        for older in [false, true] {
            let window = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, w!("Static"), w!(""), WS_POPUP, 0, 0, 16, 16, None, None, None, None).unwrap();
            let stage = Stage::made(window, &device, true, older).unwrap();
            assert!(stage.shape.older() || !older);
            stage.shape.set(300.0, 200.0, 20.0).unwrap();
            drop(stage);
            let _ = DestroyWindow(window);
        }
    }
}

/// Whether a message may stay: the game is in front, or was a moment ago.
fn still_there(seen: Option<Instant>, now: Instant) -> bool {
    seen.is_some_and(|at| now.duration_since(at) < std::time::Duration::from_millis(1500))
}

#[cfg(test)]
#[test]
fn a_message_outlives_the_moment_in_which_a_dialog_closes() {
    let now = Instant::now();
    let later = |ms| now + std::time::Duration::from_millis(ms);
    assert!(!still_there(None, now));
    assert!(still_there(Some(now), later(300)));
    assert!(!still_there(Some(now), later(2000)));
}

#[allow(non_snake_case)]
unsafe fn SetThreadDpiAwarenessContext() -> isize {
    windows::core::link!("user32.dll" "system" fn SetThreadDpiAwarenessContext(context: isize) -> isize);
    const PER_MONITOR_V2: isize = -4;
    unsafe { SetThreadDpiAwarenessContext(PER_MONITOR_V2) }
}

impl App {
    fn now(&self) -> u64 {
        self.begun.elapsed().as_millis() as u64
    }

    fn scale(&self) -> f32 {
        ((self.over.bottom - self.over.top) as f32 / 1080.0).clamp(0.6, 4.0)
    }

    fn room(&self) -> [f32; 2] {
        let k = self.scale();
        [(self.over.right - self.over.left) as f32 / k, (self.over.bottom - self.over.top) as f32 / k]
    }

    /// The same two for the view that is open.
    fn open_scale(&self) -> f32 {
        self.scale() * self.open.as_ref().map_or(1.0, Open::size)
    }

    fn open_room(&self) -> [f32; 2] {
        let by = self.open.as_ref().map_or(1.0, Open::size);
        self.room().map(|v| v / by)
    }

    /// One look at everything.
    fn turn(&mut self) {
        let now = self.now();
        let mut front = input::foreground();
        // (One of the process's small windows may have the front: the game's is meant.)
        if front != self.window && input::is_ours(front) && picture_of(front).is_none() {
            front = main_window().unwrap_or(front);
        }
        let game_in_front = front != self.window && !front.is_invalid() && input::is_ours(front);
        if game_in_front {
            input::watch(front);
        }
        self.menus = game_in_front && self.open.is_none() && SOURCE.get().is_some_and(|s| (s.in_menus)());
        self.bridge.turn(Some(front).filter(|_| game_in_front && self.open.is_none()), self.menus);
        self.asked(front, game_in_front);
        self.floats(front, game_in_front);
        self.offer(front, game_in_front, now);

        let home = input::menu_key_down();
        // (Once in each game it opens without being asked for.)
        let invited = !self.invited && crate::INVITED.load(Ordering::Acquire);
        if (home && !self.home_down || invited && !self.menus) && !input::menu_kept_closed() && self.open.is_none() && self.leaving.is_none() && game_in_front {
            self.slowly = invited;
            self.invited |= invited;
            self.open_menu(front);
            self.slowly = false;
        } else if home && !self.home_down && self.open.is_none() && self.leaving.is_none() && self.refused < 3 {
            // (In the log people send us: why the key did nothing.)
            self.refused += 1;
            tracing::warn!("toji ui: the menu key did nothing (the game in front={game_in_front}, another mod has the keys={})", input::menu_kept_closed());
        }
        self.home_down = home;

        if let Some(since) = self.leaving {
            self.leave(since, now);
            HEARD.with_borrow_mut(Vec::clear);
            return;
        }
        if self.open.is_none() {
            HEARD.with_borrow_mut(Vec::clear);
            return;
        }
        self.keep_in_front(front, game_in_front);
        if self.away {
            HEARD.with_borrow_mut(Vec::clear);
            return;
        }
        let k = self.open_scale();
        let mut reply = Reply::default();
        // (What was pressed for the game an instant ago is no answer.)
        let deaf = self.open.as_mut().is_some_and(|open| now < self.opened + open.view().deaf_ms());
        for heard in HEARD.take() {
            let frame = self.frame;
            let local = |at: [f32; 2]| [at[0] / k - frame.x, at[1] / k - frame.y];
            let event = match heard {
                Heard::Moved(at) => Event::Moved(local(at)),
                Heard::Down(at) => Event::Down(local(at)),
                Heard::Up => Event::Up,
                Heard::Wheel(by) => Event::Wheel(by),
                Heard::Key(key) => Event::Key(key),
                Heard::Char(c) => Event::Char(c),
            };
            if deaf && !matches!(event, Event::Moved(_)) {
                continue;
            }
            self.give(event, &mut reply);
        }
        for key in self.pad_keys(now).into_iter().filter(|_| !deaf) {
            self.give(Event::Key(key), &mut reply);
        }
        if let Some(open) = &mut self.open {
            reply.redraw |= open.view().tick(now);
            // (It waited long enough.)
            reply.close |= matches!(open, Open::Ask(ask) if ask.answered.is_some());
        }
        if let Some(sound) = reply.sound {
            play(sound);
        }
        if let Some(Open::Rows(rows)) = &mut self.open {
            let events = std::mem::take(&mut rows.events);
            if !events.is_empty() {
                shared(|s| s.events.extend(events));
            }
        }
        if reply.close {
            self.close();
        } else if reply.redraw || !self.drawn {
            self.draw();
        }
    }

    fn give(&mut self, event: Event, all: &mut Reply) {
        let Some(open) = &mut self.open else { return };
        if all.close {
            return;
        }
        let r = open.view().event(event);
        all.redraw |= r.redraw;
        all.close |= r.close;
        all.sound = r.sound.or(all.sound);
        // (Dragged by the mouse: the next place it says is measured from the new one.)
        if r.redraw {
            let room = self.open_room();
            if let Some(open) = &mut self.open {
                self.frame = open.view().place(&self.fonts, room);
            }
        }
    }

    /// What the mods asked for since the last look.
    fn asked(&mut self, front: HWND, game_in_front: bool) {
        // A question waits until the player is in the game: unseen, it would be a no.
        let seen = game_in_front || (front == self.window && !front.is_invalid());
        let (dialog, close_dialog, list, close_list, ask, open_menu, close_menu) = shared(|s| {
            (
                if seen { s.dialog.take() } else { None },
                std::mem::take(&mut s.close_dialog),
                s.list.take(),
                std::mem::take(&mut s.close_list),
                s.ask.take(),
                std::mem::take(&mut s.open_menu),
                std::mem::take(&mut s.close_menu),
            )
        });
        let game = if game_in_front {
            front
        } else if picture_of(self.game).is_some() {
            self.game
        } else {
            main_window().unwrap_or(self.game)
        };
        if close_dialog && self.offer.is_some() {
            tracing::info!("toji ui: the question was taken away by its mod");
            self.end_offer(false);
        }
        if (close_dialog && matches!(self.open, Some(Open::Ask(_))))
            || (close_list && matches!(self.open, Some(Open::Rows(_))))
            || (close_menu && matches!(self.open, Some(Open::Menu(_))))
        {
            self.close();
        }
        if let Some(list) = list {
            if let Some(Open::Rows(rows)) = &mut self.open {
                rows.list = list;
                self.drawn = false;
            } else {
                let language = SOURCE.get().map(|s| (s.language)()).unwrap_or_default();
                self.show(Open::Rows(Rows::new(list, language)), game);
            }
        }
        if let (Some((title, longest)), Some(Open::Rows(rows))) = (ask, &mut self.open) {
            rows.ask(title, longest);
            self.drawn = false;
        }
        if let Some(dialog) = dialog {
            self.end_offer(true);
            let float = if dialog.free && !self.no_floats { Float::new(&self.device, true).ok() } else { None };
            let ask = Ask::new(dialog);
            match float {
                Some(float) => {
                    DIALOG_OPEN.store(true, Ordering::Release);
                    // (What is down now was not pressed for it.)
                    self.offer = Some(Offer { ask, float, since: self.now(), down: u8::MAX, drawn: false });
                    self.offer_ended = None;
                    input::keep_answers(true);
                    play(Sound::Open);
                }
                None => self.show(Open::Ask(ask.unfree()), game),
            }
        }
        if open_menu && self.open.is_none() {
            self.open_menu(game);
        }
    }

    /// Takes the question beside the game away. `give_up`: as if it had been answered by Esc.
    fn end_offer(&mut self, give_up: bool) {
        let Some(mut offer) = self.offer.take() else { return };
        DIALOG_OPEN.store(false, Ordering::Release);
        if give_up {
            offer.ask.give_up();
        }
        self.offer_ended = Some(self.now());
        play(Sound::Close);
    }

    /// The question beside the game: shows it and hears its keys.
    fn offer(&mut self, front: HWND, game_in_front: bool, now: u64) {
        if self.offer.is_none() {
            // The game must not take the key that answered for its own.
            if let Some(ended) = self.offer_ended {
                let still = answers_down(3, input::key, input::pad().buttons) != 0;
                if !still && now >= ended + 120 || now >= ended + LET_GO_MS {
                    input::keep_answers(false);
                    self.offer_ended = None;
                }
            }
            return;
        }
        let here = game_in_front && self.open.is_none() && self.leaving.is_none();
        input::keep_answers(here);
        let over = if here { picture_of(front) } else { None };
        let Some(offer) = &mut self.offer else { return };
        let Some(over) = over else {
            offer.float.hide();
            offer.down = u8::MAX;
            return;
        };
        let pad = input::pad();
        let by_pad = pad.buttons != 0 || pad.left.iter().chain(&pad.right).any(|v| v.unsigned_abs() > 12_000);
        let by_keys = [0x57, 0x41, 0x53, 0x44].into_iter().any(input::key);
        let was = offer.ask.pad;
        offer.ask.pad = !by_keys && (by_pad || was);
        let k = ((over.bottom - over.top) as f32 / 1080.0).clamp(0.6, 4.0) * aid();
        let room = [(over.right - over.left) as f32 / k, (over.bottom - over.top) as f32 / k];
        let again = !offer.drawn || was != offer.ask.pad || k != offer.float.scale;
        offer.float.scale = k;
        if let Err(e) = offer.float.show(&mut offer.ask, &self.fonts, over, room, k, again) {
            tracing::warn!("toji ui: the question could not be shown beside the game: {e}");
            if let Some(offer) = self.offer.take() {
                input::keep_answers(false);
                self.show(Open::Ask(offer.ask.unfree()), front);
            }
            return;
        }
        offer.drawn = true;
        let count = offer.ask.count();
        let down = answers_down(count, input::key, pad.buttons);
        let new = down & !offer.down;
        offer.down = down;
        if new == 0 || now < offer.since + offer.ask.deaf_ms() {
            return;
        }
        let i = new.trailing_zeros();
        let key = if i as usize + 1 == count { vk::ESC } else { 0x31 + i };
        offer.ask.event(Event::Key(key));
        self.end_offer(false);
    }

    /// The panel of a scene and the sign over somebody's head.
    fn floats(&mut self, front: HWND, game_in_front: bool) {
        if self.no_floats {
            return;
        }
        let game = if game_in_front { front } else { self.game };
        let own = front == self.window && !front.is_invalid();
        let panel = shared(|s| s.hud.clone()).filter(|(_, until)| Instant::now() < *until && game_in_front && self.open.is_none());
        let tips = shared(|s| s.tips.clone()).filter(|(_, until)| Instant::now() < *until && game_in_front && self.open.is_none());
        if tips.is_none()
            && let Some(t) = &mut self.tips
        {
            t.hide();
        }
        let marker = shared(|s| s.marker).filter(|(_, until)| Instant::now() < *until && (game_in_front || own));
        if panel.is_none()
            && let Some(p) = &mut self.panel
        {
            p.hide();
        }
        if marker.is_none()
            && let Some(m) = &mut self.marker
        {
            m.hide();
        }
        let guest = shared(|s| s.guest.clone()).filter(|(_, until)| Instant::now() < *until && game_in_front && self.open.is_none()).map(|(marks, _)| marks);
        if guest.is_none() && self.guest.take().is_some() {
            self.guests.iter_mut().flatten().for_each(|(window, _)| window.hide());
        }
        let toast = self.message(game_in_front || own);
        if panel.is_none() && tips.is_none() && marker.is_none() && toast.is_none() && guest.is_none() {
            return;
        }
        let Some(over) = picture_of(game) else { return };
        let k = ((over.bottom - over.top) as f32 / 1080.0).clamp(0.6, 4.0);
        let room = [(over.right - over.left) as f32 / k, (over.bottom - over.top) as f32 / k];
        // (What lies on the picture of another mod has its place and size from there.)
        let (plain, plain_room) = (k, room);
        let (k, room) = (k * aid(), room.map(|v| v / aid()));
        let done = (|| -> Result<()> {
            if let Some((hud, _)) = panel {
                let wanted = Panel::new(hud, crate::paint::hue());
                let again = wanted != self.shown;
                if again {
                    self.shown = wanted;
                }
                if self.panel.is_none() {
                    self.panel = Some(Float::new(&self.device, true)?);
                }
                let (Some(p), shown) = (&mut self.panel, &mut self.shown) else { return Ok(()) };
                p.show(shown, &self.fonts, over, room, k, again)?;
            }
            if let Some((tips, _)) = tips {
                let wanted = Tips::new(tips, crate::paint::hue());
                let again = !wanted.same(&self.tips_shown);
                if again {
                    self.tips_shown = wanted;
                }
                if self.tips.is_none() {
                    self.tips = Some(Float::new(&self.device, true)?);
                }
                let (Some(t), shown) = (&mut self.tips, &mut self.tips_shown) else { return Ok(()) };
                t.show(shown, &self.fonts, over, room, k, again)?;
            }
            if let Some(marks) = guest {
                self.guest(marks, over, plain_room, plain)?;
            }
            if let Some((at, _)) = marker {
                if self.marker.is_none() {
                    self.marker = Some(Float::new(&self.device, false)?);
                }
                let Some(m) = &mut self.marker else { return Ok(()) };
                m.show(&mut Marker { at }, &self.fonts, over, room, k, false)?;
            }
            if let Some(toast) = toast {
                let ends = Instant::now() + toast.lasts;
                if self.message.is_none() {
                    self.message = Some(Float::new(&self.device, true)?);
                }
                let Some(m) = &mut self.message else { return Ok(()) };
                let hearts = toast.hearts;
                m.slide(&mut Message::new(toast), hearts, &self.fonts, over, room, k)?;
                self.message_ends = Some((ends - std::time::Duration::from_millis(GOING_MS), false));
            }
            Ok(())
        })();
        if let Err(e) = done {
            self.failed += 1;
            tracing::warn!("toji ui: the panel could not be drawn: {e}");
            (self.panel, self.marker, self.message, self.message_ends) = (None, None, None, None); self.tips = None;
            (self.guests, self.guest) = (Default::default(), None);
            match Device::new() {
                Ok(device) if self.failed < 4 => self.device = device,
                _ => {
                    self.no_floats = true;
                    NO_FLOATS.store(true, Ordering::Release);
                }
            }
        }
    }

    /// Only what changed is drawn again, and only what moved is moved.
    fn guest(&mut self, marks: std::sync::Arc<Vec<crate::Mark>>, over: RECT, room: [f32; 2], k: f32) -> Result<()> {
        let hue = crate::paint::hue();
        let elsewhere = self.guest.as_ref().is_none_or(|(_, before, _)| *before != over);
        if !elsewhere && self.guest.as_ref().is_some_and(|(before, _, h)| std::sync::Arc::ptr_eq(before, &marks) && *h == hue) {
            return Ok(());
        }
        let mut used = [0; 2];
        for mut sheet in crate::guest::sheets(&marks, room, hue) {
            let kind = sheet.bare as usize;
            let (all, i) = (&mut self.guests[kind], used[kind]);
            used[kind] += 1;
            if i == all.len() {
                all.push((Float::new(&self.device, !sheet.bare)?, Sheet::default()));
            }
            let (window, shown) = &mut all[i];
            if window.seen && !elsewhere && *shown == sheet {
                continue;
            }
            let again = elsewhere || !sheet.same_picture(shown);
            window.show(&mut sheet, &self.fonts, over, room, k, again)?;
            *shown = sheet;
        }
        for (all, used) in self.guests.iter_mut().zip(used) {
            all[used..].iter_mut().for_each(|(window, _)| window.hide());
        }
        self.guest = Some((marks, over, hue));
        Ok(())
    }

    /// Has the message leave in time. Gives the next one, if it can be shown now.
    fn message(&mut self, there: bool) -> Option<crate::Toast> {
        let now = Instant::now();
        if there {
            self.seen_in_front = Some(now);
        }
        let there = still_there(self.seen_in_front, now);
        if let (Some((at, leaving)), Some(m)) = (self.message_ends, &mut self.message) {
            if !there || (leaving && now >= at) {
                m.hide();
                // (They would go on, unseen.)
                if let Some(old) = m.hearts.take() {
                    let _ = m.stage.panel.Children().and_then(|all| all.Remove(&old));
                }
                self.message_ends = None;
            } else if !leaving && now >= at {
                let _ = m.glide(false);
                self.message_ends = Some((now + std::time::Duration::from_millis(GOING_MS), true));
            }
        }
        // (What came while the game was not in front is old by the time it is again.)
        shared(|s| s.toast.take()).filter(|_| there)
    }

    fn open_menu(&mut self, game: HWND) {
        if let Some(&source) = SOURCE.get() {
            let mut menu = Menu::new(source);
            let first = !(source.is_introduced)();
            // (Who has seen it is not shown it again unasked.)
            self.invited = true;
            if first || !crate::intro::welcomed() {
                menu = menu.begun(first);
            }
            self.show(Open::Menu(menu), game);
        }
    }

    /// Puts a view in the place of what is open.
    fn show(&mut self, open: Open, game: HWND) {
        match self.open.replace(open) {
            // (Its mod has to know.)
            Some(Open::Rows(_)) => {
                LIST_OPEN.store(false, Ordering::Release);
                shared(|s| s.events.push_back(ListEvent::Closed));
            }
            Some(Open::Ask(mut ask)) => {
                ask.give_up();
                DIALOG_OPEN.store(false, Ordering::Release);
            }
            Some(Open::Menu(_)) | None => {}
        }
        self.leaving = None;
        self.drawn = false;
        (self.away, self.back) = (false, None);
        self.opened = self.now();
        self.pad = u16::MAX;
        self.game = game;
        HEARD.with_borrow_mut(Vec::clear);
        if game.is_invalid() || !self.cover() {
            tracing::warn!("toji ui: the game's window was not found");
            self.gone();
            return;
        }
        input::block(true);
        self.draw();
        // SAFETY: our own window; the mouse is let go from wherever the game kept it.
        unsafe {
            let _ = ClipCursor(None);
            let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(self.window);
            let _ = SetFocus(Some(self.window));
        }
        let menu = matches!(self.open, Some(Open::Menu(_)));
        if let Err(e) = self.stage.fade(true, if self.slowly { 900 } else if menu { MENU_COMES_MS } else { 170 }) {
            tracing::warn!("toji ui: {e}");
            let _ = self.stage.panel.SetOpacity(1.0);
        }
        play(Sound::Open);
    }

    /// Lies over the game's picture. False: there is none.
    fn cover(&mut self) -> bool {
        let Some(over) = picture_of(self.game) else { return false };
        if over != self.over {
            self.over = over;
            self.drawn = false;
            let (w, h) = (over.right - over.left, over.bottom - over.top);
            // SAFETY: our own window.
            unsafe {
                let _ = SetWindowPos(self.window, None, over.left, over.top, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
            }
        }
        true
    }

    fn draw(&mut self) {
        let (room, k) = (self.open_room(), self.open_scale());
        let Some(open) = &mut self.open else { return };
        let view = open.view();
        self.frame = view.place(&self.fonts, room);
        let done = self.stage.draw(view, &self.fonts, self.frame, k, room).and_then(|()| self.stage.move_to(self.frame, k));
        self.drawn = true;
        let Err(e) = done else {
            self.failed = 0;
            return;
        };
        // The graphics driver was restarted, perhaps: everything anew.
        self.failed += 1;
        tracing::warn!("toji ui: drawing failed ({e}), attempt {}", self.failed);
        self.drawn = false;
        let again = || {
            let device = Device::new().ok()?;
            Some((Stage::new(self.window, &device, true).ok()?, device))
        };
        match if self.failed < 4 { again() } else { None } {
            Some((stage, device)) => {
                (self.stage, self.device) = (stage, device);
                (self.panel, self.marker, self.message, self.message_ends) = (None, None, None, None); self.tips = None;
                (self.guests, self.guest) = (Default::default(), None);
                let _ = self.stage.panel.SetOpacity(1.0);
            }
            None => {
                READY.store(false, Ordering::Release);
                self.gone();
            }
        }
    }

    /// Another program may come to the front while something is open; back in the game, it goes on.
    fn keep_in_front(&mut self, front: HWND, game_in_front: bool) {
        // SAFETY: our own window, and a question about the game's.
        unsafe {
            if !IsWindow(Some(self.game)).as_bool() {
                self.gone();
                return;
            }
            if game_in_front && self.away {
                let now = self.now();
                let Some(since) = self.back else {
                    let _ = ShowWindow(self.window, SW_HIDE);
                    let _ = self.stage.panel.SetOpacity(0.0);
                    self.back = Some(now);
                    return;
                };
                if now < since + BACK_MS {
                    return;
                }
                (self.back, self.away) = (None, false);
                self.cover();
                let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                let _ = SetForegroundWindow(self.window);
                let _ = SetFocus(Some(self.window));
                let _ = ClipCursor(None);
                if self.stage.fade(true, MENU_COMES_MS).is_err() {
                    let _ = self.stage.panel.SetOpacity(1.0);
                }
            } else if game_in_front {
                self.cover();
                let _ = SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                let _ = SetForegroundWindow(self.window);
                let _ = ClipCursor(None);
            } else if front == self.window {
                // A click on it brings only our window. The game's has to come first, from behind the
                // others; ours follows as soon as it is there (above).
                if self.away {
                    let given = SetForegroundWindow(self.game).as_bool();
                    let _ = ShowWindow(self.window, SW_HIDE);
                    tracing::info!("toji ui: the game comes back to the front first ({given})");
                    return;
                }
                if !self.cover() {
                    self.gone();
                }
            } else if !front.is_invalid() {
                // It stays with the game's picture: above that, and behind whatever else is above the game.
                if IsIconic(self.game).as_bool() {
                    let _ = ShowWindow(self.window, SW_HIDE);
                } else if !self.away
                    && let Some(above) = GetWindow(self.game, GW_HWNDPREV).ok().filter(|w| !w.is_invalid() && *w != self.window)
                {
                    let _ = SetWindowPos(self.window, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                (self.away, self.back) = (true, None);
            }
        }
    }

    fn close(&mut self) {
        self.goes_ms = if matches!(self.open, Some(Open::Menu(_))) { 280 } else { 110 };
        match self.open.take() {
            Some(Open::Ask(ask)) => {
                DIALOG_OPEN.store(false, Ordering::Release);
                if ask.answered.is_none() {
                    tracing::info!("toji ui: the dialog was taken away by its mod");
                }
            }
            Some(Open::Rows(_)) => LIST_OPEN.store(false, Ordering::Release),
            Some(Open::Menu(_)) | None => {}
        }
        let _ = self.stage.fade(false, self.goes_ms);
        play(Sound::Close);
        self.leaving = Some(self.now());
    }

    /// Gives the game back what it had, once nothing is pressed any more.
    fn leave(&mut self, since: u64, now: u64) {
        let pressed = (1..0xFF).any(|k| !matches!(k, 0x90 | 0x91 | 0x14) && input::key(k)) || input::pad().buttons != 0;
        // (Until the window has faded, too.)
        if now < since + self.goes_ms + 10 || (pressed && now < since + LET_GO_MS) {
            return;
        }
        self.gone();
    }

    fn gone(&mut self) {
        if let Some(Open::Ask(mut ask)) = self.open.take() {
            ask.give_up();
        }
        self.leaving = None;
        DIALOG_OPEN.store(self.offer.is_some(), Ordering::Release);
        if LIST_OPEN.swap(false, Ordering::AcqRel) {
            shared(|s| s.events.push_back(ListEvent::Closed));
        }
        // SAFETY: our own window; the game's comes to the front only if ours was there.
        unsafe {
            let had = input::foreground() == self.window;
            if had {
                let _ = SetForegroundWindow(self.game);
            }
            let _ = ShowWindow(self.window, SW_HIDE);
        }
        input::block(false);
    }

    /// The pad's buttons as keys, those held for moving on again and again.
    fn pad_keys(&mut self, now: u64) -> Vec<u32> {
        let keys: [(u16, u32); 9] = [
            (0x0001, vk::UP),
            (0x0002, vk::DOWN),
            (0x0004, vk::LEFT),
            (0x0008, vk::RIGHT),
            (0x1000, vk::ENTER),
            (0x2000, vk::ESC),
            (0x0100, vk::PAGE_UP),
            (0x0200, vk::PAGE_DOWN),
            (0x0010, crate::menu_key()),
        ];
        const HELD: u16 = 0x000F;
        let pad = input::pad();
        let mut buttons = pad.buttons;
        const FAR: i16 = 18_000;
        buttons |= u16::from(pad.left[1] > FAR) | u16::from(pad.left[1] < -FAR) << 1;
        buttons |= u16::from(pad.left[0] < -FAR) << 2 | u16::from(pad.left[0] > FAR) << 3;
        let mut new = buttons & !self.pad;
        if buttons != self.pad {
            self.pad_since = now + 380;
        } else if buttons & HELD != 0 && now >= self.pad_since {
            self.pad_since = now + 90;
            new = buttons & HELD;
        }
        self.pad = buttons;
        keys.iter().filter(|(b, _)| new & b != 0).map(|&(_, k)| k).collect()
    }
}

/// Width by height of the picture last seen (`f32` bits).
static ASPECT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn aspect() -> f32 {
    match ASPECT.load(std::sync::atomic::Ordering::Relaxed) {
        0 => 16.0 / 9.0,
        bits => f32::from_bits(bits),
    }
}

/// The largest window of this process that is seen, without ours.
fn main_window() -> Option<HWND> {
    unsafe extern "system" fn look(window: HWND, best: LPARAM) -> BOOL {
        // SAFETY: `best` is the local below; the rest are questions about the window.
        unsafe {
            let best = &mut *(best.0 as *mut (i64, HWND));
            let mut name = [0u16; 32];
            let n = GetClassNameW(window, &mut name) as usize;
            let mut r = RECT::default();
            if input::is_ours(window)
                && IsWindowVisible(window).as_bool()
                && !String::from_utf16_lossy(&name[..n]).starts_with("Toji")
                && GetClientRect(window, &mut r).is_ok()
                && r.right as i64 * r.bottom as i64 > best.0
            {
                *best = (r.right as i64 * r.bottom as i64, window);
            }
        }
        true.into()
    }
    let mut best = (0i64, HWND::default());
    // SAFETY: the callback only runs during the call.
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut best as isize)) };
    (best.0 > 0).then_some(best.1)
}

/// Where the picture of the game's window lies on the desktop.
fn picture_of(game: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    let mut at = POINT::default();
    // SAFETY: questions about the game's window.
    let there = unsafe { GetClientRect(game, &mut r).is_ok() && r.right >= 200 && r.bottom >= 200 && ClientToScreen(game, &mut at).as_bool() };
    if there {
        ASPECT.store((r.right as f32 / r.bottom as f32).to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
    there.then_some(RECT { left: at.x, top: at.y, right: at.x + r.right, bottom: at.y + r.bottom })
}

// ------------------------------------------------------------------ pictures of it, for looking at

pub(crate) fn draw_to_file(sample: Sample, k: f32, path: &std::path::Path) -> Result<()> {
    let mut open = match sample {
        Sample::Hud(hud) => {
            let (mut panel, mut marker) = (Panel::new(hud, 0), Marker { at: [0.5, 0.5] });
            view_to_file(&mut panel, k, path)?;
            return view_to_file(&mut marker, k, &path.with_extension("sinal.bmp"));
        }
        Sample::Tips(tips) => return view_to_file(&mut Tips::new(tips, 0), k, path),
        Sample::Toast(toast) => return view_to_file(&mut Message::new(toast), k, path),
        Sample::Guest(marks) => {
            for (i, mut sheet) in crate::guest::sheets(&marks, [1920.0, 1080.0], crate::paint::hue()).into_iter().enumerate() {
                view_to_file(&mut sheet, k, &path.with_extension(format!("{}.bmp", i + 1)))?;
            }
            return Ok(());
        }
        Sample::Menu(source, keys) => {
            let mut menu = Menu::new(source);
            for key in keys {
                // (From 0x10000 on it is a place for the mouse: x * 0x10000 + y.)
                menu.event(if key < 0x10000 { Event::Key(key) } else { Event::Moved([(key >> 16) as f32, (key & 0xFFFF) as f32]) });
            }
            Open::Menu(menu)
        }
        Sample::Intro(source, first, keys, after) => {
            let mut menu = Menu::new(source).begun(first);
            menu.tick(1);
            let mut at = [-1.0; 2];
            for key in keys {
                // (A place for the mouse as above; the same one again is a click.)
                let place = [(key >> 16) as f32, (key & 0xFFFF) as f32];
                menu.event(match key {
                    0..0x10000 => Event::Key(key),
                    _ if place == at => Event::Down(place),
                    _ => Event::Moved(place),
                });
                at = place;
                menu.tick(1);
                menu.tick(1 + after);
                view_to_file(&mut menu, k, path)?;
            }
            menu.tick(1 + after);
            Open::Menu(menu)
        }
        Sample::Dialog(dialog) => Open::Ask(Ask::new(dialog)),
        Sample::List(list, ask) => {
            let mut rows = Rows::new(list, crate::Language::Portuguese);
            if let Some(title) = ask {
                rows.ask(title, 28);
            }
            Open::Rows(rows)
        }
    };
    view_to_file(open.view(), k, path)
}

fn view_to_file(view: &mut dyn View, k: f32, path: &std::path::Path) -> Result<()> {
    let device = Device::new()?;
    let fonts = Fonts::new()?;
    let frame = view.place(&fonts, [1920.0, 1080.0]);
    let beside = view.around();
    let (w, h) = (((frame.w + 2.0 * beside) * k).ceil() as u32, (frame.h * k).ceil() as u32);
    // SAFETY: a picture of our own, and a copy the processor may read.
    unsafe {
        let dc = device.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U { width: w, height: h };
        let kind = |options| D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: options,
            ..Default::default()
        };
        let picture = dc.CreateBitmap(size, None, 0, &kind(D2D1_BITMAP_OPTIONS_TARGET))?;
        dc.SetTarget(&picture);
        // (Twice: what is seen first tells the second where things lie.)
        for _ in 0..2 {
            dc.BeginDraw();
            prepare(&dc, [beside * k, 0.0], k);
            // In place of the game.
            let (shade, much) = (SHADE.0, (SHADE.1 * view.solid()).min(1.0));
            let mix = |game: f32, i: usize| game * (1.0 - much) + shade[i] as f32 / 255.0 * much;
            dc.Clear(Some(&D2D1_COLOR_F { r: mix(0.32, 0), g: mix(0.34, 1), b: mix(0.40, 2), a: 1.0 }));
            view.draw(&Painter { dc: &dc, fonts: &fonts });
            dc.EndDraw(None, None)?;
        }
        let copy = dc.CreateBitmap(size, None, 0, &kind(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW))?;
        copy.CopyFromBitmap(None, &picture, None)?;
        let map = copy.Map(D2D1_MAP_OPTIONS_READ)?;
        let mut out = Vec::with_capacity(54 + (w * h * 4) as usize);
        out.extend(b"BM");
        out.extend((54 + w * h * 4).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(54u32.to_le_bytes());
        out.extend(40u32.to_le_bytes());
        out.extend((w as i32).to_le_bytes());
        out.extend((-(h as i32)).to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend([0u8; 24]);
        for y in 0..h {
            out.extend(std::slice::from_raw_parts(map.bits.add((y * map.pitch) as usize), (w * 4) as usize));
        }
        copy.Unmap()?;
        std::fs::write(path, out).map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))
    }
}
