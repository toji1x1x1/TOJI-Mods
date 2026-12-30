//! The panel of a running scene: what is going on, and what each key does.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use bbc_mods::lang::tr;
use toji_ui::{Hud, HudKey};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_CHAR, MapVirtualKeyW};

use crate::keybinds::{self, Action, Bindings, KeyChord, PadAction};
use crate::pack::StripLevel;
use crate::{camera, climax};

/// Hidden by the player, for this scene only.
static HIDDEN: AtomicBool = AtomicBool::new(false);
static LAST_MS: AtomicU64 = AtomicU64::new(0);
/// Something that just happened, and until when it is shown.
static NOTE: Mutex<Option<(String, u64)>> = Mutex::new(None);

pub fn scene_started() {
    HIDDEN.store(false, Ordering::Relaxed);
    LAST_MS.store(0, Ordering::Relaxed);
    *NOTE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn scene_stopped() {
    toji_ui::hide_hud();
}

pub fn toggle() {
    if !HIDDEN.fetch_xor(true, Ordering::Relaxed) {
        toji_ui::hide_hud();
    }
    LAST_MS.store(0, Ordering::Relaxed);
}

pub fn note(text: &str, seconds: f32) {
    let until = crate::now_ms() + (seconds * 1000.0) as u64;
    *NOTE.lock().unwrap_or_else(|e| e.into_inner()) = Some((tr(text).into_owned(), until));
    LAST_MS.store(0, Ordering::Relaxed);
}

/// The key as it is printed on this keyboard.
fn key_name(vk: i32) -> String {
    printed_name(keybinds::on_this_keyboard(vk))
}

/// What is printed on the very key that Windows calls `vk`.
fn printed_name(vk: i32) -> String {
    if (0xBA..=0xE2).contains(&vk) {
        // SAFETY: a plain question.
        let c = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) } & 0xFFFF;
        if let Some(c) = char::from_u32(c).filter(|c| !c.is_control() && !c.is_whitespace()) {
            return c.to_uppercase().collect();
        }
    }
    let name = keybinds::vk_to_name(vk);
    match name.as_str() {
        "NumpadAdd" => "Num +".to_owned(),
        "NumpadSub" => "Num -".to_owned(),
        "Insert" => "Ins".to_owned(),
        "Delete" => "Del".to_owned(),
        "PageUp" => "PgUp".to_owned(),
        "PageDown" => "PgDn".to_owned(),
        "NumpadDiv" => "Num /".to_owned(),
        "NumpadMul" => "Num *".to_owned(),
        n if n.strip_prefix("Numpad").is_some_and(|d| d.len() == 1) => format!("Num {}", &n[6..]),
        _ => tr(&name).into_owned(),
    }
}

/// What to press for a hint of the game: on a controller the button itself, on the keyboard the key
/// the player gave it. A button without a key is named as the button.
pub fn hint_key(button: char) -> String {
    if !crate::is_kbm_input_active() {
        return button.to_string();
    }
    match crate::game_keys::of(button) {
        Some(0x14) => "Caps".to_owned(),
        Some(vk) => printed_name(vk),
        None => button.to_string(),
    }
}

/// Our messages name the buttons as "[Y/E]", "[X/G]" and "[B]": the player reads what they have to press.
pub fn with_keys(text: &str) -> String {
    name_buttons(text, hint_key)
}

fn name_buttons(text: &str, name: impl Fn(char) -> String) -> String {
    let mut text = text.to_owned();
    for (says, button) in [("[Y/E]", 'Y'), ("[X/G]", 'X'), ("[B]", 'B')] {
        if text.contains(says) {
            text = text.replace(says, &format!("[{}]", name(button)));
        }
    }
    text
}

fn chord_name(chord: KeyChord) -> String {
    match (chord.modifier, chord.key) {
        (_, 0) => String::new(),
        (0, k) => key_name(k),
        (m, k) => format!("{} + {}", key_name(m), key_name(k)),
    }
}

