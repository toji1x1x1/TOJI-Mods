//! The "Mod Settings" screen's contents: every mod's live switches, sliders and choices, registered
//! by the mods themselves at start. A switch or slider acts at once (the mod's own `set`) and its
//! value is kept in `toji.ini`, read back at the next start. The file is `BBC_MODS_INI` if set,
//! else `mods\toji.ini` in the launcher's folder (the old `mods.ini` there is copied into it once).

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, OnceLock};

/// One switch of a mod.
#[derive(Clone, Copy)]
pub struct Switch {
    /// The mod's name: its tab on the screen.
    pub group: &'static str,
    /// Unique key, also its `mods.ini` key (e.g. `free_combat.on`).
    pub key: &'static str,
    pub label: &'static str,
    /// One line of help.
    pub help: &'static str,
    /// The switch's value now.
    pub get: fn() -> bool,
    /// Turns it on or off; the mod reacts at once.
    pub set: fn(bool),
}

/// C-ABI callback variant for external plugin DLLs (`mods/*.dll`).
#[derive(Clone, Copy)]
pub enum SwitchKind {
    Rust { get: fn() -> bool, set: fn(bool) },
    C { get: extern "C" fn() -> bool, set: extern "C" fn(bool) },
}

#[derive(Clone, Copy)]
pub struct SwitchEntry {
    pub group: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: SwitchKind,
}

impl SwitchEntry {
    pub fn get(self) -> bool {
        match self.kind {
            SwitchKind::Rust { get, .. } => get(),
            SwitchKind::C { get, .. } => get(),
        }
    }

    pub fn set(self, v: bool) {
        match self.kind {
            SwitchKind::Rust { set, .. } => set(v),
            SwitchKind::C { set, .. } => set(v),
        }
    }
}

static SWITCHES: Mutex<Vec<SwitchEntry>> = Mutex::new(Vec::new());

/// One numeric slider of a mod (a native slider bar, persisted as an integer in `mods.ini`).
#[derive(Clone, Copy)]
pub struct Slider {
    /// The mod's name: its tab on the screen (shared with its switches and choices, if any).
    pub group: &'static str,
    /// Unique key, also its `mods.ini` key.
    pub key: &'static str,
    pub label: &'static str,
    /// One line of help.
    pub help: &'static str,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    /// Unit appended to every value shown in the label and on the bar (for example `"%"`).
    pub suffix: &'static str,
    /// Maps an older on/off `mods.ini` value (`1` / `on` / `true`) to a slider strength.
    pub legacy_on: Option<i32>,
    /// The slider's value now.
    pub get: fn() -> i32,
    /// Sets the value; the mod reacts at once.
    pub set: fn(i32),
}

#[derive(Clone, Copy)]
pub enum SliderKind {
    Rust { get: fn() -> i32, set: fn(i32) },
    C { get: extern "C" fn() -> i32, set: extern "C" fn(i32) },
}

#[derive(Clone, Copy)]
pub struct SliderEntry {
    pub group: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub suffix: &'static str,
    pub legacy_on: Option<i32>,
    pub kind: SliderKind,
}

impl SliderEntry {
    fn step(self) -> i64 {
        i64::from(self.step.max(1))
    }

    pub fn max_steps(self) -> usize {
        let span = i64::from(self.max.max(self.min)) - i64::from(self.min);
        (span / self.step()).min(i64::from(i32::MAX)) as usize
    }

    pub fn value_at(self, index: usize) -> i32 {
        (i64::from(self.min) + index.min(self.max_steps()) as i64 * self.step()) as i32
    }

    pub fn index_of(self, value: i32) -> usize {
        let offset = i64::from(value.max(self.min)) - i64::from(self.min);
        let nearest = (offset + self.step() / 2) / self.step();
        (nearest as usize).min(self.max_steps())
    }

    pub fn get(self) -> i32 {
        match self.kind {
            SliderKind::Rust { get, .. } => get(),
            SliderKind::C { get, .. } => get(),
        }
    }

