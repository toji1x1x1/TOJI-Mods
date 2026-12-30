//! Tells when the official page of TOJI Mods has a newer version. It asks only which one is the
//! latest: nothing is downloaded or installed, and nothing about the player or the game is sent.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use bbc_mods::lang::tr;
use bbc_mods::switches;
use toji_ui::{Item, Kind};
use windows_sys::Win32::Networking::WinHttp::*;

pub const TELL: &str = "toji.update_notice";
pub const CHECK: &str = "toji.update_check";

const HOST: &str = "github.com";
const LATEST: &str = "/toji1x1x1/TOJI-Mods/releases/latest";
const TAG: &str = "/toji1x1x1/TOJI-Mods/releases/tag/";

static WANTED: AtomicBool = AtomicBool::new(true);

const NOTHING: u8 = 0;
const ASKING: u8 = 1;
const CURRENT: u8 = 2;
const NEWER: u8 = 3;
const FAILED: u8 = 4;
static KNOWN: AtomicU8 = AtomicU8::new(NOTHING);
static NAME: Mutex<String> = Mutex::new(String::new());

pub fn register(group: &'static str) {
    switches::register(switches::Switch {
        group,
        key: TELL,
        label: "Tell Me About New Versions",
        help: "When you enter the game, looks at the official page of TOJI Mods and tells you if there is a newer version. Nothing is installed by itself.",
        get: || WANTED.load(Ordering::Relaxed),
        set: |on| WANTED.store(on, Ordering::Relaxed),
    });
}

/// The row with the button.
pub fn row() -> Item {
    let text = match KNOWN.load(Ordering::Acquire) {
        ASKING => tr("Checking...").into_owned(),
        CURRENT => tr("Up to date").into_owned(),
        FAILED => tr("No answer, try again").into_owned(),
        NEWER => format!("{} {}", tr("View version"), name()),
        _ => tr("Check now").into_owned(),
    };
    Item {
        key: CHECK.to_owned(),
        label: tr("Check for Updates").into_owned(),
        help: tr("Looks at the official page of TOJI Mods on GitHub. If there is a newer version, the button opens its page.").into_owned(),
        note: None,
        kind: Kind::Button(text),
    }
}

pub fn pressed() {
    if KNOWN.load(Ordering::Acquire) == NEWER { open_page() } else { ask() }
}

fn name() -> String {
    NAME.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The numbers of "1.7.1.2" or "v1.7.1"; None if it is anything else.
fn numbers(version: &str) -> Option<[u32; 4]> {
    let mut all = [0; 4];
    let parts: Vec<&str> = version.trim().trim_start_matches('v').split('.').collect();
    if !(2..=4).contains(&parts.len()) {
        return None;
    }
    for (to, part) in all.iter_mut().zip(parts) {
        *to = part.parse().ok()?;
    }
    Some(all)
}

/// The version in the address the page of the latest one leads to.
fn version_in(address: &str) -> Option<&str> {
    let at = address.trim().strip_prefix("https://").and_then(|a| a.strip_prefix(HOST)).unwrap_or(address.trim());
    let version = at.strip_prefix(TAG)?.trim_start_matches('v');
    numbers(version).map(|_| version)
}

fn ask() {
    if KNOWN.swap(ASKING, Ordering::AcqRel) == ASKING {
        return;
    }
    let begun = std::thread::Builder::new().name("toji-updates".into()).spawn(|| {
        let latest = for_a_test().or_else(|| version_in(&latest_address()?).map(str::to_owned));
        let known = match latest.as_deref().and_then(numbers) {
            None => FAILED,
            Some(new) if Some(new) > numbers(toji_ui::VERSION) => NEWER,
            Some(_) => CURRENT,
        };
        tracing::info!("toji updates: latest={latest:?}, this one={}, result={known}", toji_ui::VERSION);
        *NAME.lock().unwrap_or_else(|e| e.into_inner()) = latest.unwrap_or_default();
        KNOWN.store(known, Ordering::Release);
    });
    if begun.is_err() {
        KNOWN.store(FAILED, Ordering::Release);
    }
}

/// Only in builds for looking for bugs: a file may name a version, for one start.
fn for_a_test() -> Option<String> {
    if !cfg!(feature = "full-log") || cfg!(test) {
        return None;
    }
    let file = switches::resolved_ini_path()?.with_file_name("toji-update-test.txt");
    let text = std::fs::read_to_string(&file).ok()?;
    let _ = std::fs::remove_file(file);
    Some(text.trim().to_owned()).filter(|t| numbers(t).is_some())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn of(raw: *mut core::ffi::c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: it is ours and closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Where the page of the latest version leads to. It is not followed.
fn latest_address() -> Option<String> {
    let (agent, host, verb, path) = (wide("TOJI-Mods"), wide(HOST), wide("HEAD"), wide(LATEST));
    // SAFETY: the texts end in zero and outlive the calls; the handles are closed by their owners.
    unsafe {
        let session = Handle::of(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0))?;
        WinHttpSetTimeouts(session.0, 8_000, 8_000, 8_000, 8_000);
        let connection = Handle::of(WinHttpConnect(session.0, host.as_ptr(), 443, 0))?;
        let request = Handle::of(WinHttpOpenRequest(
            connection.0, verb.as_ptr(), path.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE,
        ))?;
        let stay: u32 = WINHTTP_DISABLE_REDIRECTS;
        if WinHttpSetOption(request.0, WINHTTP_OPTION_DISABLE_FEATURE, (&raw const stay).cast(), 4) == 0
            || WinHttpSendRequest(request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        let mut text = [0u16; 512];
        let mut size = size_of_val(&text) as u32;
        if WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, std::ptr::null(), text.as_mut_ptr().cast(), &mut size, std::ptr::null_mut()) == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&text[..(size as usize / 2).min(text.len())]))
    }
}

