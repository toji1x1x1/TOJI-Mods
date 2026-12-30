//! Keep the native preview's pending list complete before the engine hashes it.
//! No request allocation, applied-look rewrites, inventory writes or extra submissions.
use crate::{
    body_details, char_mix, detour, hair_makeup, rva, sdk, state, wardrobe_naked as clothes,
    wardrobe_studio,
};
use body_core::CharacterSlot;
use clothes::{Step, WornPiece};
use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

mod native;

pub(crate) use native::{defer_ordinary_preview, on_apply, startup_load_ms, take_startup_native_hair};

static SUBMIT: AtomicUsize = AtomicUsize::new(0);
static REPORTS: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    External,
    Background,
    Edit,
    Shop,
    Service,
    Load,
    PlayerRestore,
    Handoff,
    /// The game's scripts dress the player several times while the city comes up.
    Arrival,
    /// The same scripts later on: the player puts on glasses, a vest, a hat...
    Play,
}

#[derive(Clone, Copy)]
struct Attachment {
    id: u32,
    ped: usize,
    player: usize,
    handle: u32,
    origin: Origin,
}

// Script builders attach and submit synchronously on the same thread. Only
// consume the immediately preceding attachment, including the request generation.
thread_local! {
    static LAST: Cell<Option<Attachment>> = const { Cell::new(None) };
}

pub(crate) fn attached(ped: usize, id: u32) {
    LAST.set(None);
    if !wardrobe_studio::in_wardrobe()
        || !state::is_enabled()
        || !rva::is_valid_ptr(ped)
        || id as u16 == u16::MAX
    {
        return;
    }
    let Some(player) = rva::local_player_ped() else {
        return;
    };
    if player == ped {
        return;
    }
    let Some(handle) = (unsafe { rva::rd::<u32>(ped + rva::ENT_HANDLE_OFF) }) else {
        return;
    };
    LAST.set(Some(Attachment {
        id,
        ped,
        player,
        handle,
        origin: Origin::External,
    }));
}

pub(crate) fn own_request(id: u32, background: bool) {
    if let Some(mut a) = LAST.get().filter(|a| a.id == id) {
        a.origin = if background {
            Origin::Background
        } else {
            Origin::Edit
        };
        LAST.set(Some(a));
    }
}

fn accept(a: Attachment, id: u32, player: Option<usize>, in_menu: bool) -> bool {
    in_menu
        && a.id == id
        && a.player != a.ped
        && Some(a.player) == player
        && a.origin != Origin::Edit
}

// 143eb5e50 submits with mode 6, 143eb5010/143eb47c0 callbacks.
// Both wardrobe DLLs use mode 1 with the game's dynamic outfit callbacks.
fn source(mode: u8, ok: usize, fail: usize, origin: Origin) -> Option<bool> {
    match (mode, ok, fail, origin) {
        (6, 0x03eb_5010, 0x03eb_47c0, Origin::External) => Some(true),
        (1, clothes::RVA_CB1_INVOKE, clothes::RVA_CB2_INVOKE, Origin::Background) => Some(true),
        (1, clothes::RVA_CB1_INVOKE, clothes::RVA_CB2_INVOKE, Origin::External) => Some(false),
        _ => None,
    }
}

fn locked<T>(base: usize, f: impl FnOnce() -> T) -> T {
    // Same recursive clothing lock as read_look_pieces and 1427993d0.
    let lock: extern "win64" fn(usize) = unsafe { std::mem::transmute(base + rva::RVA_LOCK) };
    let unlock: extern "win64" fn(usize) = unsafe { std::mem::transmute(base + rva::RVA_UNLOCK) };
    let addr = base + 0x0789_5ab8;
    lock(addr);
    let result = f();
    unlock(addr);
    result
}

type Pair = [u32; 2];

// Caller holds the clothing lock. 142772490 verifies index and generation.
// An attached request must be mutable. Combined requests may still be
// unattached. Check the actual destination, allocation and pre-hash flags
// under the builder lock, in addition to lookup's generation check.
fn valid_destination(req: usize, destination: Option<usize>, flags: [u8; 3]) -> bool {
    match destination {
        None => flags[1] == 1,
        Some(expected) => expected == req && matches!(flags, [1, 0 | 1, 0]),
    }
}

fn lookup_request(base: usize, id: u32) -> usize {
    let lookup: extern "win64" fn(u32) -> usize =
        unsafe { std::mem::transmute(base + char_mix::RVA_REQ_GET) };
    lookup(id)
}

pub(crate) fn request_in_flight(id: u32) -> bool {
    let b = rva::base();
    b != 0 && locked(b, || rva::is_valid_ptr(lookup_request(b, id)))
}

