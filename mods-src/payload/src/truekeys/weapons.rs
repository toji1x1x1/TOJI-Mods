//! The weapon by the wheel, through the game's own equip function. From TrueKeys 0.6.3
//! (`crates/controls/src/weapons.rs`, github.com/FiveNine/truekeys, GPL-3.0-only; research and
//! first version by Night6767), cut down to the wheel.
//!
//! The game has PC controls for the next and the previous weapon, but nothing listens to them. So
//! the carried weapons are looked up in the player's inventory and the one wanted is equipped:
//!
//! - `EQUIP (equipped, &guid, slot, &options) -> u32`: `equipped` is the player's component 0x19
//!   + 0x10, slot 0 the right hand. Options: +0x00 = 0x3_0000_0002 (with its movement), +0x0D =
//!   0x0101, +0x20 = the weapon with a zero guid (unarmed), else 0.
//! - The inventory (component 0x26) `+0x18 -> +0x10` is a table: `+0x60` groups (a power of two),
//!   `+0x68` the groups, 0x190 bytes each: 16 control bytes (bit 7 clear = used), then 16 of
//!   `{guid, guid, item}`.
//! - Item `+0x78`: `+0x28` definition (`+0x10` weapon info), `+0x30` the slots it can be in.

use super::peek::{copy, ptr, r16, r32, r64};

const EQUIP: usize = 0x0053_32F0;
const EQUIP_PROLOGUE: [u8; 7] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53];
const LOCAL_PLAYER: usize = 0x0AB5_6E38;
const ECS_TABLE: usize = 0x0ABB_EED8;
const ECS_STRIDE: usize = 0x0ABB_EECC;
const ECS_POOLS: usize = 0x0ABB_EEE8;
pub const UNARMED: u32 = 0xA271_9263;
const BINOCULARS: u32 = 0x316C_3F7E;
const FLASHLIGHT: u32 = 0x44E7_75A3;
const FISHING_ROD: u32 = 0x6260_CDB7;
const DUAL_USE_KNIFE: u32 = 0x7155_CD2C;
// These hand-held items can report no firearm or ammo. Match the weapon
// identifiers observed in hand, not the separate inventory entry IDs.
const MOLOTOV: u32 = 0x5D20_01C8;
const FLASH_GRENADE: u32 = 0x4D00_BD75;
const STICKY_BOMB: u32 = 0x29D7_F359;
const FRAG_GRENADE: u32 = 0x34C0_6751;

