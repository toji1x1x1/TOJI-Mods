//! Read-only story/ownership checks for automatic approaches on 1.0.2.1.
//! Mirrors BBCVIHook's mission.h, world.cpp, index.inc and native Context ABI.
//! Keep this local to automatic offers. Manual interactions have their own rules.
use crate::rva::{self, EntityRef16};
use std::sync::OnceLock;
use windows_sys::Win32::System::{
    Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess,
};

const STAMP: u32 = 0x6af783d4;
/// The Xbox title's, and that of the same code as Tequila's Native Rendering lays it out (with two sections more).
const IMAGE_SIZES: [u32; 2] = [0xb06d000, 0xb073000];
const STORY_FLAG: usize = 0x9e40e38;
/// The scripts have a second one beside it, set by the function next to the other's. Which of the
/// two a mission sets is not known for certain, so either keeps everybody away.
const EVENT_FLAG: usize = 0x98f84a8;
const MISSION: usize = 0x3c0d820;
const OWNER: usize = 0x3c0a820;
const SIGNATURES: &[(usize, &[u8])] = &[
    (
        0x3e95de0,
        &[
            56, 13, 82, 176, 250, 5, 116, 6, 136, 13, 74, 176, 250, 5, 195,
        ],
    ),
    (0x3e95dd0, &[136, 13, 210, 38, 166, 5, 195]),
    (
        rva::RVA_ENTITY_TO_REF16,
        &[
            65, 86, 86, 87, 83, 72, 131, 236, 56, 197, 248, 87, 192, 72, 137, 214,
        ],
    ),
    (
        MISSION,
        &[
            86, 87, 72, 131, 236, 56, 131, 121, 16, 0, 72, 137, 206, 120, 60, 72,
        ],
    ),
    (MISSION + 80, &0xB24B442EEC7E6F09u64.to_le_bytes()),
    (
        OWNER,
        &[
            86, 87, 72, 131, 236, 56, 131, 121, 16, 0, 72, 137, 206, 120, 59, 72,
        ],
    ),
    (OWNER + 79, &0x5B4D4934A2E49B9Eu64.to_le_bytes()),
];

fn read(base: usize, offset: usize, out: &mut [u8]) -> bool {
    let Some(addr) = base.checked_add(offset) else {
        return false;
    };
    let mut copied = 0;
    unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            addr as _,
            out.as_mut_ptr().cast(),
            out.len(),
            &mut copied,
        ) != 0
            && copied == out.len()
    }
}

fn layout_matches(mut get: impl FnMut(usize, &mut [u8]) -> bool) -> bool {
    let mut word = [0u8; 4];
    if !get(0x3c, &mut word) {
        return false;
    }
    let pe = u32::from_le_bytes(word) as usize;
    if !(0x40..=0x1000).contains(&pe)
        || !get(pe, &mut word)
        || &word != b"PE\0\0"
        || !get(pe + 8, &mut word)
        || u32::from_le_bytes(word) != STAMP
        || !get(pe + 0x50, &mut word)
        || !IMAGE_SIZES.contains(&u32::from_le_bytes(word))
    {
        return false;
    }
    SIGNATURES.iter().all(|&(offset, signature)| {
        let mut buf = [0; 16];
        let bytes = &mut buf[..signature.len()];
        get(offset, bytes) && bytes == signature
    })
}

fn story_clear(story: Option<u8>, event: Option<u8>) -> bool {
    story == Some(0) && event == Some(0)
}

pub(super) fn free_roam() -> bool {
    static VERIFIED: OnceLock<usize> = OnceLock::new();
    let base = rva::base();
    if base == 0 {
        return false;
    }
    let verified = VERIFIED.get_or_init(|| {
        if layout_matches(|offset, dst| {
            (offset < 0x2000 || rva::is_committed_exec(base + offset, dst.len()))
                && read(base, offset, dst)
        }) {
            tracing::info!("intimacy/ambient: verified story and actor checks");
            base
        } else {
            tracing::warn!("intimacy/ambient: unknown game layout, automatic offers disabled");
            0
        }
    });
    if *verified != base {
        return false;
    }
    let flag = |at| {
        let mut byte = [0xff];
        read(base, at, &mut byte).then_some(byte[0])
    };
    let (story, event) = (flag(STORY_FLAG), flag(EVENT_FLAG));
    let clear = story_clear(story, event);
    static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
    let now = u32::from(story.unwrap_or(0xff)) << 8 | u32::from(event.unwrap_or(0xff));
    if LAST.swap(now, std::sync::atomic::Ordering::Relaxed) != now {
        tracing::info!("intimacy/ambient: free roam={clear} story_flag={story:?} event_flag={event:?}");
    }
    clear
}

#[repr(C, align(32))]
struct Slots([u64; 64]);
#[repr(C, align(32))]
struct Context {
    args: *mut u64,
    result: *mut u64,
    count: i32,
    reserved: [u32; 59],
}