/// Only for a newly allocated, attached request owned by the caller, before
/// submission. A failed edit must not replace a live ped's entire appearance.
pub(crate) fn validate_or_discard(id: u32, valid: impl FnOnce(&[Pair]) -> bool) -> bool {
    let b = rva::base();
    locked(b, || {
        if snapshot(b, id, None).is_some_and(|pairs| valid(&pairs)) {
            return true;
        }
        // Same temporary request lifetime as char_mix::read_look_pieces.
        if rva::is_valid_ptr(lookup_request(b, id)) {
            let clear: extern "win64" fn(u32) = unsafe { std::mem::transmute(b + char_mix::RVA_REQ_CLEAR) };
            let release: extern "win64" fn(u32) = unsafe { std::mem::transmute(b + char_mix::RVA_REQ_RELEASE) };
            clear(id);
            release(id);
        }
        false
    })
}

#[cfg(feature = "appearance-trace")]
pub(crate) fn diagnostic_snapshot(id: u32) -> Option<Vec<Pair>> {
    let b = rva::base();
    if b == 0 { return None; }
    locked(b, || snapshot(b, id, None))
}

fn snapshot(base: usize, id: u32, destination: Option<usize>) -> Option<Vec<Pair>> {
    let req = lookup_request(base, id);
    if !rva::is_valid_ptr(req)
        || !valid_destination(req, destination, unsafe { rva::rd(req + 0x7a)? })
    {
        return None;
    }
    let n = unsafe { rva::rd::<u32>(req + 0x4c)? } as usize;
    let p = unsafe { rva::rd::<usize>(req + 0x50)? };
    if !(1..256).contains(&n) || !rva::is_valid_ptr(p) {
        return None;
    }
    (0..n)
        .map(|i| unsafe { rva::rd::<Pair>(p + i * 8) })
        .collect()
}

// Produce a minimal edit. A re-color is one native add (updates the variant
// in place). No removal is necessary for an item with the same hash.
fn delta(
    current: &[WornPiece],
    steps: &[Step],
    slot: impl Fn(u32) -> Option<u32>,
) -> Option<(Vec<Pair>, Vec<Pair>)> {
    if current.is_empty() || steps.is_empty() {
        return None;
    }
    let mut add = Vec::<Pair>::new();
    let mut remove = Vec::<Pair>::new();
    for s in steps.iter().filter(|s| s.add) {
        if s.item == 0 || slot(s.item)? == 0 {
            return None;
        }
        let pair = [s.item, s.variant];
        if let Some(prior) = add.iter().find(|p| p[0] == s.item) {
            if *prior != pair {
                return None;
            }
        } else {
            add.push(pair);
        }
    }
    for (i, w) in current.iter().enumerate() {
        if current[..i].iter().any(|p| p.item == w.item) {
            return None;
        }
        if steps.iter().any(|s| !s.add && s.item == w.item) && !add.iter().any(|p| p[0] == w.item) {
            if matches!(
                w.slot,
                body_details::SLOT_HEADS
                    | body_details::SLOT_EYES
                    | body_details::SLOT_BODYUPPERS
                    | body_details::SLOT_BODYLOWERS
            ) && !add.iter().any(|p| slot(p[0]) == Some(w.slot))
            {
                return None;
            }
            remove.push([w.item, w.variant]);
        }
    }
    add.retain(|p| !current.iter().any(|w| [w.item, w.variant] == *p));
    let new = add
        .iter()
        .filter(|p| !current.iter().any(|w| w.item == p[0]))
        .count();
    if current.len() + new >= 256
        || current.len() + new <= remove.len()
        || (add.is_empty() && remove.is_empty())
    {
        return None;
    }
    Some((add, remove))
}

// Perform every fallible add before removing anything. Undo accepted additions
// and variant changes if any target is rejected, preserving the original look.
fn apply_delta(
    before: &[Pair],
    additions: &[Pair],
    removals: &[Pair],
    mut add: impl FnMut(Pair) -> bool,
    mut remove: impl FnMut(u32) -> bool,
) -> bool {
    let rollback =
        |done: &[Pair], add: &mut dyn FnMut(Pair) -> bool, remove: &mut dyn FnMut(u32) -> bool| {
            for p in done.iter().rev() {
                if let Some(&old) = before.iter().find(|x| x[0] == p[0]) {
                    add(old);
                } else {
                    remove(p[0]);
                }
            }
        };
    for (i, &p) in additions.iter().enumerate() {
        if !add(p) {
            rollback(&additions[..i], &mut add, &mut remove);
            return false;
        }
    }
    for (i, p) in removals.iter().enumerate() {
        if !remove(p[0]) {
            for &old in &removals[..i] {
                add(old);
            }
            rollback(additions, &mut add, &mut remove);
            return false;
        }
    }
    true
}