fn open_page() {
    std::thread::spawn(|| {
        let (verb, page) = (wide("open"), wide(&format!("https://{HOST}{LATEST}")));
        // SAFETY: both end in zero; the address is always the same.
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), page.as_ptr(), std::ptr::null(), std::ptr::null(), 1);
        }
    });
}

/// So long after the player is in the open world.
const AFTER_MS: u64 = 9_000;

/// Each script frame. `there`: whether the player is in the open world and through the first pages.
pub fn on_frame(there: impl FnOnce() -> bool, now: u64) {
    static DONE: AtomicBool = AtomicBool::new(false);
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static SINCE: AtomicU64 = AtomicU64::new(0);
    static ASKED: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) || now < NEXT.load(Ordering::Relaxed) {
        return;
    }
    NEXT.store(now + 500, Ordering::Relaxed);
    if !WANTED.load(Ordering::Relaxed) || !there() {
        SINCE.store(0, Ordering::Relaxed);
        return;
    }
    let since = match SINCE.load(Ordering::Relaxed) {
        0 => {
            SINCE.store(now, Ordering::Relaxed);
            now
        }
        since => since,
    };
    if !ASKED.swap(true, Ordering::Relaxed) {
        ask();
    }
    if now - since < AFTER_MS || KNOWN.load(Ordering::Acquire) == ASKING {
        return;
    }
    if KNOWN.load(Ordering::Acquire) == NEWER {
        let text = format!("{} {}. {}", tr("There is a new version:"), name(), tr("To download it, open this mod's menu, tab Mod Configs."));
        if !toji_ui::show_toast("TOJI MODS", &text, 9.0, false) {
            return;
        }
    }
    DONE.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_of_four_numbers_is_newer_than_its_three() {
        assert!(numbers("1.7.1.1") > numbers("v1.7.1") && numbers("1.7.10") > numbers("1.7.9.9") && numbers("1.8") > numbers("1.7.9"));
        assert_eq!(numbers("1.7.1"), numbers("1.7.1.0"));
        assert!(numbers("latest").is_none() && numbers("1").is_none() && numbers("1.2.3.4.5").is_none());
        assert!(numbers(toji_ui::VERSION).is_some());
    }

    #[test]
    fn only_our_own_page_names_a_version() {
        assert_eq!(version_in("https://github.com/toji1x1x1/TOJI-Mods/releases/tag/v1.7.1.1"), Some("1.7.1.1"));
        assert_eq!(version_in("/toji1x1x1/TOJI-Mods/releases/tag/v1.7.1"), Some("1.7.1"));
        assert_eq!(version_in("https://github.com/other/TOJI-Mods/releases/tag/v9.9.9"), None);
        assert_eq!(version_in("https://github.com/toji1x1x1/TOJI-Mods/releases"), None);
        assert_eq!(version_in("https://github.com/toji1x1x1/TOJI-Mods/releases/tag/v1.7.1<b>"), None);
    }

    /// Asks the real page: cargo test the_real_page -- --ignored --nocapture
    #[test]
    #[ignore]
    fn the_real_page_answers() {
        let address = latest_address().unwrap();
        println!("{address}");
        assert!(version_in(&address).is_some(), "{address}");
    }
}