    pub fn set(self, value: i32) {
        match self.kind {
            SliderKind::Rust { set, .. } => set(value),
            SliderKind::C { set, .. } => set(value),
        }
    }

    fn normalize(self, value: i32) -> i32 {
        self.value_at(self.index_of(value))
    }
}

static SLIDERS: Mutex<Vec<SliderEntry>> = Mutex::new(Vec::new());

/// One multi-value row of a mod (a selector: Left / Right step through `values`). The mod keeps its own value, unless
/// it registers the row with [`register_saved_choice`]; the screen reads `values` and `get` each time it is built, so
/// the list may change.
#[derive(Clone, Copy)]
pub struct Choice {
    /// The mod's name: its tab on the screen (shared with its switches, if any).
    pub group: &'static str,
    /// Unique key.
    pub key: &'static str,
    pub label: &'static str,
    /// One line of help.
    pub help: &'static str,
    /// The values shown, in order.
    pub values: fn() -> Vec<String>,
    /// The index of the value now.
    pub get: fn() -> usize,
    /// Sets the value by index; the mod reacts at once.
    pub set: fn(usize),
}

pub type CValuesPush = extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize);
pub type CValuesFn = extern "C" fn(ctx: *mut c_void, push: CValuesPush);

#[derive(Clone, Copy)]
pub enum ChoiceKind {
    Rust {
        values: fn() -> Vec<String>,
        get: fn() -> usize,
        set: fn(usize),
    },
    C {
        values: CValuesFn,
        get: extern "C" fn() -> usize,
        set: extern "C" fn(usize),
    },
}

#[derive(Clone, Copy)]
pub struct ChoiceEntry {
    pub group: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: ChoiceKind,
    /// Kept in the settings file, by the text of its value.
    pub saved: bool,
}

impl ChoiceEntry {
    pub fn values(self) -> Vec<String> {
        match self.kind {
            ChoiceKind::Rust { values, .. } => values(),
            ChoiceKind::C { values, .. } => {
                extern "C" fn push_str(ctx: *mut c_void, ptr: *const u8, len: usize) {
                    if ctx.is_null() || ptr.is_null() {
                        return;
                    }
                    // SAFETY: `ctx` is `&mut Vec<String>` created below; `ptr..ptr+len` is UTF-8 from the plugin.
                    let out = unsafe { &mut *(ctx as *mut Vec<String>) };
                    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
                    if let Ok(s) = std::str::from_utf8(bytes) {
                        out.push(s.to_owned());
                    }
                }
                let mut out: Vec<String> = Vec::new();
                values((&mut out as *mut Vec<String>).cast(), push_str);
                out
            }
        }
    }

    pub fn get(self) -> usize {
        match self.kind {
            ChoiceKind::Rust { get, .. } => get(),
            ChoiceKind::C { get, .. } => get(),
        }
    }

    pub fn set(self, idx: usize) {
        match self.kind {
            ChoiceKind::Rust { set, .. } => set(idx),
            ChoiceKind::C { set, .. } => set(idx),
        }
    }
}

static CHOICES: Mutex<Vec<ChoiceEntry>> = Mutex::new(Vec::new());
/// The groups (tabs) in the order their first switch or choice was registered.
static ORDER: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

fn note_group(group: &'static str) {
    let mut order = ORDER.lock().unwrap_or_else(|e| e.into_inner());
    if !order.contains(&group) {
        order.push(group);
    }
}

/// Registers a mod's multi-value row (call from the mod's install).
pub fn register_choice(choice: Choice) {
    register_choice_entry(rust_choice(choice, false));
}

/// As [`register_choice`], for a mod that does not keep the value itself: it is written to the settings file, and
/// a value saved earlier is applied now. Not for rows that start an action.
pub fn register_saved_choice(choice: Choice) {
    let entry = rust_choice(choice, true);
    if let Some(raw) = saved_raw_value(entry.key)
        && let Some(index) = choice_index(&entry.values(), &raw)
    {
        entry.set(index);
    }
    register_choice_entry(entry);
    start_saver();
    wake_saver();
}