fn compose(a: Attachment, id: u32, mode: u8, cb_ok: usize, cb_fail: usize) -> Option<bool> {
    if !accept(
        a,
        id,
        rva::local_player_ped(),
        wardrobe_studio::in_wardrobe(),
    ) || !state::is_enabled()
        || !rva::is_ped_handle_live(a.ped, a.handle)
        || !rva::is_valid_ptr(cb_ok)
        || !rva::is_valid_ptr(cb_fail)
    {
        return None;
    }
    let b = rva::base();
    let ok = unsafe { rva::rd::<usize>(cb_ok + 8)? }.checked_sub(b)?;
    let fail = unsafe { rva::rd::<usize>(cb_fail + 8)? }.checked_sub(b)?;
    let include_pins = source(mode, ok, fail, a.origin)?;
    let slot = rva::identify_ped(a.player)?;
    if !matches!(slot, CharacterSlot::Lucia | CharacterSlot::Jason)
        || rva::identify_ped(a.ped) != Some(slot)
        || rva::ped_model_key64(a.player)? != rva::ped_model_key64(a.ped)?
    {
        return None;
    }
    merge(b, id, slot, a.origin, mode, include_pins, None)
}

type LostHair = (usize, (u32, u32), Option<(u32, u32)>);
/// The hair the game just took off the player: it goes along with the next restored body.
static LOST_HAIR: std::sync::Mutex<Option<LostHair>> = std::sync::Mutex::new(None);

pub(crate) fn offer_lost_hair(ped: usize, look: Option<((u32, u32), Option<(u32, u32)>)>) {
    *LOST_HAIR.lock().unwrap_or_else(|e| e.into_inner()) = look.map(|(hair, color)| (ped, hair, color));
}

fn lost_hair_steps(current: &[WornPiece]) -> Vec<Step> {
    let look = *LOST_HAIR.lock().unwrap_or_else(|e| e.into_inner());
    look.filter(|l| Some(l.0) == rva::local_player_ped())
        .map_or_else(Vec::new, |(_, hair, color)| hair_makeup::lost_hair_steps(hair, color, current))
}

// Only called by our own background composer on the settled local player.
// Its temporary list already contains the requested grooming change. Reuse
// the validated facial parts, with no extra submission or later timer.
pub(crate) fn restore_player_face(ped: usize, handle: u32, slot: CharacterSlot, id: u32) {
    let now = crate::now_ms();
    if !state::is_enabled()
        || wardrobe_studio::in_wardrobe()
        || Some(ped) != rva::local_player_ped()
        || !rva::is_ped_handle_live(ped, handle)
        || !matches!(
            (slot, rva::ped_model_key64(ped)),
            (CharacterSlot::Lucia, Some(rva::LUCIA_MODEL_KEY))
                | (CharacterSlot::Jason, Some(rva::JASON_MODEL_KEY))
        )
        || char_mix::has_pending_stock_restore(slot)
        || char_mix::has_pending_mix_apply(now)
        || hair_makeup::has_pending_groom_apply(now)
    {
        return;
    }
    merge(rva::base(), id, slot, Origin::PlayerRestore, 1, false, None);
}

fn only_face(steps: &mut Vec<Step>, slot: impl Fn(u32) -> Option<u32>) {
    steps.retain(|s| {
        matches!(
            slot(s.item),
            Some(body_details::SLOT_HEADS | body_details::SLOT_EYES)
        )
    });
}

const STRUCTURAL_SLOTS: [u32; 4] = [
    body_details::SLOT_HEADS,
    body_details::SLOT_EYES,
    body_details::SLOT_BODYUPPERS,
    body_details::SLOT_BODYLOWERS,
];

// A headless native request can be an opaque/partial recipe. Only a
// confirmed ordinary wardrobe destination with an actual outfit and
// matching cached replacements for all missing structural slots can be fixed.
fn headless_context(
    origin: Origin, destination: bool, ordinary_wardrobe: bool, garment: bool, current: &[WornPiece],
) -> bool {
    matches!(origin, Origin::Shop | Origin::Service)
        && destination && ordinary_wardrobe && garment
        && current.len() >= 16
        && current.iter().any(|w| w.slot == body_details::SLOT_SKINTONE && w.item != 0)
        && current.iter().any(|w| w.slot == body_details::SLOT_BROWS && w.item != 0)
}

// Our own request on the settled player after the wardrobe has closed. The
// game's handoff left clothes without a head or body; rebuild them together
// with the pending skin and grooming. The menu itself is never rewritten here.
fn headless_restore_context(origin: Origin, in_wardrobe: bool, garment: bool, current: &[WornPiece]) -> bool {
    origin == Origin::PlayerRestore && !in_wardrobe && garment
        && current.len() >= 16
        && current.iter().any(|w| w.slot == body_details::SLOT_SKINTONE && w.item != 0)
        && current.iter().any(|w| w.slot == body_details::SLOT_BROWS && w.item != 0)
}

