//! "Not all clothing acquired" locks Current Outfit in Saved Outfits when something worn is not
//! in the character's inventory, which pieces of the Mandy and Vicki tab never are.
//!
//! The script asks the inventory how many of an item there are. While the Outfits tab is up, for
//! something the player wears now or that is part of the active outfit, "none" is answered as
//! "one". Nothing is added to the inventory and nothing is written to the save here.
//!
//! Once a session the wardrobe's script is also copied out of memory into the logs folder, to be
//! read when the lock comes back for another reason.
use super::*;
use std::io::Write as _;

/// INVENTORY::_INVENTORY_GET_ITEM_QUANTITY_WITH_ITEMID(inventory, item, flag) -> count.
const QUANTITY_RVA: usize = 0x03e8_a820;
const ENTRY: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xec, 0x28];
static QUANTITY: AtomicUsize = AtomicUsize::new(0);
static LOGS: AtomicU32 = AtomicU32::new(0);
static COPIED: AtomicBool = AtomicBool::new(false);

/// What the player has on or in the active outfit: when read (ms), items.
static MINE: Mutex<(u64, Vec<u32>)> = Mutex::new((0, Vec::new()));
const MINE_MS: u64 = 200;

fn counts_as_owned(quantity: u64, item: u32, outfits_tab: bool, mine: &[u32]) -> bool {
    quantity == 0 && item != 0 && outfits_tab && mine.contains(&item)
}

fn outfits_tab() -> bool {
    STATE.try_lock().is_ok_and(|st| wardrobe_open(&st))
}

fn mine(id: u32) -> Vec<u32> {
    let Ok(mut held) = MINE.try_lock() else { return Vec::new() };
    let now = ms() as u64;
    if held.1.is_empty() || now.saturating_sub(held.0) > MINE_MS {
        let mut items: Vec<u32> = player_ped().map(worn).unwrap_or_default().iter().map(|w| w.item).collect();
        let outfit = active_slot(id, 0).and_then(|slot| request_for(id, slot)).and_then(read_named_request_pairs);
        items.extend(outfit.unwrap_or_default().iter().map(|p| p[0]));
        items.retain(|&i| i != 0);
        *held = (now, items);
    }
    held.1.clone()
}

unsafe extern "win64" fn quantity(ctx: usize) {
    let orig: Native = unsafe { std::mem::transmute(QUANTITY.load(Ordering::Acquire)) };
    orig(ctx);
    let _ = answer(ctx);
}

fn answer(ctx: usize) -> Option<()> {
    let c = check_context(ctx, 3)?;
    let count = read::<u64>(c.result)?;
    if count != 0 {
        return None;
    }
    let frame = script_frame()?;
    let Some((SHOP, _)) = site(frame) else { return None };
    if !outfits_tab() {
        return None;
    }
    let [_, item, _] = read::<[u64; 3]>(c.args)?;
    let item = item as u32;
    let id = current_diagnostic_id()?;
    let owned = counts_as_owned(count, item, true, &mine(id));
    if owned {
        // SAFETY: the native's own result, checked by check_context and just written by it.
        unsafe { (c.result as *mut u64).write_unaligned(1) };
    }
    if LOGS.fetch_add(1, Ordering::Relaxed) < 64 {
        wlog(format!("Outfit owned? item={item:x} count=0 answered={} stack={:x?}", u8::from(owned), observed_stack(frame)));
    }
    Some(())
}

// ---- the script, for reading

const CODE_CAP: usize = 12 << 20;
const HEADER: usize = 0x400;
const TABLE: usize = 0x1_0000;

fn copy(at: usize, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len.min(1 << 20));
    while out.len() + 0x1000 <= len {
        let mut page = [0u64; 32];
        let from = out.len();
        for part in 0..16 {
            match read::<[u64; 32]>(at + from + part * 0x100) {
                Some(p) => page = p,
                None => return out,
            }
            out.extend(page.iter().flat_map(|v| v.to_le_bytes()));
        }
    }
    out
}

/// `path`: records of {offset in the program's header, length, bytes}; the header itself is at 0,
/// the code at 0xe8.
fn write_copy(path: &std::path::Path, program: usize) -> std::io::Result<usize> {
    let mut file = std::fs::File::create(path)?;
    let mut total = 0;
    let mut put = |offset: usize, bytes: &[u8]| -> std::io::Result<()> {
        file.write_all(&(offset as u32).to_le_bytes())?;
        file.write_all(&(bytes.len() as u32).to_le_bytes())?;
        total += bytes.len();
        file.write_all(bytes)
    };
    let header: Vec<u8> = (0..HEADER / 8).map_while(|i| read::<u64>(program + i * 8)).flat_map(u64::to_le_bytes).collect();
    put(0, &header)?;
    for offset in (8..header.len()).step_by(8) {
        let Some(at) = read::<usize>(program + offset).filter(|&p| p >= 0x1_0000 && p & 3 == 0) else { continue };
        let bytes = copy(at, if offset == 0xe8 { CODE_CAP } else { TABLE });
        if !bytes.is_empty() {
            put(offset, &bytes)?;
        }
    }
    Ok(total)
}

/// Called from the script's own thread: only starts the copying, which runs on another.
pub(super) fn copy_script(frame: usize) {
    if site(frame).is_none_or(|(module, _)| module != SHOP) || COPIED.swap(true, Ordering::AcqRel) {
        return;
    }
    let Some(program) = read::<[usize; 2]>(frame).map(|f| f[1]) else { return };
    std::thread::spawn(move || {
        let Some(path) = std::env::current_exe().ok().and_then(|exe| {
            let dir = exe.parent()?;
            let root = if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("native")) { dir.parent()? } else { dir };
            Some(root.join("logs").join("toji-wardrobe-script.bin"))
        }) else {
            return;
        };
        let done = write_copy(&path, program);
        wlog(format!("Wardrobe script copied for reading: {done:?}"));
    });
}

pub(super) fn install(base: usize) {
    match bbc_mods::host::detour(base + QUANTITY_RVA, ENTRY, quantity as *const () as usize, &QUANTITY) {
        Ok(()) => wlog("Outfit ownership answer installed".into()),
        Err(e) => wlog(format!("Outfit ownership answer unavailable: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_she_has_on_counts_as_owned_and_only_in_the_outfits_tab() {
        let on = [0xaa0b_c8d2, 0xb987_1841];
        assert!(counts_as_owned(0, on[0], true, &on));
        assert!(!counts_as_owned(0, on[0], false, &on));
        assert!(!counts_as_owned(3, on[0], true, &on));
        assert!(!counts_as_owned(0, 0x1234_5678, true, &on));
        assert!(!counts_as_owned(0, 0, true, &[0]));
        assert!(!counts_as_owned(0, on[0], true, &[]));
    }

    #[test]
    fn the_script_copy_holds_header_and_code_and_ends_where_memory_does() {
        let code: Vec<u64> = (0..0x1000).collect();
        let mut program = vec![0u64; HEADER / 8];
        program[0xe8 / 8] = code.as_ptr() as u64;
        let path = std::env::temp_dir().join(format!("toji-script-{}.bin", std::process::id()));
        write_copy(&path, program.as_ptr() as usize).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!((word(0), word(4)), (0, HEADER));
        let second = 8 + HEADER;
        assert_eq!(word(second), 0xe8);
        assert!(word(second + 4) >= 0x8000);
        assert_eq!(&bytes[second + 8 + 8..second + 8 + 16], &1u64.to_le_bytes());
        std::hint::black_box((&code, &program));
        assert!(copy(0x10, 0x1000).is_empty());
    }
}