fn rust_choice(choice: Choice, saved: bool) -> ChoiceEntry {
    ChoiceEntry {
        group: choice.group,
        key: choice.key,
        label: choice.label,
        help: choice.help,
        kind: ChoiceKind::Rust { values: choice.values, get: choice.get, set: choice.set },
        saved,
    }
}

/// The text is saved, not the position, so a list that changed cannot select another value.
fn choice_index(values: &[String], raw: &str) -> Option<usize> {
    values.iter().position(|v| v.trim() == raw.trim())
}

/// Registers a C-ABI multi-value row from an external plugin DLL.
pub fn register_c_choice(
    group: &'static str,
    key: &'static str,
    label: &'static str,
    help: &'static str,
    values: CValuesFn,
    get: extern "C" fn() -> usize,
    set: extern "C" fn(usize),
) {
    register_choice_entry(ChoiceEntry {
        group,
        key,
        label,
        help,
        kind: ChoiceKind::C { values, get, set },
        saved: false,
    });
}

fn register_choice_entry(entry: ChoiceEntry) {
    note_group(entry.group);
    let mut list = CHOICES.lock().unwrap_or_else(|e| e.into_inner());
    if !list.iter().any(|c| c.key == entry.key) {
        list.push(entry);
    }
}

/// Every tab: (group, its switches, its choices, its sliders), groups in registration order.
pub fn tabs() -> Vec<(&'static str, Vec<SwitchEntry>, Vec<ChoiceEntry>, Vec<SliderEntry>)> {
    let order = ORDER.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let switches = switches().clone();
    let choices = CHOICES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let sliders = SLIDERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    order
        .into_iter()
        .map(|g| {
            (
                g,
                switches.iter().filter(|s| s.group == g).copied().collect(),
                choices.iter().filter(|c| c.group == g).copied().collect(),
                sliders.iter().filter(|s| s.group == g).copied().collect(),
            )
        })
        .collect()
}

/// Sets a slider by its value index; false for an unknown key or index.
pub fn set_slider_index(key: &str, index: usize) -> bool {
    let found = SLIDERS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|s| s.key == key).copied();
    let Some(s) = found else {
        return false;
    };
    if index > s.max_steps() {
        return false;
    }
    let value = s.value_at(index);
    if s.get() != value {
        s.set(value);
        tracing::info!("mod settings: {key} = {value}{}", s.suffix);
        wake_saver();
    }
    true
}

/// Registers a mod's numeric slider (call from the mod's install), applying its `mods.ini` value if any.
pub fn register_slider(slider: Slider) {
    register_slider_entry(SliderEntry {
        group: slider.group,
        key: slider.key,
        label: slider.label,
        help: slider.help,
        min: slider.min,
        max: slider.max,
        step: slider.step,
        suffix: slider.suffix,
        legacy_on: slider.legacy_on,
        kind: SliderKind::Rust { get: slider.get, set: slider.set },
    });
}

/// Registers a C-ABI numeric slider from an external plugin DLL, applying its `mods.ini` value if any.
#[allow(clippy::too_many_arguments)]
pub fn register_c_slider(
    group: &'static str,
    key: &'static str,
    label: &'static str,
    help: &'static str,
    min: i32,
    max: i32,
    step: i32,
    suffix: &'static str,
    legacy_on: Option<i32>,
    get: extern "C" fn() -> i32,
    set: extern "C" fn(i32),
) {
    register_slider_entry(SliderEntry {
        group,
        key,
        label,
        help,
        min,
        max,
        step,
        suffix,
        legacy_on,
        kind: SliderKind::C { get, set },
    });
}

fn register_slider_entry(entry: SliderEntry) {
    note_group(entry.group);
    if let Some(raw) = saved_raw_value(entry.key) {
        entry.set(parse_slider_value(&raw, entry));
    }
    let mut list = SLIDERS.lock().unwrap_or_else(|e| e.into_inner());
    if !list.iter().any(|s| s.key == entry.key) {
        list.push(entry);
    }
    drop(list);
    start_saver();
    wake_saver();
}

