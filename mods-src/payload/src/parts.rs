//! The mods that used to be DLLs of their own and are now linked into this one, the native
//! bridge that starts everything in Tequila's Native Rendering, and the shared log files.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use tracing_subscriber::fmt::MakeWriter;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};

struct Part {
    /// The DLL it used to be. The start list still uses these names.
    dll: &'static str,
    init: fn(usize, u32),
    begun: AtomicBool,
}

const fn part(dll: &'static str, init: fn(usize, u32)) -> Part {
    Part { dll, init, begun: AtomicBool::new(false) }
}

/// In the order in which the separate DLLs were started.
static PARTS: [Part; 4] = [
    part("car_wardrobe.dll", |base, tls| {
        car_wardrobe::bbc_mod_init(base, tls);
    }),
    part("lucia_emotes.dll", |base, tls| {
        lucia_emotes::bbc_mod_init(base, tls);
        lucia_emotes::rest_while(bbc_mods::ostim::busy);
        lucia_emotes::quiet_while(intimacy::asks);
        intimacy::emotes::connect(lucia_emotes::playing_slot, lucia_emotes::wheel_open);
    }),
    part("vi_body.dll", |base, tls| vi_body::bbc_mod_init(base, tls)),
    part(FRAME, |base, tls| unsafe { toji_frame_init(base, tls) }),
];

/// Of BBCVIHook (`native\frame_close.cpp`). It must come after every mod that hooks the script lock.
const FRAME: &str = "zz_BBCVIFrame.dll";

unsafe extern "C" {
    fn toji_frame_init(base: usize, tls_index: u32);
}

fn begin(part: &Part, base: usize, tls_index: u32) {
    if !part.begun.swap(true, Ordering::AcqRel) {
        (part.init)(base, tls_index);
    }
}

/// Starts every part whose old DLL is neither loaded nor next to this one: a mod hooked twice
/// would be worse than an old version of it.
pub fn init_all(base: usize, tls_index: u32) {
    let folder = own_folder();
    // (Here the loader starts TOJIHook.dll later, and FRAME does nothing before it.)
    for part in PARTS.iter().filter(|p| p.dll != FRAME) {
        let wide: Vec<u16> = part.dll.encode_utf16().chain([0]).collect();
        let loaded = !unsafe { GetModuleHandleW(wide.as_ptr()) }.is_null();
        if loaded || folder.as_ref().is_some_and(|f| f.join(part.dll).is_file()) {
            tracing::warn!("{} is still installed as a DLL: the built-in one stays off", part.dll);
            continue;
        }
        begin(part, base, tls_index);
    }
}

/// Whether this DLL's earlier form, `bbc_mods.dll`, is in the program too.
pub fn old_core_loaded() -> bool {
    let name: Vec<u16> = "bbc_mods.dll".encode_utf16().chain([0]).collect();
    !unsafe { GetModuleHandleW(name.as_ptr()) }.is_null()
}

fn own_folder() -> Option<std::path::PathBuf> {
    let name: Vec<u16> = "TOJI.dll".encode_utf16().chain([0]).collect();
    let mut buf = [0u16; 1024];
    let n = unsafe {
        let module = GetModuleHandleW(name.as_ptr());
        if module.is_null() {
            return None;
        }
        GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32)
    } as usize;
    (n > 0 && n < buf.len())
        .then(|| Path::new(&String::from_utf16_lossy(&buf[..n])).parent().map(Path::to_path_buf))?
}

// ------------------------------------------------------------------ the native bridge

#[cfg(not(test))]
unsafe extern "C" {
    /// `native\bridge.cpp`: 1 when it will start the mods at the game's entry.
    fn toji_bridge_attach(module: *mut c_void) -> i32;
    fn toji_bridge_waits() -> i32;
}

/// Whether the bridge has yet to start everything: until then nobody else does.
pub fn bridge_waits() -> bool {
    #[cfg(not(test))]
    return unsafe { toji_bridge_waits() } != 0;
    #[cfg(test)]
    false
}

/// # Safety
/// Only from `DllMain`, with this DLL's own handle.
pub unsafe fn bridge_attach(module: HMODULE) -> bool {
    #[cfg(not(test))]
    return unsafe { toji_bridge_attach(module as *mut c_void) } != 0;
    #[cfg(test)]
    {
        let _ = module;
        false
    }
}

