//! Temporary, opt-in, read-only tracing. Not compiled into ordinary builds.
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::sync::atomic::{AtomicU32, Ordering};
use crate::wardrobe_naked::{Step, WornPiece};

static WORN_LOGS: AtomicU32 = AtomicU32::new(0);
static REQUEST_LOGS: AtomicU32 = AtomicU32::new(0);
static LAST: LazyLock<Mutex<HashMap<(usize, u32), Vec<(u32,u32,u32)>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const MAX_WORN_LOGS: u32 = 180;
const MAX_REQ_LOGS: u32 = 220;

fn normalized(worn: &[WornPiece]) -> Vec<(u32,u32,u32)> {
    let mut v: Vec<_> = worn.iter().take(255).map(|w| (w.slot,w.item,w.variant)).collect();
    v.sort_unstable();
    v
}

pub(crate) fn worn(ped: usize, handle: u32, player: bool, stage: &str, pieces: &[WornPiece]) {
    if WORN_LOGS.load(Ordering::Relaxed) >= MAX_WORN_LOGS || pieces.is_empty() { return; }
    let v = normalized(pieces);
    let Ok(mut map) = LAST.try_lock() else { return; };
    let key = (ped, handle);
    if map.get(&key) == Some(&v) { return; }
    if map.len() >= 32 && !map.contains_key(&key) { map.clear(); }
    let before = map.insert(key, v.clone()).unwrap_or_default();
    drop(map);
    let added: Vec<_> = v.iter().filter(|e| !before.contains(e)).copied().collect();
    let removed: Vec<_> = before.iter().filter(|e| !v.contains(e)).copied().collect();
    let hair = v.iter().find(|(s,_,_)| *s == 0x864b03ae);
    let color = v.iter().find(|(s,_,_)| *s == 0x83bc550a);
    if WORN_LOGS.fetch_add(1, Ordering::Relaxed) < MAX_WORN_LOGS {
        tracing::info!("vi_body [trace-worn] ms={} stage={stage} ped={ped:#x} handle={handle:#x} player={player} hair={hair:x?} color={color:x?} total={} added={added:x?} removed={removed:x?} full={v:x?}", crate::now_ms(), v.len());
    }
}

pub(crate) fn request_budget() -> bool {
    REQUEST_LOGS.fetch_add(1, Ordering::Relaxed) < MAX_REQ_LOGS
}

pub(crate) fn request(id: u32, stage: &str, source: &str, ped: usize, before: &[[u32;2]], steps: &[Step], after: Option<&[[u32;2]]>) {
    let edits: Vec<_> = steps.iter().take(255).map(|s| (s.add,s.item,s.variant)).collect();
    let cut = before.len().min(255);
    let after = after.map(|p| &p[..p.len().min(255)]);
    tracing::info!("vi_body [trace-request] ms={} stage={stage} source={source} ped={ped:#x} id={id:#x} before={:x?} steps={edits:x?} after={after:x?}", crate::now_ms(), &before[..cut]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized_snapshot_is_order_independent() {
        let a=WornPiece {slot: 1,item: 2,variant: 3};
        let b=WornPiece {slot: 4,item: 5,variant: 6};
        assert_eq!(normalized(&[a,b]),normalized(&[b,a]));
        assert_eq!(normalized(&[a]),vec![(1,2,3)]);
    }
}