fn native_throwable(weapon: u32) -> bool {
    matches!(weapon, MOLOTOV | FLASH_GRENADE | STICKY_BOMB | FRAG_GRENADE)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Item {
    pub guid: (u64, u64),
    pub key: u8,
    pub weapon: u32,
    pub ammo: u32,
    pub firearm: bool,
    pub slots: [u32; 6],
    pub nslots: usize,
}

type Guid = (u64, u64);

/// Current GUIDs for the hands, holsters and back slots. The inventory also contains weapons
/// which no longer occupy any of these places. Their definitions alone aren't proof of ownership.
#[derive(Default)]
struct Loadout([Option<Guid>; 6]);

impl Loadout {
    fn read(base: usize) -> Option<Self> {
        let equipment = component(base, 0x19)?;
        let owner = r64(equipment + 0x10);
        if !ptr(owner) {
            return None;
        }
        // The game's equip path looks up a GUID in six 0x28-byte records (0x140A1BB10).
        // Use the current item (+8), not the pending item (+0), of each record.
        let records = copy(owner + 0x58 + 0x30, 6 * 0x28)?;
        let mut loadout = Self::default();
        for (slot, record) in loadout.0.iter_mut().zip(records.chunks_exact(0x28)) {
            let current = u64::from_le_bytes(record[8..16].try_into().ok()?) as usize;
            if current == 0 { continue; }
            if !ptr(current) { return None; }
            let bytes = copy(current, 16)?;
            let lo = u64::from_le_bytes(bytes[..8].try_into().ok()?);
            let hi = u64::from_le_bytes(bytes[8..].try_into().ok()?);
            if lo != 0 && hi != 0 { *slot = Some((lo, hi)); }
        }
        Some(loadout)
    }

    fn selectable(&self, item: &Item) -> bool {
        // These three named tools can live in the inventory without occupying a weapon slot.
        matches!(item.weapon, BINOCULARS | FLASHLIGHT | FISHING_ROD) || self.0.contains(&Some(item.guid))
    }
}

pub struct Slots {
    /// By key 2..=9, as TrueKeys has them (4: tools, which the wheel leaves out).
    buckets: [Vec<Item>; 8],
    active: u8,
    cursor: [usize; 8],
    part: i32,
    /// Chosen at: until it is in the hand, the next notch goes on from it.
    chosen: u64,
    ready: bool,
}
/// The local player's ECS component `index` (0x19 equipped weapons, 0x26 inventory), as the game
/// finds it (0x1451CADA0): the ped's id `+0x9C` -> the component table's slot -> the pool.
pub fn component(base: usize, index: usize) -> Option<usize> {
    let ped = r64(base + LOCAL_PLAYER);
    if !ptr(ped) {
        return None;
    }
    let id = r32(ped + 0x9C) as usize;
    if id & 0x3E_0000 != 0x6_0000 {
        return None;
    }
    let table = r64(base + ECS_TABLE);
    let stride = r32(base + ECS_STRIDE) as usize;
    if !ptr(table & !3) || stride == 0 {
        return None;
    }
    let slot = r16(table + ((id & 0x1_FFFF) * stride + index) * 2) as usize;
    if slot == 0xFFFF {
        return None;
    }
    let pools = r64(base + ECS_POOLS);
    let start = r64(pools + index * 16);
    let size = r64(pools + index * 16 + 8);
    (ptr(start) && size != 0 && size < 0x10_0000).then_some(start + slot * size)
}

/// An inventory item that can go in the right hand, with what it is.
fn item_info(at: usize) -> Option<(usize, Item)> {
    let eq = r64(at + 0x78);
    if !ptr(eq) {
        return None;
    }
    let def = r64(eq + 0x28);
    let mut cfg = r64(eq + 0x30);
    if cfg == 0 && ptr(def) {
        cfg = r64(def + 0x100);
    }
    if !ptr(cfg) {
        return None;
    }
    let (mut hand, mut slots, mut nslots) = (false, [0u32; 6], 0usize);
    for t in 0..3 {
        let holder = r64(cfg + 0x28 + 8 * t);
        let list = if ptr(holder) { r64(holder + 0x10) } else { 0 };
        if !ptr(list) {
            continue;
        }
        let count = r32(list + 0x14).min(16) as usize;
        let arr = r64(list + 0x18);
        if !ptr(arr) {
            continue;
        }
        for k in 0..count {
            let s = r32(arr + 4 * k);
            hand |= s == 0;
            if nslots < slots.len() && !slots[..nslots].contains(&s) {
                slots[nslots] = s;
                nslots += 1;
            }
        }
    }
    if !hand {
        return None;
    }
    let (mut weapon, mut ammo, mut firearm) = (0, 0, false);
    if ptr(def) {
        let info = r64(def + 0x10);
        if ptr(info) {
            weapon = r32(info + 0x20);
            // The fire type (+0x364 bit 1, noted before, is clear on the pistol and the rifle).
            firearm = matches!(r32(info + 0x370), 2..=5);
            if r16(info + 0x118) != 0 {
                let first = r64(r64(info + 0x110));
                let sub = if ptr(first) { r64(first + 0x28) } else { 0 };
                if ptr(sub) {
                    ammo = r32(sub + 0x20);
                }
            }
        }
    }
    let mut item = Item { guid: (0, 0), key: 0, weapon, ammo, firearm, slots, nslots };
    item.key = classify(&item);
    Some((if ptr(def) { def } else { eq }, item))
}

/// The key an item goes on.
pub fn classify(i: &Item) -> u8 {
    let slots = &i.slots[..i.nslots];
    if native_throwable(i.weapon) {
        6
    } else if i.weapon == DUAL_USE_KNIFE {
        2
    } else if matches!(i.weapon, BINOCULARS | FLASHLIGHT | FISHING_ROD) {
        4
    } else if slots.iter().any(|&s| s >= 4) {
        5
    } else if slots.iter().any(|&s| s == 2 || s == 3) {
        3
    } else if slots == [0] && !i.firearm && i.ammo == 0 {
        4
    } else if i.firearm || i.ammo != 0 {
        6
    } else {
        2
    }
}

/// Only currently selectable right-hand items, one per definition. Filter before deduplication:
/// two instances of the same model can be in the inventory with only the second one carried.
pub fn scan(base: usize) -> Vec<Item> {
    let mut out = Vec::new();
    let Some(loadout) = Loadout::read(base) else { return out };
    let Some(inv) = component(base, 0x26) else { return out };
    let tab = r64(r64(inv + 0x18) + 0x10);
    if !ptr(tab) {
        return out;
    }
    let groups = r32(tab + 0x60) as usize;
    let table = r64(tab + 0x68);
    if groups == 0 || groups > 1024 || !groups.is_power_of_two() || !ptr(table) {
        return out;
    }
    const GROUP: usize = 0x190;
    let Some(raw) = copy(table, groups * GROUP) else { return out };
    let rd64 = |o: usize| u64::from_le_bytes(raw[o..o + 8].try_into().unwrap_or([0; 8]));
    let mut defs: Vec<usize> = Vec::new();
    for g in 0..groups {
        for i in 0..16 {
            if raw[g * GROUP + i] & 0x80 != 0 {
                continue;
            }
            let e = g * GROUP + 0x10 + i * 0x18;
            let (lo, hi, at) = (rd64(e), rd64(e + 8), rd64(e + 16) as usize);
            if (lo == 0 && hi == 0) || !ptr(at) {
                continue;
            }
            if let Some((def, mut item)) = item_info(at) {
                item.guid = (lo, hi);
                if !loadout.selectable(&item) { continue; }
                if defs.contains(&def) || out.iter().any(|o: &Item| o.guid == (lo, hi)) {
                    continue;
                }
                defs.push(def);
                out.push(item);
            }
        }
    }
    out
}

impl Slots {
    pub const fn new() -> Self {
        Self { buckets: [const { Vec::new() }; 8], active: 1, cursor: [0; 8], part: 0, chosen: 0, ready: false }
    }

    fn replace(&mut self, found: Vec<Item>) {
        let mut fresh: [Vec<Item>; 8] = [const { Vec::new() }; 8];
        for i in found {
            fresh[usize::from(i.key.clamp(2, 9) - 2)].push(i);
        }
        for (b, items) in fresh.iter_mut().enumerate() {
            items.sort_by_key(|i| (i.weapon, i.guid.1));
            let old = self.buckets[b].get(self.cursor[b]);
            let place = old.and_then(|i| items.iter().position(|j| j.guid == i.guid));
            if place.is_none() && self.active == b as u8 + 2 {
                self.active = 1;
            }
            self.cursor[b] = place.unwrap_or(0);
        }
        self.buckets = fresh;
    }

    /// What is in the hand now is where the wheel goes on from.
    fn follow(&mut self, hand: Option<Guid>) {
        self.active = 1;
        let Some(guid) = hand else { return };
        for (b, items) in self.buckets.iter().enumerate() {
            if let Some(p) = items.iter().position(|i| i.guid == guid) {
                (self.active, self.cursor[b]) = (b as u8 + 2, p);
            }
        }
    }
    /// The wheel cycles unarmed and carried weapons. With no weapons, let the game handle the
    /// wheel; the presence of a flashlight in the inventory doesn't fill an empty weapon slot.
    pub fn step(&mut self, dir: i32) -> Option<Option<Item>> {
        let mut ring: Vec<(u8, usize)> = vec![(1, 0)];
        for (b, items) in self.buckets.iter().enumerate() {
            if b + 2 == 4 {
                continue;
            }
            ring.extend((0..items.len()).map(|c| (b as u8 + 2, c)));
        }
        if ring.len() <= 1 {
            return None;
        }
        let cur = (self.active, if self.active >= 2 { self.cursor[usize::from(self.active - 2)] } else { 0 });
        let at = ring.iter().position(|&r| r == cur).unwrap_or(0) as i32;
        let (key, c) = ring[(at + dir.signum()).rem_euclid(ring.len() as i32) as usize];
        self.active = key;
        if key == 1 {
            return Some(None);
        }
        self.cursor[usize::from(key - 2)] = c;
        Some(Some(self.buckets[usize::from(key - 2)][c]))
    }
}

/// Whether the function is where it should be.
pub fn install(base: usize) -> Result<(), String> {
    // SAFETY: a place inside the title's image, which stays mapped.
    let there = unsafe { std::slice::from_raw_parts((base + EQUIP) as *const u8, EQUIP_PROLOGUE.len()) };
    READY.store(there == EQUIP_PROLOGUE, std::sync::atomic::Ordering::Release);
    if there == EQUIP_PROLOGUE { Ok(()) } else { Err("the equip function is not where it should be".to_owned()) }
}

static READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// So long an equip may take to be in the hand.
const SETTLES: u64 = 1200;

/// The wheel was turned on foot.
///
/// # Safety
/// On the script thread.
pub unsafe fn on_wheel(slots: &mut Slots, base: usize, turned: i32) {
    if turned == 0 || !READY.load(std::sync::atomic::Ordering::Acquire) {
        return;
    }
    slots.part += turned;
    let notches = slots.part / 120;
    slots.part %= 120;
    if notches == 0 {
        return;
    }
    let Some(loadout) = Loadout::read(base) else {
        super::say("the weapons in the hands and holsters cannot be read");
        return;
    };
    slots.replace(scan(base));
    let now = super::now_ms();
    if !slots.ready || now > slots.chosen + SETTLES {
        slots.follow(loadout.0[0]);
        slots.ready = true;
    }
    let mut pick = None;
    // (Up is the one before.)
    for _ in 0..notches.unsigned_abs().min(4) {
        pick = slots.step(-notches);
    }
    let carried: usize = slots.buckets.iter().map(Vec::len).sum();
    let Some(item) = pick else {
        super::say(&format!("the wheel turned, but no weapon to change to was found ({carried} things carried)"));
        return;
    };
    slots.chosen = now;
    // SAFETY: the caller's promise; the function was checked.
    let answer = unsafe { equip(base, item) };
    super::say(&format!("weapon {:#010x} of {carried} carried, answer {answer:?}", item.map_or(UNARMED, |i| i.weapon)));
}

/// Puts `item` (none: nothing) into the right hand.
unsafe fn equip(base: usize, item: Option<Item>) -> Option<u32> {
    let equipped = component(base, 0x19)? + 0x10;
    let loadout = Loadout::read(base)?;
    if item.is_some_and(|i| !loadout.selectable(&i) || loadout.0[0] == Some(i.guid)) {
        return None;
    }
    #[repr(C, align(32))]
    struct Options([u8; 64]);
    #[repr(C, align(16))]
    struct Which([u64; 2]);
    let mut options = Options([0; 64]);
    options.0[..8].copy_from_slice(&0x0000_0003_0000_0002u64.to_le_bytes());
    options.0[0x0D..0x0F].copy_from_slice(&0x0101u16.to_le_bytes());
    let which = item.map_or(Which([0, 0]), |i| Which([i.guid.0, i.guid.1]));
    if item.is_none() {
        options.0[0x20..0x24].copy_from_slice(&UNARMED.to_le_bytes());
    }
    // SAFETY: the title's equip function (checked), with the player's own component and a guid
    // from the player's own inventory.
    unsafe {
        let f: unsafe extern "system" fn(usize, *const Which, u32, *const Options) -> u32 = std::mem::transmute(base + EQUIP);
        Some(f(equipped, &which, 0, &options))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: u8, w: u32) -> Item {
        Item { guid: (u64::from(w), 1), key, weapon: w, ammo: 0, firearm: false, slots: [0; 6], nslots: 1 }
    }

    #[test]
    fn the_wheel_goes_round_and_skips_tools() {
        let mut s = Slots::new();
        s.replace(vec![item(3, 11), item(3, 10), item(4, 20), item(5, 30)]);
        // Unarmed, 10, 11, 30 (the tool 20 left out).
        assert_eq!(s.step(1), Some(Some(item(3, 10))));
        assert_eq!(s.step(1), Some(Some(item(3, 11))));
        assert_eq!(s.step(1), Some(Some(item(5, 30))));
        assert_eq!(s.step(1), Some(None));
        assert_eq!(s.step(-1), Some(Some(item(5, 30))));
        // Taken by the weapon wheel meanwhile: it goes on from there.
        s.follow(Some((10, 1)));
        assert_eq!(s.step(1), Some(Some(item(3, 11))));
        s.follow(None);
        assert_eq!(s.step(1), Some(Some(item(3, 10))));
        // The one in the hand is gone.
        s.replace(vec![item(5, 30)]);
        assert_eq!(s.step(1), Some(Some(item(5, 30))));
        s.replace(vec![item(4, 20)]);
        assert_eq!(s.step(1), None);
    }

    #[test]
    fn only_what_is_carried_counts() {
        let rifle = item(5, 0x83fe_a5e1);
        let mut loadout = Loadout::default();
        assert!(!loadout.selectable(&rifle) && loadout.selectable(&item(4, FLASHLIGHT)));
        loadout.0[4] = Some(rifle.guid);
        assert!(loadout.selectable(&rifle));
    }

    #[test]
    fn things_are_sorted_by_where_they_go() {
        let mut i = item(0, 1);
        (i.slots, i.nslots) = ([0, 4, 0, 0, 0, 0], 2);
        assert_eq!(classify(&i), 5);
        i.slots = [0, 2, 0, 0, 0, 0];
        assert_eq!(classify(&i), 3);
        i.nslots = 1;
        assert_eq!(classify(&i), 4);
        i.weapon = MOLOTOV;
        assert_eq!(classify(&i), 6);
    }
}