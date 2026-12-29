//! Keeps the chosen hair available.
//!
//! A hairstyle taken from another character is defined in that character's files, which the game
//! unloads when nobody nearby needs them. From then on nothing can put the hair back on (after the
//! wardrobe rebuilt the look, for example) until those files happen to be loaded again. So: find
//! out once which character a hairstyle is from, remember it, and ask for its files again as soon
//! as its definition is gone. Only files are requested here; nothing is put on anybody.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use body_core::CharacterSlot;

use crate::{char_mix, hair_makeup, rva, state, wardrobe_naked};

/// A character's model and which of its looks.
pub(crate) type Source = (u64, u32);

const TICK_MS: u64 = 200;
const BATCH: usize = 8;
const BATCH_MS: u64 = 500;
/// After everything was tried without finding it.
const SEARCH_AGAIN_MS: u64 = 300_000;
/// A remembered source that did not bring the item back in so many requests is wrong.
const MOST_REQUESTS: u32 = 5;
const REQUEST_MS: u64 = 1500;
const LEARN_EACH_TICK: usize = 4;
const LEARN_PASSES: u32 = 3;

/// Asked first: where the player's own files had shown other characters' hair before.
const LIKELY: [u64; 10] = [
    0x2fe6_4dea_52dc_13eb,
    0x30f6_02cd_4a50_2db8,
    0x5cd5_5589_d742_7c79,
    0x138d_0fad_85de_3de1,
    0x0c84_aba1_da98_953e,
    0xda3d_607f_0cd5_5424,
    0x55d9_7bb8_3a6a_9710,
    0x833a_37c2_8af1_c140,
    0xe80f_ccc0_d913_ff5f,
    0x0f44_9c92_0c32_c876,
];

/// The order in which the characters are tried: the likely ones, then all, then their second looks.
fn search_order(roster: &[u64]) -> Vec<Source> {
    let first = LIKELY.iter().copied().filter(|k| roster.contains(k));
    let rest = roster.iter().copied().filter(|k| !LIKELY.contains(k));
    let all: Vec<u64> = first.chain(rest).collect();
    (0..2).flat_map(|look| all.iter().map(move |&k| (k, look))).collect()
}

#[derive(Default)]
struct Hunt {
    order: Vec<Source>,
    next: usize,
    recent: VecDeque<Vec<Source>>,
    last_ms: u64,
    given_up_ms: Option<u64>,
}

impl Hunt {
    /// The next characters to ask for, if it is time.
    fn batch(&mut self, roster: &[u64], now: u64) -> Vec<Source> {
        if self.given_up_ms.is_some_and(|t| now.saturating_sub(t) < SEARCH_AGAIN_MS) {
            return Vec::new();
        }
        if self.given_up_ms.take().is_some() || self.order.is_empty() {
            *self = Self { order: search_order(roster), ..Self::default() };
        }
        if self.order.is_empty() || (self.last_ms != 0 && now.saturating_sub(self.last_ms) < BATCH_MS) {
            return Vec::new();
        }
        self.last_ms = now;
        let end = (self.next + BATCH).min(self.order.len());
        let batch = self.order[self.next..end].to_vec();
        self.next = end;
        if batch.is_empty() {
            self.given_up_ms = Some(now);
        } else {
            self.recent.push_front(batch.clone());
            self.recent.truncate(6);
        }
        batch
    }

    /// The item has appeared: from the one whose look has it, else from any of the last asked for.
    fn found(&self, has: impl Fn(Source) -> bool) -> Vec<Source> {
        let recent = self.recent.iter().flatten().copied();
        match recent.clone().find(|&s| has(s)) {
            Some(s) => vec![s],
            None => recent.take(2 * BATCH).collect(),
        }
    }
}

#[derive(Default)]
struct Item {
    hunt: Option<Hunt>,
    learn_next: usize,
    learn_passes: u32,
    requests: u32,
    last_request_ms: u64,
    missing_since: Option<u64>,
}

#[derive(Default)]
struct Memory {
    loaded: bool,
    known: BTreeMap<u32, Vec<Source>>,
    items: BTreeMap<u32, Item>,
    last_tick_ms: u64,
}

static MEMORY: Mutex<Option<Memory>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    state::store_root().join("hair_sources.json")
}

fn to_text(known: &BTreeMap<u32, Vec<Source>>) -> String {
    let map: serde_json::Map<String, serde_json::Value> = known
        .iter()
        .map(|(item, from)| {
            let from: Vec<String> = from.iter().map(|(k, l)| format!("{k:#018x}:{l}")).collect();
            (format!("{item:#010x}"), from.into())
        })
        .collect();
    serde_json::to_string_pretty(&map).unwrap_or_default()
}

fn from_text(text: &str) -> BTreeMap<u32, Vec<Source>> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(text) else { return BTreeMap::new() };
    let source = |v: &serde_json::Value| {
        let (key, look) = v.as_str()?.split_once(':')?;
        Some((u64::from_str_radix(key.strip_prefix("0x")?, 16).ok()?, look.parse().ok()?))
    };
    map.iter()
        .filter_map(|(item, from)| {
            let item = u32::from_str_radix(item.strip_prefix("0x")?, 16).ok()?;
            let from: Vec<Source> = from.as_array()?.iter().filter_map(source).collect();
            (!from.is_empty()).then_some((item, from))
        })
        .collect()
}

fn save(known: &BTreeMap<u32, Vec<Source>>) {
    if let Err(e) = std::fs::write(file(), to_text(known)) {
        tracing::warn!("vi_body [hair_source]: not saved: {e}");
    }
}

