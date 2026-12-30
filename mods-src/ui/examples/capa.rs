//! The pictures of the menu for the cover: `capa <folder>`.

use std::path::PathBuf;

use toji_ui::*;

fn on(label: &str, help: &str, on: bool) -> Item {
    Item { key: label.into(), label: label.into(), help: help.into(), note: None, kind: Kind::Switch(on) }
}

fn groups() -> Vec<Group> {
    let tab = |name: &str, count: usize| Group {
        name: name.into(),
        items: (0..count).map(|i| on(&format!("{name}{i}"), "", true)).collect(),
        locked: false,
        addon: None,
    };
    let fixes = vec![
        on("Click the Options of the Pause Menu with the Mouse (TrueKeys)", "In the game's own menu (Esc), point at an option and click it. The right button goes back.", true),
        on("Radio by the Mouse Wheel (TrueKeys)", "In a car the wheel changes the station. Tequila already has this. Turn it on only if that does not work for you.", false),
        on("Weapon by the Mouse Wheel (TrueKeys)", "On foot the wheel changes the weapon. Tequila already has this. Turn it on only if that does not work for you.", true),
        on("Lucia's Makeup Stays", "Her makeup no longer wears off with water, sweat or time. Persistent Makeup by Vausito.", true),
        on("Steadier Hair with DLSS (Experimental)", "For hair that flickers or breaks up with DLSS. Needs a restart of the game.", true),
    ];
    let mut all: Vec<Group> = [("Undress", 3), ("Classic Mode", 6), ("Velvet", 72), ("Car Trunk Wardrobe", 1), ("Lucia Emotes", 6), ("Body Studio", 11), ("OBody", 7), ("Language", 1)].map(|(n, c)| tab(n, c)).into();
    all.push(Group { name: "Fixes".into(), items: fixes, locked: false, addon: None });
    all.extend([("Mod Configs", 2), ("Compatibility", 4), ("Credits", 5)].map(|(n, c)| tab(n, c)));
    all.push(Group { addon: Some(String::new()), ..tab("OStimGTA", 32) });
    all
}

fn main() {
    let folder = PathBuf::from(std::env::args().nth(1).unwrap_or(".".into()));
    let menu = MenuSource {
        groups,
        value: |_, _| None,
        set: |_, _| {},
        language: || Language::English,
        set_language: |l| println!("language {l:?}"),
        is_introduced: || true,
        introduced: |key| println!("key {}", MENU_KEYS[key].0),
        load_place: || None,
        save_place: |_| {},
        load_tab: || None,
        save_tab: |_| {},
        in_menus: || false,
    };
    let b = |title: &str, detail: &str| Button { title: title.into(), detail: detail.into() };
    let offer = Dialog {
        heading: "Velvet".into(),
        text: "She walks up to you with a smile. How do you answer?".into(),
        buttons: vec![b("Be subtle", "Offer her a drink"), b("Be bold", "Ask her to dance"), b("Walk away", "")],
        answer: |_| {},
        hearts: true,
        free: false,
        wait_ms: 0,
    };
    draw_to_file(Sample::Menu(menu, vec![0x22; 8]), 1.6, &folder.join("menu.bmp")).unwrap();
    draw_to_file(Sample::Dialog(offer), 1.6, &folder.join("proposta.bmp")).unwrap();
}