// Both queries consume a 128-bit entity ref and return one scalar. Sentinel
// output makes an unwritten result fail closed even if the native returns early.
unsafe fn query_locked(at: usize, id: EntityRef16) -> u32 {
    let mut args = Slots([0; 64]);
    args.0[..2].copy_from_slice(&id.0);
    let mut result = Slots([0; 64]);
    result.0[0] = u64::MAX;
    let mut context = Context {
        args: args.0.as_mut_ptr(),
        result: result.0.as_mut_ptr(),
        count: 2,
        reserved: [0; 59],
    };
    let query: unsafe extern "system" fn(*mut Context) = unsafe { std::mem::transmute(at) };
    unsafe { query(&mut context) };
    result.0[0] as u32
}

fn unowned(id: EntityRef16, mut query: impl FnMut(usize) -> u32) -> bool {
    id.0.iter()
        .all(|&x| x != 0 && x as u32 != u32::MAX && (x >> 32) as u32 != u32::MAX)
        && query(MISSION) as u8 == 0
        && query(OWNER) == 0
}

/// Script thread only, with the native lock held and the pool handle checked.
pub(super) unsafe fn unowned_locked(ped: usize) -> bool {
    let base = rva::base();
    // Match BBCVIHook's enumeration mode (0) for existing world entities.
    let convert: unsafe extern "system" fn(usize, *mut EntityRef16, u32) =
        unsafe { std::mem::transmute(base + rva::RVA_ENTITY_TO_REF16) };
    let mut id = EntityRef16::default();
    unsafe { convert(ped, &mut id, 0) };
    unowned(id, |offset| unsafe { query_locked(base + offset, id) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_unknown_or_unreadable_story_flag_blocks_offers() {
        assert!(story_clear(Some(0), Some(0)));
        assert!(!story_clear(None, Some(0)) && !story_clear(Some(0), None));
        for flag in 1..=255 {
            assert!(!story_clear(Some(flag), Some(0)) && !story_clear(Some(0), Some(flag)));
        }
    }

    #[test]
    fn rejects_invalid_refs_missions_and_owners() {
        for id in [[0, 0], [0, 1], [1, 0], [1, u64::MAX], [u32::MAX as u64, 1]] {
            assert!(!unowned(EntityRef16(id), |_| unreachable!()));
        }
        for (mission, owner, ok) in [
            (0, 0, true),
            (1, 0, false),
            (0, 74, false),
            (255, 0, false),
            (0, u32::MAX, false),
        ] {
            assert_eq!(
                unowned(EntityRef16([1, 2]), |rva| if rva == MISSION {
                    mission
                } else {
                    owner
                }),
                ok
            );
        }
    }

    #[test]
    fn native_query_passes_both_words_and_rejects_no_result() {
        unsafe extern "system" fn mock(ctx: *mut Context) {
            let ctx = unsafe { &mut *ctx };
            if ctx.count == 2 && unsafe { *ctx.args == 17 && *ctx.args.add(1) == 23 } {
                unsafe { *ctx.result = 0 };
            }
        }
        assert_eq!(size_of::<Context>(), 256);
        let at = mock as *const () as usize;
        assert_eq!(unsafe { query_locked(at, EntityRef16([17, 23])) }, 0);
        assert_eq!(unsafe { query_locked(at, EntityRef16([17, 24])) }, u32::MAX);
    }

    #[test]
    #[ignore = "requires VISF_TEST_GAME pointing to the installed game"]
    fn verified_ambient_layout_matches_game() {
        let folder = std::path::PathBuf::from(std::env::var_os("VISF_TEST_GAME").unwrap());
        let file = std::fs::read(folder.join("game_scarlett_master.exe")).or_else(|_| std::fs::read(folder.join("tequila.exe"))).unwrap();
        let word = |i: usize| u32::from_le_bytes(file[i..i + 4].try_into().unwrap()) as usize;
        let short = |i: usize| u16::from_le_bytes(file[i..i + 2].try_into().unwrap()) as usize;
        let pe = word(0x3c);
        let section = pe + 24 + short(pe + 20);
        assert_eq!(&file[section..section + 5], b".text");
        let check = |omit: Option<usize>| {
            layout_matches(|rva, dst| {
                if Some(rva) == omit {
                    return false;
                }
                let i = if rva < 0x2000 {
                    rva
                } else {
                    rva - word(section + 12) + word(section + 20)
                };
                dst.copy_from_slice(&file[i..i + dst.len()]);
                true
            })
        };
        assert!(check(None));
        for (rva, _) in SIGNATURES {
            assert!(!check(Some(*rva)));
        }
        assert!((0..short(pe + 6)).any(|idx| {
            let sec = section + idx * 40;
            &file[sec..sec + 5] == b".data"
                && (word(sec + 12)..word(sec + 12) + word(sec + 8)).contains(&STORY_FLAG)
        }));
        let disp = u32::from_le_bytes(SIGNATURES[1].1[2..6].try_into().unwrap());
        assert_eq!(SIGNATURES[1].0 + 6 + disp as usize, EVENT_FLAG);
        for (start, len, off) in [(0usize, 6usize, 2usize), (8, 6, 10)] {
            let disp = u32::from_le_bytes(SIGNATURES[0].1[off..off + 4].try_into().unwrap());
            assert_eq!(SIGNATURES[0].0 + start + len + disp as usize, STORY_FLAG);
        }
    }
}