/// While the player arrives in the world the game's own scripts dress the character again, each
/// time without head, eyes and body: the character would be invisible until our own repair.
fn headless_arrival_context(origin: Origin, destination: bool, garment: bool, current: &[WornPiece]) -> bool {
    matches!(origin, Origin::Arrival | Origin::Play | Origin::Load)
        && destination && garment
        && current.len() >= 16
        && current.iter().any(|w| w.slot == body_details::SLOT_SKINTONE && w.item != 0)
        && current.iter().any(|w| w.slot == body_details::SLOT_BROWS && w.item != 0)
}

#[cfg(test)]
#[test]
fn headless_arrival_needs_a_dressed_character_of_the_game() {
    let mut context: Vec<_> = (1..=16).map(|item| WornPiece { item, variant: 1, slot: 0 }).collect();
    assert!(!headless_arrival_context(Origin::Arrival, true, true, &context));
    context[0].slot = body_details::SLOT_SKINTONE;
    context[1].slot = body_details::SLOT_BROWS;
    for origin in [Origin::Arrival, Origin::Load] {
        assert!(headless_arrival_context(origin, true, true, &context));
        assert!(!headless_arrival_context(origin, false, true, &context));
        assert!(!headless_arrival_context(origin, true, false, &context));
        assert!(!headless_arrival_context(origin, true, true, &context[..15]));
    }
    for origin in [Origin::Handoff, Origin::Shop, Origin::Service, Origin::Background, Origin::Edit, Origin::PlayerRestore] {
        assert!(!headless_arrival_context(origin, true, true, &context));
    }
}

fn only_structure(steps: &mut Vec<Step>, slot: impl Fn(u32) -> Option<u32>) {
    steps.retain(|s| slot(s.item).is_some_and(|sl| STRUCTURAL_SLOTS.contains(&sl)));
}

#[cfg(test)]
#[test]
fn headless_player_is_rebuilt_only_after_the_wardrobe_closes() {
    let mut context: Vec<_> = (1..=16).map(|item| WornPiece { item, variant: 1, slot: 0 }).collect();
    assert!(!headless_restore_context(Origin::PlayerRestore, false, true, &context));
    context[0].slot = body_details::SLOT_SKINTONE;
    context[1].slot = body_details::SLOT_BROWS;
    assert!(headless_restore_context(Origin::PlayerRestore, false, true, &context));
    assert!(!headless_restore_context(Origin::PlayerRestore, true, true, &context));
    assert!(!headless_restore_context(Origin::PlayerRestore, false, false, &context));
    assert!(!headless_restore_context(Origin::PlayerRestore, false, true, &context[..15]));
    for origin in [Origin::Handoff, Origin::Load, Origin::Shop, Origin::Service, Origin::Background, Origin::Edit] {
        assert!(!headless_restore_context(origin, false, true, &context));
    }

    // Four structural parts join the request; hair and clothes stay untouched.
    let classify = |it: u32| match it {
        20..=23 => Some(STRUCTURAL_SLOTS[(it - 20) as usize]),
        24 => Some(0x864b_03ae),
        25 => Some(0xb717_4333),
        _ => None,
    };
    let mut steps: Vec<_> = (20..=26).map(|item| Step { item, variant: 1, add: true }).collect();
    only_structure(&mut steps, classify);
    assert_eq!(steps.iter().map(|s| s.item).collect::<Vec<_>>(), vec![20, 21, 22, 23]);
    assert!(missing_structure_covered(&context, &steps, classify));
    let (add, remove) = delta(&context, &steps, classify).unwrap();
    assert_eq!((add.len(), remove.len()), (4, 0));
}
fn missing_structure_covered(
    current: &[WornPiece],
    steps: &[Step],
    classify: impl Fn(u32) -> Option<u32>,
) -> bool {
    STRUCTURAL_SLOTS.iter().all(|&sl| {
        current.iter().any(|w| w.slot == sl && w.item != 0)
            || steps.iter().any(|s| s.add && s.item != 0 && classify(s.item) == Some(sl))
    })
}