/// Called by the bridge for the first name of its list.
#[unsafe(no_mangle)]
extern "C" fn toji_begin_core(base: usize, tls_index: u32) {
    crate::core_init(base, tls_index);
}

/// Called by the bridge for a name that is not a loaded DLL. 0: it is no part of this one.
///
/// # Safety
/// `name` must be a terminated UTF-16 string.
#[unsafe(no_mangle)]
unsafe extern "C" fn toji_begin_part(name: *const u16, base: usize, tls_index: u32) -> i32 {
    let mut len = 0;
    while unsafe { *name.add(len) } != 0 {
        len += 1;
    }
    let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, len) });
    let Some(part) = find(&name) else { return 0 };
    begin(part, base, tls_index);
    1
}

fn find(name: &str) -> Option<&'static Part> {
    PARTS.iter().find(|p| p.dll.eq_ignore_ascii_case(name))
}

// ------------------------------------------------------------------ the logs

/// One subscriber for the whole DLL, but the files the separate DLLs had.
pub struct Logs {
    core: Mutex<File>,
    body: Option<Mutex<File>>,
}

#[derive(Debug, PartialEq)]
enum Log {
    Core,
    Body,
}

fn log_of(target: &str) -> Log {
    match target.split("::").next().unwrap_or_default() {
        "vi_body" | "body_core" => Log::Body,
        _ => Log::Core,
    }
}

impl Logs {
    /// Without `full`, the few lines left all go to `toji.log`.
    pub fn open(folder: &Path, full: bool) -> Option<Self> {
        let open = |name: &str| {
            let file = OpenOptions::new().create(true).write(true).truncate(true).open(folder.join(name));
            file.ok().map(Mutex::new)
        };
        Some(Self {
            core: open("toji.log")?,
            body: if full { open("vi-body.log") } else { None },
        })
    }

    /// A line that is always written, whatever the level is.
    pub fn note(&self, line: &str) {
        let _ = writeln!(self.core.lock().unwrap_or_else(|e| e.into_inner()), "{line}");
    }
}

pub struct LogWriter<'a>(MutexGuard<'a, File>);

impl Write for LogWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl<'a> MakeWriter<'a> for Logs {
    type Writer = LogWriter<'a>;

    fn make_writer(&'a self) -> LogWriter<'a> {
        LogWriter(self.core.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn make_writer_for(&'a self, meta: &tracing::Metadata<'_>) -> LogWriter<'a> {
        let file = match log_of(meta.target()) {
            Log::Core => None,
            Log::Body => self.body.as_ref(),
        };
        LogWriter(file.unwrap_or(&self.core).lock().unwrap_or_else(|e| e.into_inner()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_found_by_their_old_dll_name() {
        assert!(find("VI_Body.dll").is_some());
        assert!(find("vi_body").is_none());
        // The radio is no longer part of the set.
        assert!(find("custom_radio.dll").is_none());
        assert!(find("TOJIHook.dll").is_none());
        assert!(find("TOJI.dll").is_none());
    }

    #[test]
    fn each_part_keeps_its_log() {
        assert_eq!(log_of("vi_body::live_preview::native"), Log::Body);
        assert_eq!(log_of("intimacy::pester"), Log::Core);
        assert_eq!(log_of("bbc_mods"), Log::Core);

        let folder = std::env::temp_dir().join(format!("toji-logs-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Logs::open(&folder, true).unwrap())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "vi_body::x", "from the body");
            tracing::info!("from the core");
        });
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        for (name, text) in [
            ("vi-body.log", "from the body"),
            ("toji.log", "from the core"),
        ] {
            let log = read(name);
            assert!(log.contains(text), "{name}: {log}");
            assert_eq!(log.lines().count(), 1, "{name}: {log}");
        }
        std::fs::remove_file(folder.join("vi-body.log")).unwrap();
        let quiet = tracing_subscriber::fmt().with_ansi(false).with_writer(Logs::open(&folder, false).unwrap()).finish();
        tracing::subscriber::with_default(quiet, || tracing::warn!(target: "vi_body::x", "a warning"));
        assert!(!folder.join("vi-body.log").exists() && read("toji.log").contains("a warning"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