/// Every script frame, for the character being played.
pub(crate) fn tick(now: u64) {
    let mut guard = MEMORY.lock().unwrap_or_else(|e| e.into_inner());
    let memory = guard.get_or_insert_with(Memory::default);
    if now.saturating_sub(memory.last_tick_ms) < TICK_MS || !state::is_enabled() {
        return;
    }
    memory.last_tick_ms = now;
    let Some(ped) = rva::local_player_ped() else { return };
    let Some(slot) = rva::identify_ped(ped) else { return };
    let Some((target, _)) = rva::ped_model_key64(ped).and_then(rva::lookup_model) else { return };
    if !memory.loaded {
        memory.loaded = true;
        memory.known = from_text(&std::fs::read_to_string(file()).unwrap_or_default());
    }
    for item in hair_makeup::saved_hair_items(slot) {
        if wardrobe_naked::item_def_exists(item) {
            memory.present(item, slot, now);
        } else {
            memory.missing(item, slot, target, now);
        }
    }
}

impl Memory {
    fn present(&mut self, item: u32, slot: CharacterSlot, now: u64) {
        let this = self.items.entry(item).or_default();
        if let Some(since) = this.missing_since.take() {
            tracing::info!("vi_body [hair_source]: {item:#010x} is available again after {} ms", now.saturating_sub(since));
        }
        this.requests = 0;
        let learned = if let Some(hunt) = this.hunt.take() {
            hunt.found(|(key, look)| char_mix::look_has_item(key, look, item))
        } else if self.known.contains_key(&item) || this.learn_passes >= LEARN_PASSES {
            return;
        } else {
            // Nobody has to be asked for: whose loaded look has it?
            let order = search_order(&char_mix::roster_keys(slot));
            let end = (this.learn_next + LEARN_EACH_TICK).min(order.len());
            let hit = order[this.learn_next.min(end)..end].iter().copied().find(|&(key, look)| char_mix::look_has_item(key, look, item));
            this.learn_next = end;
            if end == order.len() && !order.is_empty() {
                this.learn_next = 0;
                this.learn_passes += 1;
            }
            hit.into_iter().collect()
        };
        if !learned.is_empty() {
            tracing::info!("vi_body [hair_source]: {item:#010x} comes from {learned:x?}");
            self.known.insert(item, learned);
            save(&self.known);
        }
    }

    fn missing(&mut self, item: u32, slot: CharacterSlot, target: u32, now: u64) {
        let this = self.items.entry(item).or_default();
        if this.missing_since.is_none() {
            this.missing_since = Some(now);
            tracing::info!("vi_body [hair_source]: the game unloaded {item:#010x} (known source: {})", self.known.contains_key(&item));
        }
        if let Some(from) = self.known.get(&item) {
            if this.last_request_ms != 0 && now.saturating_sub(this.last_request_ms) < REQUEST_MS {
                return;
            }
            if this.requests < MOST_REQUESTS {
                this.requests += 1;
                this.last_request_ms = now;
                for &(key, look) in from {
                    char_mix::request_source_again(target, key, look, now);
                }
                return;
            }
            tracing::info!("vi_body [hair_source]: the remembered source did not bring {item:#010x} back, looking anew");
            self.known.remove(&item);
            this.requests = 0;
        }
        let roster = char_mix::roster_keys(slot);
        for (key, look) in this.hunt.get_or_insert_with(Hunt::default).batch(&roster, now) {
            char_mix::request_source_again(target, key, look, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everybody_is_asked_once_and_the_likely_first() {
        let roster: Vec<u64> = (1..=20).chain([LIKELY[3]]).collect();
        let mut hunt = Hunt::default();
        let (mut asked, mut now) = (Vec::new(), 1_000);
        loop {
            let batch = hunt.batch(&roster, now);
            if batch.is_empty() {
                break;
            }
            assert!(hunt.batch(&roster, now + 1).is_empty(), "too early");
            asked.extend(batch);
            now += BATCH_MS;
        }
        assert_eq!(asked[0], (LIKELY[3], 0));
        assert_eq!(asked.len(), 42);
        let mut once = asked.clone();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), 42);
        assert!(hunt.batch(&roster, now + SEARCH_AGAIN_MS - 1).is_empty());
        assert_eq!(hunt.batch(&roster, now + SEARCH_AGAIN_MS).len(), BATCH);
    }

    #[test]
    fn the_source_is_the_one_whose_look_has_the_item() {
        let roster: Vec<u64> = (1..=40).collect();
        let mut hunt = Hunt::default();
        for i in 0..4 {
            hunt.batch(&roster, 1_000 + i * BATCH_MS);
        }
        assert_eq!(hunt.found(|s| s == (5, 0)), [(5, 0)]);
        let unsure = hunt.found(|_| false);
        assert_eq!(unsure.len(), 16);
        assert!(unsure.contains(&(32, 0)) && !unsure.contains(&(5, 0)));
    }

    #[test]
    fn no_characters_yet_is_not_a_failed_search() {
        let mut hunt = Hunt::default();
        assert!(hunt.batch(&[], 1_000).is_empty());
        assert_eq!(hunt.batch(&[7], 1_200), [(7, 0), (7, 1)]);
    }

    #[test]
    fn the_file_reads_back() {
        let known = BTreeMap::from([(0xd0ca_3df5, vec![(LIKELY[0], 0), (9, 1)]), (1, vec![(2, 0)])]);
        assert_eq!(from_text(&to_text(&known)), known);
        assert!(from_text("{\"0x1\": [\"x\"], \"b\": 3}").is_empty());
        assert!(from_text("broken").is_empty());
    }
}