#[cfg(test)]
#[test]
fn headless_request_requires_every_missing_structural_replacement() {
    let mut context: Vec<_> = (1..=16).map(|item| WornPiece { item, variant: 1, slot: 0 }).collect();
    assert!(!headless_context(Origin::Shop, true, true, true, &context));
    context[0].slot = body_details::SLOT_SKINTONE;
    context[1].slot = body_details::SLOT_BROWS;
    assert!(headless_context(Origin::Shop, true, true, true, &context));
    assert!(headless_context(Origin::Service, true, true, true, &context));
    assert!(!headless_context(Origin::Load, true, true, true, &context));
    assert!(!headless_context(Origin::Handoff, true, true, true, &context));
    assert!(!headless_context(Origin::Shop, false, true, true, &context));
    assert!(!headless_context(Origin::Shop, true, false, true, &context));
    assert!(!headless_context(Origin::Shop, true, true, false, &context));
    assert!(!headless_context(Origin::Shop, true, true, true, &context[..2]));
    let current = vec![WornPiece { item: 1, variant: 1, slot: body_details::SLOT_SKINTONE }];
    let classify = |it: u32| STRUCTURAL_SLOTS.get((it - 10) as usize).copied();
    let mut steps: Vec<_> = (10..14).map(|item| Step { item, variant: 1, add: true }).collect();
    assert!(missing_structure_covered(&current, &steps, classify));
    steps.pop();
    assert!(!missing_structure_covered(&current, &steps, classify));
    steps.push(Step { item: 13, variant: 1, add: false });
    assert!(!missing_structure_covered(&current, &steps, classify));
}
#[cfg(feature = "appearance-trace")]
static MERGE_SKIP_LOGS: AtomicU32 = AtomicU32::new(0);
#[cfg(feature = "appearance-trace")]
fn trace_merge_skip(id: u32, origin: Origin, reason: &str, current: &[WornPiece]) {
    if matches!(origin, Origin::Shop | Origin::Service)
        && MERGE_SKIP_LOGS.fetch_add(1, Ordering::Relaxed) < 80
    {
        let missing: Vec<_> = STRUCTURAL_SLOTS.iter().copied()
            .filter(|s| !current.iter().any(|w| w.slot == *s && w.item != 0)).collect();
        let rows: Vec<_> = current.iter().map(|w| (w.slot, w.item, w.variant)).collect();
        tracing::info!("vi_body [trace-merge-skip] req={id:#x} origin={origin:?} reason={reason} items={} missing_structure={missing:x?} rows={rows:x?}", current.len());
    }
}
#[cfg(not(feature = "appearance-trace"))]
fn trace_merge_skip(_: u32, _: Origin, _: &str, _: &[WornPiece]) {}
fn merge(
    b: usize,
    id: u32,
    slot: CharacterSlot,
    origin: Origin,
    mode: u8,
    include_pins: bool,
    destination: Option<usize>,
) -> Option<bool> {
    // A wardrobe handoff from an earlier visit must never rewrite the
    // salon's native preview or the player's purchase request.
    if wardrobe_studio::salon_open() || crate::hair_makeup::salon_handoff_pending() {
        trace_merge_skip(id, origin, "salon-or-handoff", &[]);
        return None;
    }
    let Some(before) = locked(b, || snapshot(b, id, destination)) else {
        trace_merge_skip(id, origin, "snapshot-invalid", &[]);
        return None;
    };
    // Some requests also contain outfit references. Keep opaque pairs intact.
    let current: Vec<_> = before
        .iter()
        .map(|&[item, variant]| WornPiece {
            item,
            variant,
            slot: hair_makeup::item_def_slot_pub(item).unwrap_or(0),
        })
        .collect();
    // The inventory callback identifies the owner even if the saved look
    // only contains outfit references. Clothing previews need an actual head.
    let loading = origin == Origin::Load;
    let no_head = !current.iter().any(|w| w.slot == body_details::SLOT_HEADS);
    let headless = !loading && no_head;
    let in_wardrobe = headless && wardrobe_studio::in_wardrobe();
    let on_body = in_wardrobe && wardrobe_studio::on_body_tab();
    let on_accessories = in_wardrobe && !on_body && wardrobe_studio::on_accessories_tab();
    let garment = no_head && clothes::has_any_garment_piece(&current);
    let ordinary_headless = headless && headless_context(
        origin, destination.is_some(), in_wardrobe && !on_body && !on_accessories, garment, &current,
    );
    let headless_restore = headless
        && headless_restore_context(origin, wardrobe_studio::in_wardrobe(), garment, &current);
    let headless_arrival = no_head
        && headless_arrival_context(origin, destination.is_some(), garment, &current);
    let headless_ok = ordinary_headless || headless_restore || headless_arrival;
    if headless && !headless_ok {
        #[cfg(feature = "appearance-trace")]
        {
            static GATE_LOGS: AtomicU32 = AtomicU32::new(0);
            if GATE_LOGS.fetch_add(1, Ordering::Relaxed) < 64 {
                let tabs = wardrobe_studio::preview_gate_trace();
                let skin = current.iter().any(|w| w.slot == body_details::SLOT_SKINTONE && w.item != 0);
                let brows = current.iter().any(|w| w.slot == body_details::SLOT_BROWS && w.item != 0);
                tracing::info!("vi_body [trace-headless-gate] req={id:#x} origin={origin:?} destination={} in_wardrobe={in_wardrobe} on_body={on_body} on_accessories={on_accessories} garment={garment} skin={skin} brows={brows} session(tab,visible,in_wardrobe,on_body)/tree(body_tab,total)/catalog={tabs:x?}", destination.is_some());
            }
        }
        trace_merge_skip(id, origin, "headless-destination-unverified", &current);
        return None;
    }
    // Without clothes it is the shower or a scene: those are left alone.
    if origin == Origin::Play && !clothes::has_any_garment_piece(&current) {
        trace_merge_skip(id, origin, "play-without-clothes", &current);
        return None;
    }
    let now = crate::now_ms();
    let handoff = origin == Origin::Handoff;
    let hair = if handoff {
        hair_makeup::handoff_hair_steps(slot, &current, now)?
    } else {
        Vec::new()
    };
    let mut steps = if (loading && !headless_arrival)
        || (handoff && (slot != CharacterSlot::Lucia || char_mix::has_pending_stock_restore(slot)))
        || (destination.is_some() && !headless_arrival && origin != Origin::Arrival && char_mix::has_pending_mix_apply(now))
    {
        Vec::new()
    } else {
        char_mix::preview_steps(slot, &current)
    };
    // (What a save holds is taken as it is when its missing parts are not known yet.)
    let covered = missing_structure_covered(&current, &steps, hair_makeup::item_def_slot_pub);
    if loading && !covered {
        steps.clear();
    } else if headless_ok && !covered {
        trace_merge_skip(id, origin, "headless-missing-cached-structure", &current);
        return None;
    }
    if ordinary_headless {
        #[cfg(feature = "appearance-trace")]
        trace_merge_skip(id, origin, "headless-all-structure-covered-proceed", &current);
    }
    let restoring = origin == Origin::PlayerRestore;
    if headless_restore || loading || (headless_arrival && delta(&current, &steps, hair_makeup::item_def_slot_pub).is_none()) {
        only_structure(&mut steps, hair_makeup::item_def_slot_pub);
    } else if restoring || handoff {
        only_face(&mut steps, hair_makeup::item_def_slot_pub);
    }
    let mix = steps.len();
    if handoff {
        steps.extend(hair);
    } else if origin == Origin::Arrival {
        steps.extend(hair_makeup::arrival_hair_steps(slot, &current));
    } else if origin == Origin::Play {
        if !hair_makeup::has_pending_groom_apply(now) {
            steps.extend(hair_makeup::play_hair_steps(slot, &current));
        }
    } else if headless_restore {
        steps.extend(lost_hair_steps(&current));
    } else if !restoring && !hair_makeup::has_pending_groom_apply(now) {
        if loading {
            steps.extend(hair_makeup::saved_hair_steps(slot, &current));
        } else {
            let mut grooming = hair_makeup::build_wardrobe_groom_restore_steps(slot, &current);
            if origin == Origin::Service {
                // Do not re-pin an accessory that the player just took off.
                grooming.retain(|s| {
                    hair_makeup::item_def_slot_pub(s.item).is_some_and(clothes::is_body_slot)
                });
            }
            steps.extend(grooming);
        }
    }
    // A hat or a bandana goes on: the hair stays.
    if !steps.iter().any(|s| s.add && hair_makeup::item_def_slot_pub(s.item) == Some(0x864B_03AE)) {
        let kept = hair_makeup::hat_hair_steps(slot, &current);
        for s in kept {
            if !steps.iter().any(|t| t.item == s.item || (t.add && s.add && hair_makeup::item_def_slot_pub(t.item) == hair_makeup::item_def_slot_pub(s.item))) { steps.push(s); }
        }
    }
    // Headwear goes on or off: the makeup stays too.
    if loading {
        hair_makeup::forget_own_makeup(slot, now + 5_000);
    } else {
        let kept = match origin {
            Origin::Arrival => hair_makeup::arrival_makeup_steps(slot, &current, now),
            Origin::Play | Origin::Service | Origin::Shop if !hair_makeup::has_pending_groom_apply(now) =>
                hair_makeup::headwear_makeup_steps(slot, &current),
            _ => Vec::new(),
        };
        for s in kept {
            let sl = hair_makeup::item_def_slot_pub(s.item);
            if !steps.iter().any(|t| hair_makeup::item_def_slot_pub(t.item) == sl) { steps.push(s); }
        }
    }
    if matches!(origin, Origin::Load | Origin::Arrival | Origin::Play) {
        hair_makeup::note_native_makeup(slot, &current);
    }
    let groom = steps.len() - mix;
    if include_pins
        && slot == CharacterSlot::Lucia
        && !wardrobe_studio::on_body_tab()
        && clothes::permits_preview_pins()
        && clothes::has_any_garment_piece(&current)
    {
        steps.extend(sdk::preview_pins(&current));
    }
    let pins = steps.len() - mix - groom;
    let seq = REPORTS.fetch_add(1, Ordering::Relaxed);
    if handoff || headless_restore || headless_arrival || seq < 12 || (seq < 180 && (!steps.is_empty() || destination.is_some())) {
        tracing::info!(
            "vi_body [live_preview]: {:?} {:?} mode={mode} req={id:#x} items={} mix={mix} groom={groom} pins={pins}",
            slot,
            origin,
            before.len()
        );
    }
    #[cfg(feature = "appearance-trace")]
    let trace = crate::appearance_trace::request_budget();
    #[cfg(feature = "appearance-trace")]
    if trace {
        crate::appearance_trace::request(id, "merge-input", &format!("{slot:?}/{origin:?}"), 0, &before, &steps, None);
    }
    if steps.is_empty() {
        trace_merge_skip(id, origin, "no-steps", &current);
        return None;
    }
    let Some((add, remove)) = delta(&current, &steps, hair_makeup::item_def_slot_pub) else {
        trace_merge_skip(id, origin, "delta-redundant-or-conflicting", &current);
        if seq < 180 {
            tracing::info!(
                "vi_body [live_preview]: skipped incomplete, conflicting or redundant edits"
            );
        }
        return None;
    };
    let put: extern "win64" fn(*const Pair, u32, u32, u32) -> u8 =
        unsafe { std::mem::transmute(b + clothes::RVA_REQ_ADD) };
    let take: extern "win64" fn(u32, u32) -> u8 =
        unsafe { std::mem::transmute(b + clothes::RVA_REQ_REMOVE) };
    let applied = locked(b, || {
        if snapshot(b, id, destination).as_ref() != Some(&before) {
            return false;
        }
        let mut rejected = Vec::new();
        for _ in 0..=4 {
            let keep = |item| !hair_makeup::item_def_slot_pub(item).is_some_and(|sl| rejected.contains(&sl));
            let adds: Vec<_> = add.iter().copied().filter(|p| keep(p[0])).collect();
            let removes: Vec<_> = remove.iter().copied().filter(|p| keep(p[0])).collect();
            if adds.is_empty() && removes.is_empty() { return false; }
            let failed = Cell::new(None);
            let ok = apply_delta(
                &before, &adds, &removes,
                |p| {
                    let ok = put(&p, id, 0, 0) != 0;
                    if !ok {
                        failed.set(hair_makeup::item_def_slot_pub(p[0]));
                    }
                    ok
                },
                |it| take(it, id) != 0,
            );
            if ok { return true; }
            // Retry only if the rollback restored the exact native list and the
            // failed slot is cosmetic; never continue after a structural rejection.
            let Some(sl) = failed.get().filter(|&sl| hair_makeup::recoverable_groom_slot(sl)) else { return false; };
            if rejected.contains(&sl) || snapshot(b, id, destination).as_ref() != Some(&before) { return false; }
            rejected.push(sl);
            if seq < 180 { tracing::warn!("vi_body [live_preview]: skipped rejected cosmetic slot={sl:#010x}"); }
        }
        false
    });
    #[cfg(feature = "appearance-trace")]
    if trace {
        let after = locked(b, || snapshot(b, id, destination));
        crate::appearance_trace::request(id, if applied { "merge-accepted" } else { "merge-rejected" }, &format!("{slot:?}/{origin:?}"), 0, &before, &steps, after.as_deref());
    }
    if !applied && seq < 180 {
        tracing::warn!(
            "vi_body [live_preview]: request changed or native edit rejected for {:?}",
            slot
        );
    }
    Some(applied)
}