/// Sets a choice by key; false for an unknown key or index.
pub fn set_choice(key: &str, index: usize) -> bool {
    let found = CHOICES.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|c| c.key == key).copied();
    let Some(c) = found else {
        return false;
    };
    if index >= c.values().len() {
        return false;
    }
    if c.get() != index {
        c.set(index);
        tracing::info!("mod settings: {key} = {index}");
        if c.saved {
            wake_saver();
        }
    }
    true
}

fn switches() -> std::sync::MutexGuard<'static, Vec<SwitchEntry>> {
    SWITCHES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Registers a mod's switch (call from the mod's install), applying its `mods.ini` value if any.
pub fn register(switch: Switch) {
    register_entry(SwitchEntry {
        group: switch.group,
        key: switch.key,
        label: switch.label,
        help: switch.help,
        kind: SwitchKind::Rust { get: switch.get, set: switch.set },
    });
}

/// Registers a C-ABI switch from an external plugin DLL, applying its `mods.ini` value if any.
pub fn register_c_switch(
    group: &'static str,
    key: &'static str,
    label: &'static str,
    help: &'static str,
    get: extern "C" fn() -> bool,
    set: extern "C" fn(bool),
) {
    register_entry(SwitchEntry {
        group,
        key,
        label,
        help,
        kind: SwitchKind::C { get, set },
    });
}

fn register_entry(entry: SwitchEntry) {
    note_group(entry.group);
    if let Some(on) = saved_value(entry.key) {
        entry.set(on);
    }
    let mut list = switches();
    if !list.iter().any(|s| s.key == entry.key) {
        list.push(entry);
    }
    drop(list);
    start_saver();
    wake_saver();
}

/// The switches, grouped by mod in registration order: (mod name, its switches).
pub fn groups() -> Vec<(&'static str, Vec<SwitchEntry>)> {
    let mut out: Vec<(&'static str, Vec<SwitchEntry>)> = Vec::new();
    for s in switches().iter() {
        match out.iter_mut().find(|(g, _)| *g == s.group) {
            Some((_, v)) => v.push(*s),
            None => out.push((s.group, vec![*s])),
        }
    }
    out
}

/// Sets a switch by key; false for an unknown key. Cheap: the file is written later, off this thread.
pub fn set(key: &str, on: bool) -> bool {
    let found = switches().iter().find(|s| s.key == key).copied();
    let Some(s) = found else {
        return false;
    };
    if s.get() != on {
        s.set(on);
        tracing::info!("mod settings: {key} = {}", if on { "on" } else { "off" });
        wake_saver();
    }
    true
}

fn launcher_root_from_exe(exe: &std::path::Path) -> Option<PathBuf> {
    let dir = exe.parent()?;
    let tequila_native = dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("native"))
        && exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("tequila-native.exe") || n.eq_ignore_ascii_case("tequila.exe"));
    if tequila_native || dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
        dir.parent().map(PathBuf::from).or_else(|| Some(dir.to_path_buf()))
    } else {
        Some(dir.to_path_buf())
    }
}

fn launcher_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    launcher_root_from_exe(&exe)
}

fn ini_override() -> Option<PathBuf> {
    std::env::var_os("BBC_MODS_INI").and_then(own_ini)
}

/// Tequila 1.0 sets the variable to an old `mods.ini` if one is left: ours is `toji.ini`, which has its values already.
pub fn own_ini(path: std::ffi::OsString) -> Option<PathBuf> {
    let path = PathBuf::from(path);
    path.file_name().is_some_and(|n| !n.eq_ignore_ascii_case("mods.ini")).then_some(path)
}