/// Several keys as one: "Num 4 6 8 2", "J L I K".
fn keys_together(b: &Bindings, keys: &[Action]) -> Option<String> {
    let names: Vec<String> = keys.iter().filter_map(|&a| keys_of(b, true, &[a], &[])).collect();
    if names.is_empty() {
        return None;
    }
    let digits: Option<Vec<&str>> = names.iter().map(|n| n.strip_prefix("Num ")).collect();
    Some(digits.map_or_else(|| names.join(" "), |d| format!("Num {}", d.join(" "))))
}

/// The keys of one line, or none if nothing is bound.
fn keys_of(b: &Bindings, keyboard: bool, keys: &[Action], pad: &[PadAction]) -> Option<String> {
    let names: Vec<String> = if keyboard {
        keys.iter().map(|&a| b.get(a)).map(|p| if p.0.is_none() { p.1 } else { p.0 }).map(chord_name).collect()
    } else {
        pad.iter().map(|&a| b.get_pad(a)).filter(|p| p.button != 0).map(|p| p.format_display()).collect()
    };
    let names: Vec<String> = names.into_iter().filter(|n| !n.is_empty()).collect();
    (!names.is_empty()).then(|| names.join("  /  "))
}

fn outfit_name(level: StripLevel, bikini: bool) -> &'static str {
    match (level, bikini) {
        (_, true) => "Partial",
        (StripLevel::None, _) => "Original Outfits",
        (StripLevel::Top, _) => "Top Off",
        (StripLevel::Full, _) => "Completely Nude",
        _ => "Partial",
    }
}

const KEYBOARD_ONLY: [(&[Action], &str); 5] = [
    (&[Action::NudgeLeft, Action::NudgeRight, Action::NudgeForward, Action::NudgeBack], "Move them"),
    (&[Action::NudgeDown, Action::NudgeUp, Action::NudgeRotLeft, Action::NudgeRotRight], "Lower, raise, turn"),
    (&[Action::NudgeTarget, Action::NudgeReset], "Who moves, put back"),
    (&[Action::ErectDown, Action::ErectUp], "Angle"),
    (&[Action::CamYawLeft, Action::CamYawRight, Action::CamPitchUp, Action::CamPitchDown, Action::CamZoomIn, Action::CamZoomOut], "Turn and zoom the camera"),
];