type Submit = extern "win64" fn(u32, u8, usize, usize) -> u32;
extern "win64" fn submit(id: u32, mode: u8, ok: usize, fail: usize) -> u32 {
    let original: Submit = unsafe { std::mem::transmute(SUBMIT.load(Ordering::Acquire)) };
    let changed = LAST.take().and_then(|a| compose(a, id, mode, ok, fail));
    let result = original(id, mode, ok, fail);
    if changed == Some(true) && REPORTS.load(Ordering::Relaxed) <= 180 {
        tracing::info!(
            "vi_body [live_preview]: merged request={id:#x} submit_ok={}",
            result as u8 != 0
        );
    }
    result
}

pub(crate) fn install(base: usize) {
    native::install(base);
    // Five complete bytes: push r14, push rsi, push rdi, push rbx.
    let result = unsafe {
        detour::detour_or_chain(
            base + clothes::RVA_REQ_SUBMIT,
            &[0x41, 0x56, 0x56, 0x57, 0x53],
            &[],
            submit as *const () as usize,
            &SUBMIT,
        )
    };
    match result {
        Ok(kind) => tracing::info!("vi_body [live_preview]: submit hook installed ({kind})"),
        Err(e) => tracing::warn!("vi_body [live_preview]: unavailable: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use body_details::SLOT_HEADS;
    use std::cell::RefCell;

    #[test]
    fn player_restore_preserves_clothing_and_grooming_and_manual_skin() {
        let mut steps: Vec<_> = (1..=6)
            .map(|item| Step {
                item,
                variant: 1,
                add: item != 1,
            })
            .collect();
        only_face(&mut steps, |item| match item {
            1 | 2 => Some(SLOT_HEADS),
            3 => Some(body_details::SLOT_EYES),
            4 => Some(body_details::SLOT_BODYUPPERS),
            5 => Some(0x864b_03ae),
            _ => None,
        });
        assert_eq!(
            steps.iter().map(|s| s.item).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn exclude_player_stale_handles_explicit_edits_and_menu_exit() {
        let a = Attachment {
            id: 0x10020,
            ped: 2,
            player: 1,
            handle: 3,
            origin: Origin::External,
        };
        assert!(accept(a, a.id, Some(1), true));
        assert!(!accept(a, 0x20020, Some(1), true));
        assert!(!accept(a, a.id, Some(2), true));
        assert!(!accept(a, a.id, Some(1), false));
        assert!(!accept(Attachment { ped: 1, ..a }, a.id, Some(1), true));
        assert!(!accept(
            Attachment {
                origin: Origin::Edit,
                ..a
            },
            a.id,
            Some(1),
            true
        ));
        assert_eq!(
            source(6, 0x03eb_5010, 0x03eb_47c0, Origin::External),
            Some(true)
        );
        assert_eq!(source(6, 0, 0, Origin::External), None);
        assert_eq!(
            source(
                1,
                clothes::RVA_CB1_INVOKE,
                clothes::RVA_CB2_INVOKE,
                Origin::Edit
            ),
            None
        );
        assert_eq!(
            source(
                1,
                clothes::RVA_CB1_INVOKE,
                clothes::RVA_CB2_INVOKE,
                Origin::Background
            ),
            Some(true)
        );
    }

    fn step(item: u32, variant: u32, add: bool) -> Step {
        Step { item, variant, add }
    }
    #[test]
    fn face_tattoo_and_top_share_one_delta_with_new_pants_untouched() {
        let cur = [
            WornPiece {
                item: 1,
                variant: 1,
                slot: SLOT_HEADS,
            },
            WornPiece {
                item: 2,
                variant: 7,
                slot: 0x917311a8,
            },
            WornPiece {
                item: 3,
                variant: 4,
                slot: 98,
            },
        ];
        let steps = [
            step(1, 1, false),
            step(4, 1, true),
            step(5, 1, true),
            step(5, 1, true),
            step(6, 1, true),
            step(3, 4, true),
        ];
        let slots = |i| Some(if i == 4 { SLOT_HEADS } else { 99 });
        let (add, rm) = delta(&cur, &steps, slots).unwrap();
        assert_eq!(rm, vec![[1, 1]]);
        assert_eq!(add, vec![[4, 1], [5, 1], [6, 1]]);
        assert!(delta(&cur, &steps[..1], slots).is_none());
        assert!(delta(&cur, &steps, |_| None).is_none());
        assert!(delta(&cur, &[step(3, 4, true)], slots).is_none());
        assert!(delta(&cur, &[step(3, 4, true), step(3, 6, true)], slots).is_none());
    }

    #[test]
    fn rejection_reverts_adds_and_swatch_before_any_head_removal() {
        let old = [[1, 1], [2, 5]];
        let items = RefCell::new(old.to_vec());
        let ok = apply_delta(
            &old,
            &[[2, 6], [3, 1], [4, 7]],
            &[[1, 1]],
            |p| {
                if p[0] == 4 {
                    return false;
                }
                let mut v = items.borrow_mut();
                if let Some(it) = v.iter_mut().find(|it| it[0] == p[0]) {
                    *it = p;
                } else {
                    v.push(p);
                }
                true
            },
            |id| {
                assert_ne!(id, 1);
                items.borrow_mut().retain(|p| p[0] != id);
                true
            },
        );
        assert!(!ok);
        assert_eq!(&*items.borrow(), &old);
    }

    #[test]
    fn never_overflow_the_native_request_or_edit_ambiguous_duplicates() {
        let mut items: Vec<_> = (1..=255)
            .map(|item| WornPiece {
                item,
                slot: 2,
                variant: 3,
            })
            .collect();
        let steps = [step(256, 1, true)];
        assert!(delta(&items, &steps, |_| Some(2)).is_none());
        items.pop();
        assert!(delta(&items, &steps, |_| Some(2)).is_some());
        items[0].item = 2;
        assert!(delta(&items, &steps, |_| Some(2)).is_none());
    }
}