fn ini_path() -> Option<PathBuf> {
    static MIGRATED: std::sync::Once = std::sync::Once::new();
    if let Some(p) = ini_override() {
        return Some(p);
    }
    let root = launcher_root()?;
    let path = root.join("mods").join("toji.ini");
    MIGRATED.call_once(|| {
        match migrate_ini(&root.join("mods.ini"), &path) {
            Ok(true) => tracing::info!("mod settings: mods.ini copied to {}", path.display()),
            Ok(false) => {}
            Err(e) => tracing::warn!("mod settings: mods.ini not copied to {}: {e}", path.display()),
        }
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Some(clean) = without_retired(&text)
            && let Err(e) = write_whole(&path, &clean)
        {
            tracing::warn!("mod settings: old entries not removed: {e}");
        }
    });
    Some(path)
}

/// False in the DLL people get: it is built without the detailed log lines (feature `quiet` of `payload`).
pub fn full_log() -> bool {
    tracing::level_filters::STATIC_MAX_LEVEL >= tracing::level_filters::LevelFilter::INFO
}

/// Settings of mods that are no longer here, and those that go by another name now so that the old default does not stay.
const RETIRED_KEYS: [&str; 3] = ["bbcvi_hook.enabled", "first_person.enabled", "lucia_emotes.move_to_cancel"];

/// The same text without the retired keys and the titles they leave empty. None if it has none.
fn without_retired(text: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    let mut found = false;
    let mut lines = text.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        if !line.split_once('=').is_some_and(|(key, _)| RETIRED_KEYS.contains(&key.trim())) {
            out.push(line);
            continue;
        }
        found = true;
        let ends = lines.peek().is_none_or(|next| next.trim().is_empty() || next.starts_with(';'));
        if ends && out.last().is_some_and(|last| last.starts_with("; ")) {
            out.pop();
            if out.last().is_some_and(|last| last.trim().is_empty()) {
                out.pop();
            }
        }
    }
    found.then(|| out.concat())
}

/// Fills the new file from the old one, only if there is no new one yet. The old file stays as it is.
fn migrate_ini(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<bool> {
    if new.exists() || !old.exists() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(old)?;
    let mut out = String::from(HEADER);
    let mut group: Option<&str> = None;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("; ") {
            group = (!name.starts_with("Mod Settings (")).then_some(line);
        } else if let Some((key, _)) = line.split_once('=')
            && !RETIRED_KEYS.contains(&key.trim())
        {
            if let Some(name) = group.take() {
                out.push_str(&format!("\n{name}\n"));
            }
            out.push_str(&format!("{line}\n"));
        }
    }
    write_whole(new, &out)?;
    Ok(true)
}

/// Replaces the file in one step, so nobody can read half of it.
fn write_whole(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("ini.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Returns the settings file used to load and save Mod Settings switches.
pub fn resolved_ini_path() -> Option<PathBuf> {
    ini_path()
}

/// The folder of the other settings files (`toji-language.txt`): the launcher's.
pub fn settings_root() -> Option<PathBuf> {
    match ini_override() {
        Some(p) => p.parent().map(PathBuf::from),
        None => launcher_root(),
    }
}

/// A mod that starts late must not read the file while it is being replaced.
static FILE: Mutex<()> = Mutex::new(());

fn saved_raw_value(key: &str) -> Option<String> {
    let path = ini_path()?;
    let _file = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim().to_owned());
        }
    }
    None
}