/// Each frame of a scene.
pub fn tick(now: u64, wanted: bool, keyboard: bool, binds: &Bindings) {
    if !wanted || HIDDEN.load(Ordering::Relaxed) || !toji_ui::ready() {
        toji_ui::hide_hud();
        return;
    }
    if now.saturating_sub(LAST_MS.load(Ordering::Relaxed)) < 150 {
        return;
    }
    let Ok((pack_idx, stage_idx, anchor, speed, level, bikini)) = crate::SESSION
        .lock()
        .map(|s| (s.pack_idx, s.stage_idx, s.anchor_filter, s.speed, s.strip_level, s.bikini_mode))
    else {
        return;
    };
    let Ok(Some((pack, stage, stages, pos, total))) = crate::packs().try_lock().map(|all| {
        let pack = all.get(pack_idx)?;
        let matching = || all.iter().enumerate().filter(|(_, p)| crate::pack_matches_anchor(p, anchor));
        Some((
            pack.name.clone(),
            pack.stages.get(stage_idx).map(|s| s.label.clone()).unwrap_or_default(),
            pack.stages.len(),
            matching().position(|(i, _)| i == pack_idx).map_or(1, |i| i + 1),
            matching().count().max(1),
        ))
    }) else {
        return;
    };
    LAST_MS.store(now, Ordering::Relaxed);

    let mut lines = Vec::new();
    let mut line = |keys: &[Action], pad: &[PadAction], what: &str, value: String| {
        if let Some(key) = keys_of(binds, keyboard, keys, pad) {
            lines.push(HudKey { key, what: tr(what).into_owned(), value });
        }
    };
    line(
        &[Action::PrevStage, Action::NextStage],
        &[PadAction::PrevStage, PadAction::NextStage],
        "Change the position",
        format!("{} / {stages}", stage_idx + 1),
    );
    if total > 1 {
        line(
            &[Action::PrevPack, Action::NextPack],
            &[PadAction::PrevPack, PadAction::NextPack],
            "Change the animation set",
            format!("{pos} / {total}"),
        );
    }
    line(
        &[Action::SpeedDown, Action::SpeedUp],
        &[PadAction::SpeedDown, PadAction::SpeedUp],
        "Slower or faster",
        format!("{speed:.1}x"),
    );
    line(&[Action::CycleCamera], &[PadAction::CycleCamera], "Change the camera", tr(&camera::mode().label()).into_owned());
    line(&[Action::CycleOutfit], &[PadAction::CycleOutfit], "Change the clothes", tr(outfit_name(level, bikini)).into_owned());
    if climax::enabled() {
        line(&[Action::Climax], &[PadAction::Climax], "Climax", String::new());
    }
    line(&[Action::MoveMod], &[PadAction::MoveMod], "Hold to move the scene", String::new());
    if keyboard {
        for (keys, what) in KEYBOARD_ONLY {
            if let Some(key) = keys_together(binds, keys) {
                lines.push(HudKey { key, what: tr(what).into_owned(), value: String::new() });
            }
        }
    }
    let mut line = |keys: &[Action], pad: &[PadAction], what: &str, value: String| {
        if let Some(key) = keys_of(binds, keyboard, keys, pad) {
            lines.push(HudKey { key, what: tr(what).into_owned(), value });
        }
    };
    line(&[Action::EndScene], &[PadAction::EndScene], "End the scene", String::new());
    line(&[Action::QuickStart], &[PadAction::QuickStart], "Hide or show this panel", String::new());

    let mut note = NOTE.lock().unwrap_or_else(|e| e.into_inner());
    if note.as_ref().is_some_and(|(_, until)| *until <= now) {
        *note = None;
    }
    let below = note.as_ref().map_or_else(|| tr(&pack).into_owned(), |(text, _)| text.clone());
    toji_ui::show_hud(Hud { heading: tr("VELVET").into_owned(), title: tr(&stage).into_owned(), note: below, keys: lines });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_the_keys_of_the_player() {
        let named = name_buttons("[Y/E] Next, [X/G] Strip, [B] Stop", |b| match b { 'Y' => "G".into(), 'X' => "Space".into(), b => b.to_string() });
        assert_eq!(named, "[G] Next, [Space] Strip, [B] Stop");
        assert_eq!(name_buttons("No key here", |_| unreachable!()), "No key here");
    }

    #[test]
    fn every_line_of_the_panel_has_a_key() {
        let b = Bindings::for_preset(keybinds::Preset::Default);
        for a in [Action::NextStage, Action::NextPack, Action::SpeedUp, Action::CycleCamera, Action::CycleOutfit, Action::Climax, Action::EndScene, Action::QuickStart] {
            assert!(keys_of(&b, true, &[a], &[]).is_some_and(|k| !k.starts_with("0x")), "{a:?}");
        }
        assert_eq!(keys_of(&b, true, &[Action::SpendTime], &[]), None);
        assert!(keys_of(&b, false, &[], &[PadAction::EndScene]).is_some());
        assert_eq!(chord_name(KeyChord::combo(0x12, 0x45)), "Alt + E");
        assert_eq!(keys_together(&b, KEYBOARD_ONLY[0].0).as_deref(), Some("Num 4 6 8 2"));
        assert_eq!(keys_together(&b, KEYBOARD_ONLY[1].0).as_deref(), Some("Num 7 9 / *"));
        assert_eq!(keys_together(&b, KEYBOARD_ONLY[4].0).as_deref(), Some("J L I K O P"));
    }
}