fn saved_value(key: &str) -> Option<bool> {
    let v = saved_raw_value(key)?;
    Some(v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true"))
}

fn parse_slider_value(raw: &str, entry: SliderEntry) -> i32 {
    let raw = raw.trim();
    if let Some(legacy_on) = entry.legacy_on {
        if raw == "1" || raw.eq_ignore_ascii_case("on") || raw.eq_ignore_ascii_case("true") {
            return entry.normalize(legacy_on);
        }
        if raw == "0" || raw.eq_ignore_ascii_case("off") || raw.eq_ignore_ascii_case("false") {
            return entry.normalize(entry.min);
        }
    }
    raw.parse::<i32>()
        .map(|v| entry.normalize(v))
        .unwrap_or_else(|_| entry.normalize(entry.get()))
}

const HEADER: &str = "; TOJI - Mod Settings (pause menu). Switches use 1 = on, 0 = off. Sliders store numbers, lists store the value's name. Written by the game.\n";

fn text() -> String {
    let mut out = String::from(HEADER);
    for (group, list, mut choices, sliders) in tabs() {
        choices.retain(|c| c.saved);
        if list.is_empty() && sliders.is_empty() && choices.is_empty() {
            continue;
        }
        out.push_str(&format!("\n; {group}\n"));
        for s in list {
            out.push_str(&format!("{} = {}\n", s.key, u8::from(s.get())));
        }
        for s in sliders {
            out.push_str(&format!("{} = {}\n", s.key, s.get()));
        }
        for c in choices {
            if let Some(value) = c.values().get(c.get()) {
                out.push_str(&format!("{} = {}\n", c.key, value.trim()));
            }
        }
    }
    out
}

// The native settings screen can omit unregistered/optional mod keys.
// Updating only registered entries preserves their existing configuration.
fn merge_ini_text(existing: &str, registered: &str) -> String {
    fn pair(line: &str) -> Option<(&str, &str)> {
        let line = line.trim();
        if line.starts_with(';') || line.starts_with('#') { return None; }
        let (k, v) = line.split_once('=')?;
        let k = k.trim();
        (!k.is_empty()).then_some((k, v.trim()))
    }
    if existing.is_empty() { return registered.to_owned(); }
    // (group heading, key, value)
    let mut desired: Vec<(&str, &str, &str)> = Vec::new();
    let mut group = "";
    let mut after_blank = false;
    for line in registered.lines() {
        if let Some((k, v)) = pair(line) {
            desired.push((group, k, v));
        } else if after_blank && line.starts_with("; ") {
            group = line;
        }
        after_blank = line.trim().is_empty();
    }
    let mut seen = vec![false; desired.len()];
    let mut out: Vec<String> = Vec::new();
    let mut last_of_group: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for line in existing.split_inclusive('\n') {
        if let Some((k, _)) = pair(line)
            && let Some((i, (group, _, value))) = desired.iter().enumerate().find(|(_, (_, key, _))| *key == k)
        {
            seen[i] = true;
            last_of_group.insert(group, out.len());
            let eol = if line.ends_with("\r\n") { "\r\n" } else if line.ends_with('\n') { "\n" } else { "" };
            out.push(format!("{k} = {value}{eol}"));
        } else {
            out.push(line.to_owned());
        }
    }
    // A new key goes to the end of its mod's section, or to a new section at the end of the file.
    for ((group, key, value), written) in desired.into_iter().zip(seen) {
        if written {
            continue;
        }
        let at = match last_of_group.get(group) {
            Some(&last) => last + 1,
            None => {
                if let Some(end) = out.last_mut().filter(|l| !l.ends_with('\n')) { end.push('\n'); }
                if !group.is_empty() { out.push(format!("\n{group}\n")); }
                out.len()
            }
        };
        if let Some(before) = at.checked_sub(1).and_then(|i| out.get_mut(i)).filter(|l| !l.ends_with('\n')) {
            before.push('\n');
        }
        out.insert(at, format!("{key} = {value}\n"));
        for last in last_of_group.values_mut().filter(|last| **last >= at) {
            *last += 1;
        }
        last_of_group.insert(group, at);
    }
    out.concat()
}

/// False if the file already says the same.
fn save_ini(path: &std::path::Path) -> std::io::Result<bool> {
    let text = text();
    let _file = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let existing = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e), // never replace unreadable configuration
    };
    let updated = merge_ini_text(&existing, &text);
    if updated == existing {
        return Ok(false);
    }
    write_whole(path, &updated)?;
    Ok(true)
}

struct Saver {
    dirty: Mutex<bool>,
    wake: Condvar,
}

static SAVER: OnceLock<&'static Saver> = OnceLock::new();

fn start_saver() {
    SAVER.get_or_init(|| {
        let saver: &'static Saver = Box::leak(Box::new(Saver { dirty: Mutex::new(false), wake: Condvar::new() }));
        let _ = std::thread::Builder::new().name("bbc-mods-save".into()).spawn(move || {
            loop {
                let mut dirty = saver.dirty.lock().unwrap_or_else(|e| e.into_inner());
                while !*dirty {
                    dirty = saver.wake.wait(dirty).unwrap_or_else(|e| e.into_inner());
                }
                *dirty = false;
                drop(dirty);
                // A burst of changes is written once.
                std::thread::sleep(std::time::Duration::from_millis(300));
                if let Some(path) = ini_path() {
                    match save_ini(&path) {
                        Ok(true) => tracing::info!("mod settings: saved {}", path.display()),
                        Ok(false) => {}
                        Err(e) => tracing::warn!("mod settings: {} not saved: {e}", path.display()),
                    }
                }
            }
        });
        saver
    });
}

fn wake_saver() {
    if let Some(saver) = SAVER.get() {
        // try_lock: the UI thread never waits on the saver.
        if let Ok(mut d) = saver.dirty.try_lock() {
            *d = true;
            saver.wake.notify_one();
        } else {
            let _ = std::thread::Builder::new().name("bbc-mods-mark".into()).spawn(|| {
                if let Some(s) = SAVER.get() {
                    *s.dirty.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    s.wake.notify_one();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_ini_named_by_tequila_is_not_ours() {
        assert_eq!(own_ini(r"D:\Tequila\Mods.ini".into()), None);
        assert_eq!(own_ini("".into()), None);
        assert_eq!(own_ini(r"D:\x\toji.ini".into()), Some(PathBuf::from(r"D:\x\toji.ini")));
    }
    use std::path::Path;

    #[test]
    fn slider_roundtrips_steps_and_maps_legacy_bool_settings() {
        fn get() -> i32 {
            100
        }
        fn set(_: i32) {}
        let entry = SliderEntry {
            group: "Test",
            key: "test.jiggle",
            label: "Jiggle",
            help: "",
            min: 0,
            max: 200,
            step: 5,
            suffix: "%",
            legacy_on: Some(100),
            kind: SliderKind::Rust { get, set },
        };
        assert_eq!(entry.max_steps(), 40);
        for index in 0..=40 {
            assert_eq!(entry.value_at(index), index as i32 * 5);
            assert_eq!(entry.index_of(entry.value_at(index)), index);
        }
        assert_eq!(entry.normalize(i32::MIN), 0);
        assert_eq!(entry.normalize(i32::MAX), 200);
        assert_eq!(entry.index_of(100), 20);
        assert_eq!(entry.value_at(20), 100);
        assert_eq!(entry.index_of(57), 11);
        assert_eq!(entry.value_at(999), 200);
        assert_eq!(parse_slider_value("1", entry), 100);
        assert_eq!(parse_slider_value("on", entry), 100);
        assert_eq!(parse_slider_value("true", entry), 100);
        assert_eq!(parse_slider_value("0", entry), 0);
        assert_eq!(parse_slider_value("off", entry), 0);
        assert_eq!(parse_slider_value("150", entry), 150);
        assert_eq!(parse_slider_value("157", entry), 155);
    }

    #[test]
    fn native_tequila_uses_same_settings_as_classic() {
        let root = PathBuf::from(r"D:\Games\Tequila");
        for name in [r"D:\Games\Tequila\native\tequila-native.exe", r"D:\Games\Tequila\native\Tequila.exe", r"D:\Games\Tequila\tequila.exe"] {
            assert_eq!(launcher_root_from_exe(Path::new(name)), Some(root.clone()));
        }
        assert_eq!(launcher_root_from_exe(Path::new(r"D:\Games\Other\native\app.exe")), Some(PathBuf::from(r"D:\Games\Other\native")));
    }

    #[test]
    fn save_update_preserves_unregistered_keys_and_comments() {
        let existing = "; keep me\r\nknown = 0\r\noptional = custom\r\n# note\r\nknown = 1";
        let registered = "; new header\nknown = 2\nnew = 3\n";
        assert_eq!(merge_ini_text(existing, registered), "; keep me\r\nknown = 2\r\noptional = custom\r\n# note\r\nknown = 2\nnew = 3\n");
        assert_eq!(merge_ini_text("", registered), registered);
    }

    #[test]
    fn new_keys_join_the_section_of_their_mod() {
        let existing = "; head\n\n; A\na.one = 1\n\n; B\nb.one = 0\n";
        let registered = "; head\n\n; A\na.one = 0\na.two = Very Low\na.three = 3\n\n; B\nb.one = 1\n\n; C\nc.one = 1\nc.two = 2\n";
        let merged = merge_ini_text(existing, registered);
        assert_eq!(merged, registered);
        assert_eq!(merge_ini_text(&merged, registered), merged);
    }

    #[test]
    fn old_file_is_copied_once_without_retired_keys() {
        let dir = std::env::temp_dir().join(format!("toji-ini-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (old, new) = (dir.join("mods.ini"), dir.join("mods").join("toji.ini"));
        assert!(!migrate_ini(&old, &new).unwrap(), "nothing to copy");
        let before = "; Mod Settings (pause menu > Mod Settings). Old.\r\n\r\n; BBCVIHook\r\nbbcvi_hook.enabled = 0\r\n\r\n; Undress\r\nundress.on = 0\r\nother.key = custom\r\n";
        std::fs::write(&old, before).unwrap();
        assert!(migrate_ini(&old, &new).unwrap());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), format!("{HEADER}\n; Undress\nundress.on = 0\nother.key = custom\n"));
        assert_eq!(std::fs::read_to_string(&old).unwrap(), before);
        std::fs::write(&new, "undress.on = 1\n").unwrap();
        assert!(!migrate_ini(&old, &new).unwrap(), "an existing toji.ini is never replaced");
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "undress.on = 1\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn walking_does_not_end_emotes_because_an_old_version_saved_it() {
        let text = "; Lucia Emotes\nlucia_emotes.enabled = 1\nlucia_emotes.move_to_cancel = 1\n";
        assert_eq!(without_retired(text).as_deref(), Some("; Lucia Emotes\nlucia_emotes.enabled = 1\n"));
    }

    #[test]
    fn retired_keys_leave_an_existing_file() {
        let text = "; Mod Settings.\n\n; BBCVIHook\nbbcvi_hook.enabled = 0\n\n; Undress\nundress.on = 0\n\n; First Person\nfirst_person.enabled = 0\n\n; X\nfirst_person.enabled = 1\nx.y = 2\n";
        let clean = "; Mod Settings.\n\n; Undress\nundress.on = 0\n\n; X\nx.y = 2\n";
        assert_eq!(without_retired(text).as_deref(), Some(clean));
        assert_eq!(without_retired(&text.replace('\n', "\r\n")), Some(clean.replace('\n', "\r\n")));
        assert_eq!(without_retired(clean), None);
    }

    #[test]
    fn saved_list_value_is_found_by_its_text() {
        let values = ["Off".to_owned(), "Low".to_owned(), "High".to_owned()];
        assert_eq!(choice_index(&values, " High "), Some(2));
        assert_eq!(choice_index(&values, "Medium"), None);
        assert_eq!(choice_index(&values, "1"), None);
    }

    #[test]
    fn launcher_root_supports_vodka_flat_and_larp_bin_layouts() {
        let vodka_exe = Path::new(r"C:\Games\XboxTitle\test-builds\vodka-fappages-test\vodka.exe");
        assert_eq!(
            launcher_root_from_exe(vodka_exe),
            Some(PathBuf::from(r"C:\Games\XboxTitle\test-builds\vodka-fappages-test"))
        );

        let larp_exe = Path::new(r"C:\Games\XboxTitle\test-builds\visf-fappages-test\Larp\bin\larp.exe");
        assert_eq!(
            launcher_root_from_exe(larp_exe),
            Some(PathBuf::from(r"C:\Games\XboxTitle\test-builds\visf-fappages-test\Larp"))
        );
    }
}
