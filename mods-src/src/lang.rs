//! Display translations only. English keys, saved identifiers and user data stay unchanged.
use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::lang_table::{ES_TEMPLATES, ES_TSV, PT_BR_TEMPLATES, PT_BR_TSV};

/// Everything in English.
const AUTO: u8 = 0;
const EN: u8 = 2;
const PT_BR: u8 = 3;
const ES: u8 = 4;
static LANG: AtomicU8 = AtomicU8::new(AUTO);

pub fn mode() -> u8 {
    LANG.load(Ordering::Relaxed)
}

fn lang_file() -> Option<PathBuf> {
    Some(crate::switches::settings_root()?.join("toji-language.txt"))
}

/// The saved choice. One under the old name is taken over, and the old file is gone then.
fn read_choice(file: &Path) -> Option<String> {
    let old = file.with_file_name("bbc-language.txt");
    if !file.exists() && old.exists()
        && let Err(e) = std::fs::rename(&old, file)
    {
        tracing::warn!("The interface language keeps its old file for now: {e}");
        return std::fs::read_to_string(old).ok();
    }
    std::fs::read_to_string(file).ok()
}

fn parse_mode(s: &str) -> u8 {
    match s.trim().to_ascii_lowercase().as_str() {
        "en" => EN,
        "pt-br" | "pt_br" | "pt" => PT_BR,
        "es" => ES,
        _ => AUTO,
    }
}

pub fn load() {
    let choice = lang_file().and_then(|p| read_choice(&p));
    LANG.store(parse_mode(choice.as_deref().unwrap_or_default()), Ordering::Relaxed);
}

fn save(index: usize) {
    let (mode, contents) = match index {
        1 => (PT_BR, "pt-br\n"),
        2 => (ES, "es\n"),
        _ => (EN, "en\n"),
    };
    LANG.store(mode, Ordering::Relaxed);
    if let Some(path) = lang_file()
        && let Err(e) = std::fs::write(&path, contents)
    {
        tracing::warn!("Could not save interface language: {e}");
    }
}

struct Template {
    source: Vec<&'static str>,
    target: Vec<&'static str>,
}

fn split_template(t: &'static str) -> Vec<&'static str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'{'
            && let Some(rel) = t[i..].find('}')
        {
            parts.push(&t[start..i]);
            i += rel + 1;
            start = i;
            continue;
        }
        i += 1;
    }
    parts.push(&t[start..]);
    parts
}

fn template_match(input: &str, candidates: &[Template]) -> Option<String> {
    // Best match: among all matching templates take the one with the longest literal text
    let mut best: Option<(usize, String)> = None;
    for t in candidates {
        let source = &t.source;
        let target = &t.target;
        if source.len() != target.len() || source.len() < 2 {
            continue;
        }
        let mut rest = input;
        if !rest.starts_with(source[0]) || !rest.ends_with(source[source.len() - 1]) {
            continue;
        }
        let mut captures: Vec<&str> = Vec::with_capacity(source.len() - 1);
        rest = &rest[source[0].len()..];
        let mut ok = true;
        for idx in 1..source.len() {
            let part = source[idx];
            if idx == source.len() - 1 {
                if !rest.ends_with(part) {
                    ok = false;
                    break;
                }
                captures.push(&rest[..rest.len() - part.len()]);
            } else if part.is_empty() {
                captures.push("");
            } else if let Some(pos) = rest.find(part) {
                captures.push(&rest[..pos]);
                rest = &rest[pos + part.len()..];
            } else {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let literal_len: usize = source.iter().map(|p| p.len()).sum();
        if best.as_ref().is_some_and(|(len, _)| *len >= literal_len) {
            continue;
        }
        let mut out = String::new();
        out.push_str(target[0]);
        for (i, cap) in captures.iter().enumerate() {
            out.push_str(cap);
            if i + 1 < target.len() {
                out.push_str(target[i + 1]);
            }
        }
        best = Some((literal_len, out));
    }
    best.map(|(_, s)| s)
}

// The functions below serve Portuguese, and Spanish where `es` is set.

fn exact(es: bool) -> &'static HashMap<&'static str, &'static str> {
    static M: [OnceLock<HashMap<&'static str, &'static str>>; 2] = [const { OnceLock::new() }; 2];
    let table = if es { ES_TSV } else { PT_BR_TSV };
    M[es as usize].get_or_init(|| table.lines().filter_map(|line| line.split_once('\t')).collect())
}

fn templates(es: bool) -> &'static Vec<Template> {
    static T: [OnceLock<Vec<Template>>; 2] = [const { OnceLock::new() }; 2];
    let table = if es { ES_TEMPLATES } else { PT_BR_TEMPLATES };
    T[es as usize].get_or_init(|| table.iter().map(|(p, e)| Template {
        source: split_template(e),
        target: split_template(p),
    }).collect())
}

/// Known phone profile layout: preserve location, markup, and control tokens.
/// Only translates bios present in the audited neutral dictionary.
fn profile_body(s: &str, es: bool) -> Option<String> {
    let w = |pt: &'static str, spanish: &'static str| if es { spanish } else { pt };
    let (bio, rest) = s.split_once("~n~~n~Meet me at ")?;
    let (place, action) = rest.split_once(" or invite me over from your place.~n~~n~~g~~INPUT_CELLPHONE_SELECT~ ")?;
    let action = action.strip_suffix(" on WhatUp!~s~")?;
    if place.len() > 200 || place.contains('~') {
        return None;
    }
    let translated = exact(es).get(bio)?;
    let action = match action {
        "Text to Book" => w("Enviar mensagem para reservar", "Escribir para reservar"),
        "Invite for Free" => w("Convidar gratuitamente", "Invitar gratis"),
        _ => return None,
    };
    let (meet, or, on) = if es {
        ("Nos vemos en", "o invítame desde tu casa", "por")
    } else {
        ("Me encontre em", "ou me convide da sua casa", "no")
    };
    Some(format!("{translated}~n~~n~{meet} {place} {or}.~n~~n~~g~~INPUT_CELLPHONE_SELECT~ {action} {on} WhatUp!~s~"))
}
// Localize the generic UI chrome of the known phone listing layouts. Keep the
// individual request/description, user-visible numbers, formatting and input
// tokens intact; do not translate arbitrary chat content or saved identifiers.
fn listing_ui(s: &str, es: bool) -> Option<String> {
    let w = |pt: &'static str, spanish: &'static str| if es { spanish } else { pt };
    if s.starts_with("Request: ") && s.contains("  |  Pays +") {
        let mut out = s.replacen("Request: ", w("Pedido: ", "Petición: "), 1);
        for (source, target) in [
            ("  |  Pays +", w("  |  Paga +", "  |  Paga +")),
            (" + 3D Cash Tips", w(" + gorjetas em dinheiro", " + propinas en efectivo")),
            (" + Heavy 3D Tips", w(" + gorjetas extras", " + propinas extra")),
            ("  |  Ready Now", w("  |  Disponível agora", "  |  Disponible ahora")),
            ("  |  Verified", w("  |  Verificado", "  |  Verificado")),
            ("  |  Repeat Spender", w("  |  Cliente frequente", "  |  Cliente habitual")),
            ("  |  Discreet & Generous", w("  |  Discreto e generoso", "  |  Discreto y generoso")),
        ] {
            out = out.replace(source, target);
        }
        return Some(out);
    }
    if s.starts_with("~g~[ACCEPT CLIENT - EARN +") || s.starts_with("~g~[ACCEPT CLIENT — EARN +") {
        // Only modify the leading affordance, never the narrative after it.
        let (head, tail) = s.split_once("~s~")?;
        let heading = head.replace("ACCEPT CLIENT", w("ACEITAR CLIENTE", "ACEPTAR CLIENTE"))
            .replace("EARN +", w("RECEBA +", "GANA +"))
            .replace(" + TIPS", w(" + GORJETAS", " + PROPINAS"))
            .replace("Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Reply on WhatUp!", w("Pressione ~INPUT_CELLPHONE_SELECT~ (A / Enter) para responder no WhatUp!", "Pulsa ~INPUT_CELLPHONE_SELECT~ (A / Enter) para responder por WhatUp!"));
        return Some(format!("{heading}~s~{tail}"));
    }
    if s.starts_with("YOUR AD IS LIVE") || s.starts_with("YOUR AD IS PAUSED") {
        return Some(s.replacen("YOUR AD IS LIVE", w("SEU ANÚNCIO ESTÁ ATIVO", "TU ANUNCIO ESTÁ ACTIVO"), 1)
            .replacen("YOUR AD IS PAUSED", w("SEU ANÚNCIO ESTÁ PAUSADO", "TU ANUNCIO ESTÁ EN PAUSA"), 1)
            .replace("LUCIA'S INCALL LISTING", w("ANÚNCIO DA LUCIA NO LOCAL", "LUCIA RECIBE EN CASA"))
            .replace("LUCIA'S VIP INCALL LISTING", w("ANÚNCIO VIP DA LUCIA NO LOCAL", "LUCIA VIP RECIBE EN CASA"))
            .replace("(STANDARD ", w("(PADRÃO ", "(ESTÁNDAR ")));
    }
    if s.starts_with("PAUSED ") || s.starts_with("ONLINE ") {
        if s.contains("Incoming Alerts Off") || s.contains("Press A to Manage") {
            return Some(s.replacen("PAUSED", w("PAUSADO", "EN PAUSA"), 1)
                .replace("Incoming Alerts Off", w("Alertas recebidos desativados", "Avisos desactivados"))
                .replace("Press A to Go Online", w("Pressione A para ficar online", "Pulsa A para conectarte"))
                .replace("Press A to Manage", w("Pressione A para gerenciar", "Pulsa A para gestionar"))
                .replace("VIP RATES", w("TARIFAS VIP", "TARIFAS VIP"))
                .replace("High-Roller Clients", w("Clientes de alto padrão", "Clientes de alto nivel")));
        }
    }
    if s.starts_with("~y~[GO ONLINE]") || s.starts_with("~g~[MANAGE LISTING]") {
        // The first affordance and second section heading are UI chrome. Keep
        // the complete narrative after the heading byte-for-byte unchanged.
        let (head, rest) = s.split_once("~s~")?;
        let head = head.replace("[GO ONLINE]", w("[FICAR ONLINE]", "[CONECTARSE]"))
            .replace("[MANAGE LISTING]", w("[GERENCIAR ANÚNCIO]", "[GESTIONAR ANUNCIO]"))
            .replace("Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Put Your Ad Back Online!", w("Pressione ~INPUT_CELLPHONE_SELECT~ (A / Enter) para reativar seu anúncio!", "¡Pulsa ~INPUT_CELLPHONE_SELECT~ (A / Enter) para reactivar tu anuncio!"))
            .replace("Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Change Rates or Pause Ad!", w("Pressione ~INPUT_CELLPHONE_SELECT~ (A / Enter) para alterar tarifas ou pausar o anúncio!", "¡Pulsa ~INPUT_CELLPHONE_SELECT~ (A / Enter) para cambiar tarifas o pausar el anuncio!"));
        let heading_prefix = "~n~~n~~b~FAPPAGES VICE CITY >> MY ESCORT LISTING";
        if let Some(heading_rest) = rest.strip_prefix(heading_prefix)
            && let Some((variant, narrative)) = heading_rest.split_once("~s~")
        {
            let heading = match variant {
                " >> INCALL" => w(" >> NO LOCAL", " >> EN CASA"),
                " >> VIP INCALL" => w(" >> VIP NO LOCAL", " >> VIP EN CASA"),
                " >> OFFLINE" => w(" >> OFFLINE", " >> DESCONECTADO"),
                " >> PAUSED" => w(" >> PAUSADO", " >> EN PAUSA"),
                _ => variant,
            };
            let mine = w("MEU ANÚNCIO", "MI ANUNCIO");
            return Some(format!("{head}~s~~n~~n~~b~FAPPAGES VICE CITY >> {mine}{heading}~s~{narrative}"));
        }
        return Some(format!("{head}~s~{rest}"));
    }
    None
}

fn translate(s: &str, es: bool) -> Cow<'_, str> {
    if let Some(&pt) = exact(es).get(s) {
        Cow::Borrowed(pt)
    } else if let Some(&pt) = s.contains('\u{2014}').then(|| exact(es).get(s.replace('\u{2014}', "-").as_str())).flatten() {
        // (The table has a plain hyphen where some of the texts have a dash.)
        Cow::Owned(pt.to_owned())
    } else if let Some(&piece) = s.strip_prefix("Remove ").and_then(|piece| exact(es).get(piece)) {
        // (A piece of the wardrobe that is on: its name with "Remove" before it.)
        Cow::Owned(format!("{} {piece}", if es { "Quitar" } else { "Remover" }))
    } else if let Some(pt) = listing_ui(s, es) {
        Cow::Owned(pt)
    } else if let Some(pt) = profile_body(s, es) {
        Cow::Owned(pt)
    } else if let Some(pt) = template_match(s, templates(es)) {
        Cow::Owned(pt)
    } else {
        Cow::Borrowed(s)
    }
}

pub fn tr(s: &str) -> Cow<'_, str> {
    match mode() {
        PT_BR => translate(s, false),
        ES => translate(s, true),
        _ => Cow::Borrowed(s),
    }
}

/// Only dictionary entries can occupy permanent storage. Dynamic labels and
/// formatted messages are copied by their caller, never interned here.
fn static_map(es: bool) -> &'static HashMap<&'static str, CString> {
    static MAP: [OnceLock<HashMap<&'static str, CString>>; 2] = [const { OnceLock::new() }; 2];
    MAP[es as usize].get_or_init(|| exact(es).iter()
        .filter_map(|(&en, &pt)| CString::new(pt).ok().map(|cs| (en, cs)))
        .collect())
}

// The phone stores composed runtime labels in its static registry, not dynamic_label.
// Only supported translations are cached, bounded to 512 labels of at most 4096 bytes;
// their C strings remain stable for the native UI throughout the game session.
fn dynamic_label(s: &'static CStr, es: bool) -> Option<&'static CStr> {
    use std::sync::Mutex;
    static CACHE: [OnceLock<Mutex<HashMap<String, &'static CStr>>>; 2] = [const { OnceLock::new() }; 2];
    let source = s.to_str().ok()?;
    if source.len() > 4096 {
        return None;
    }
    let Cow::Owned(translation) = translate(source, es) else {
        return None;
    };
    if translation.len() > 4096 {
        return None;
    }
    let mut cache = CACHE[es as usize].get_or_init(|| Mutex::new(HashMap::new()))
        .lock().unwrap_or_else(|err| err.into_inner());
    if let Some(&existing) = cache.get(source) {
        return Some(existing);
    }
    if cache.len() >= 512 {
        return None;
    }
    let value: &'static CStr = Box::leak(CString::new(translation).ok()?.into_boxed_c_str());
    cache.insert(source.to_owned(), value);
    Some(value)
}
pub fn static_label(s: &'static CStr) -> &'static CStr {
    let es = match mode() {
        PT_BR => false,
        ES => true,
        _ => return s,
    };
    let map = static_map(es);
    if let Ok(key) = s.to_str()
        && let Some(value) = map.get(key)
    {
        return value.as_c_str();
    }
    dynamic_label(s, es).unwrap_or(s)
}

pub fn register_choice() {
    crate::switches::register_choice(crate::switches::Choice {
        group: "Language",
        key: "bbc.language",
        label: "Interface Language",
        help: "Choose the interface language.",
        values: || {
            vec!["English".into(), "Português (Brasil)".into(), "Español".into()]
        },
        get: || match mode() {
            PT_BR => 1,
            ES => 2,
            _ => 0,
        },
        set: save,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact_ptbr() -> &'static HashMap<&'static str, &'static str> {
        exact(false)
    }
    fn translate_ptbr(s: &str) -> Cow<'_, str> {
        translate(s, false)
    }
    fn static_ptbr_map() -> &'static HashMap<&'static str, CString> {
        static_map(false)
    }
    fn ptbr_dynamic_label(s: &'static CStr) -> Option<&'static CStr> {
        dynamic_label(s, false)
    }

    /// The marks the game reads, the amounts and the keys, in any order.
    fn marks(s: &str) -> Vec<String> {
        let mut found: Vec<String> = s.split('~').skip(1).step_by(2).filter(|m| m.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_')).map(Into::into).collect();
        found.extend(s.split('[').skip(1).filter_map(|p| p.split_once(']')).map(|(k, _)| k.to_owned()).filter(|k| k.contains('/') || k.len() == 1));
        found.extend(s.split('$').skip(1).map(|p| p.chars().take_while(char::is_ascii_digit).collect()));
        found.sort();
        found
    }

    #[test]
    fn spanish_keeps_the_marks_and_covers_what_portuguese_does() {
        for (en, es) in exact(true) {
            assert_eq!(marks(en), marks(es), "{en}");
            assert!(!es.trim().is_empty(), "{en}");
        }
        assert!(exact(true).len() > 1750);
        assert_eq!(ES_TEMPLATES.len(), PT_BR_TEMPLATES.len());
        for ((es, en), (_, same)) in ES_TEMPLATES.iter().zip(PT_BR_TEMPLATES) {
            assert_eq!(en, same);
            assert_eq!(split_template(es).len(), split_template(en).len(), "{en}");
        }
    }

    #[test]
    fn spanish_texts() {
        assert_eq!(translate("Back", true), "Volver");
        assert_eq!(translate("Body Preset: Test [SAVED]", true), "Preajuste de cuerpo: Test [GUARDADO]");
        assert_eq!(translate("Be Bold \u{2014} Invite Her Back to Yours", true), "Sin rodeos — Invitarla a tu casa");
        assert_eq!(translate("Request: Test  |  Pays +$250 + 3D Cash Tips  |  Ready Now", true), "Petición: Test  |  Paga +$250 + propinas en efectivo  |  Disponible ahora");
        let bio = c"I know a beach where you can still see the stars.~n~~n~Meet me at Ocean Beach or invite me over from your place.~n~~n~~g~~INPUT_CELLPHONE_SELECT~ Invite for Free on WhatUp!~s~";
        assert_eq!(dynamic_label(bio, true).unwrap().to_str().unwrap(), "Conozco una playa donde aún se ven las estrellas.~n~~n~Nos vemos en Ocean Beach o invítame desde tu casa.~n~~n~~g~~INPUT_CELLPHONE_SELECT~ Invitar gratis por WhatUp!~s~");
        // (Each language keeps its own.)
        assert!(dynamic_label(bio, false).unwrap().to_str().unwrap().contains("Me encontre em Ocean Beach"));
        assert_eq!(translate("Untranslated example", true), "Untranslated example");
    }
    #[test]
    fn language_overrides_are_explicit() {
        assert_eq!(parse_mode(""), AUTO);
        assert_eq!(parse_mode("unknown"), AUTO);
        assert_eq!(parse_mode("en\r\n"), EN);
        assert_eq!(parse_mode("es\n"), ES);
        // (No longer offered.)
        assert_eq!(parse_mode("ZH\n"), AUTO);
        assert_eq!(parse_mode("pt-BR\r\n"), PT_BR);
    }

    #[test]
fn ptbr_phone_composed_profile_preserves_markup() {
        let input = c"Show me your favorite place to watch the city lights. I'll bring snacks.~n~~n~Meet me at Ocean Beach or invite me over from your place.~n~~n~~g~~INPUT_CELLPHONE_SELECT~ Invite for Free on WhatUp!~s~";
        let translated = translate_ptbr(input.to_str().unwrap());
        assert!(translated.contains("Ocean Beach"));
        assert!(translated.contains("~n~~n~~g~~INPUT_CELLPHONE_SELECT~ Convidar gratuitamente no WhatUp!~s~"));
        assert!(!translated.contains("Meet me at"));
        let first = ptbr_dynamic_label(input).unwrap();
        let second = ptbr_dynamic_label(input).unwrap();
        assert_eq!(first.as_ptr(), second.as_ptr());
        assert!(profile_body("Unknown bio~n~~n~Meet me at Ocean Beach or invite me over from your place.~n~~n~~g~~INPUT_CELLPHONE_SELECT~ Invite for Free on WhatUp!~s~", false).is_none());
    }

    /// A key is called what is written on it.
    #[test]
    fn the_names_of_keys_are_not_translated() {
        for key in ["Home", "End", "Insert", "Delete", "Pause", "Scroll Lock", "Page Up", "Page Down", "Space", "Enter", "Tab",
            "Backspace", "Shift", "Ctrl", "Alt", "Left", "Up", "Right", "Down", "F1", "F2", "F4", "F12", "Alt+1"] {
            assert_eq!((&*translate(key, false), &*translate(key, true)), (key, key));
        }
        assert_eq!((&*translate("F2 (default)", false), &*translate("F2 (default)", true)), ("F2 (padrão)", "F2 (predeterminada)"));
    }

    #[test]
    fn ptbr_listing_status_preserves_markup_and_narrative() {
        for title in [
            "YOUR AD IS PAUSED - LUCIA'S INCALL LISTING (OFFLINE)",
            "YOUR AD IS PAUSED — LUCIA'S INCALL LISTING (OFFLINE)",
        ] {
            assert!(translate_ptbr(title).starts_with("SEU ANÚNCIO ESTÁ PAUSADO"));
        }
        assert!(translate_ptbr("PAUSED  |  Incoming Alerts Off  |  Press A to Go Online").contains("Alertas recebidos desativados"));
        let offline = c"~y~[GO ONLINE] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Put Your Ad Back Online!~s~~n~~n~~b~FAPPAGES VICE CITY >> MY ESCORT LISTING >> PAUSED~s~~n~Unchanged narrative";
        let output = ptbr_dynamic_label(offline).unwrap().to_str().unwrap();
        assert!(output.contains("~y~[FICAR ONLINE] Pressione ~INPUT_CELLPHONE_SELECT~ (A / Enter)"));
        assert!(output.contains("~b~FAPPAGES VICE CITY >> MEU ANÚNCIO >> PAUSADO"));
        assert!(output.ends_with("~s~~n~Unchanged narrative"));
        let online = "~g~[MANAGE LISTING] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Change Rates or Pause Ad!~s~~n~~n~~b~FAPPAGES VICE CITY >> MY ESCORT LISTING >> VIP INCALL~s~~n~Unchanged narrative";
        let output = translate_ptbr(online);
        assert!(output.contains("[GERENCIAR ANÚNCIO]"));
        assert!(output.ends_with("~s~~n~Unchanged narrative"));
        assert!(output.contains("~b~FAPPAGES VICE CITY >> MEU ANÚNCIO >> VIP NO LOCAL"));
    }

    #[test]
    fn ptbr_phone_listing_ui_preserves_descriptions_and_control_markup() {
        assert_eq!(translate_ptbr("Naked"), "Sem roupa");
        assert_eq!(translate_ptbr("Naked [Equipped]"), "Sem roupa [Equipado]");
        assert_eq!(translate_ptbr("Request: Test  |  Pays +$250 + 3D Cash Tips  |  Ready Now"), "Pedido: Test  |  Paga +$250 + gorjetas em dinheiro  |  Disponível agora");
        let s = c"~g~[ACCEPT CLIENT - EARN +$250 + TIPS] Press ~INPUT_CELLPHONE_SELECT~ (A / Enter) to Reply on WhatUp!~s~~n~Original description";
        let t = ptbr_dynamic_label(s).unwrap().to_str().unwrap();
        assert!(t.contains("~INPUT_CELLPHONE_SELECT~ (A / Enter) para responder no WhatUp!"));
        assert!(t.ends_with("~s~~n~Original description"));
        assert!(listing_ui("Unrelated string with Pays + $250", false).is_none());
    }

    #[test]
    fn ptbr_flirt_modal_exact_native_labels() {
        for (source, expected) in [
            ("VICE CITY FLIRT", "PAQUERA EM VICE CITY"),
            ("You catch his eye on the street. Shoot your shot:", "Você troca olhares com ele na rua. Vá em frente:"),
            ("Bold Move - Invite Him Straight Back to Yours", "Abordagem ousada — Convidá-lo direto para sua casa"),
            ("Smooth Compliment - Flirt a Little & Invite Him", "Elogio discreto — Paquerar um pouco e convidá-lo"),
            ("You catch her eye on the street. Shoot your shot:", "Você troca olhares com ela na rua. Vá em frente:"),
            ("Bold Move - Invite Her Straight Back to Yours", "Abordagem ousada — Convidá-la direto para sua casa"),
        ] {
            assert_eq!(translate_ptbr(source), expected);
            assert_eq!(static_ptbr_map().get(source).unwrap().to_str().unwrap(), expected);
        }
    }

    #[test]
    fn every_flirt_button_is_translated_with_a_dash_too() {
        for source in [
            "Play It Smooth - Offer Her a Drink",
            "Be Bold - Invite Her Back to Yours",
            "Smooth Line - Offer a Drink & Invite Her Out",
            "Bold Move - Ask to Take Her Straight Home",
            "Smooth Compliment - Spit Game & Invite Her",
            "Bold Move - Invite Her Straight Back to Yours",
            "Smooth Line - Let Him Buy You a Drink & Invite Him Out",
            "Bold Move - Ask Him to Come Straight Home With You",
            "Smooth Compliment - Flirt a Little & Invite Him",
            "Bold Move - Invite Him Straight Back to Yours",
        ] {
            let expected = exact_ptbr()[source];
            assert_eq!(translate_ptbr(&source.replace('-', "\u{2014}")), expected);
            // (As the game's own texts are served.)
            let label: &'static CStr = Box::leak(CString::new(source.replace('-', "\u{2014}")).unwrap().into_boxed_c_str());
            assert_eq!(ptbr_dynamic_label(label).unwrap().to_str().unwrap(), expected);
        }
    }

    #[test]
    fn ptbr_contacts_and_goodbyes() {
        assert_eq!(static_ptbr_map()["No job tonight, Lucia. Come unwind with me."].to_str().unwrap(), "Sem trabalho hoje, Lucia. Vem relaxar comigo.");
        assert!(static_ptbr_map().contains_key("Studio's wrapped \u{2014} hit me if you're up late."));
        assert_eq!(translate_ptbr("She's leaving now."), "Ela está indo embora agora.");
        assert_eq!(translate_ptbr("Paid Lexy $250 \u{2014} She's leaving now."), "Pago a Lexy: $250. Ela está indo embora agora.");
    }

    #[test]
    fn a_piece_that_is_on_is_translated_too() {
        assert_eq!(translate("Remove Mandy's Bikini", false), "Remover Biqu\u{ed}ni da Mandy");
        assert_eq!(translate("Remove Mandy's Bikini Top", true), "Quitar Top del bikini de Mandy");
        assert_eq!(translate("Remove All Body Hair (Smooth)", false), "Remover todos os pelos corporais");
        assert_eq!(translate("Remove something unknown", false), "Remove something unknown");
    }

    #[test]
    fn ptbr_exact_templates_and_static_storage() {
        assert_eq!(translate_ptbr("Back"), "Voltar");
        assert_eq!(translate_ptbr("Body Preset: Test [SAVED]"), "Predefinição de corpo: Test [SALVO]");
        assert_eq!(translate_ptbr("Untranslated example"), "Untranslated example");
        assert_eq!(static_ptbr_map().get("Back").unwrap().to_str().unwrap(), "Voltar");
        let count = static_ptbr_map().len();
        for i in 0..2048 {
            let value = format!("Test artist {i}");
            assert_eq!(translate_ptbr(&value), value);
        }
        assert_eq!(static_ptbr_map().len(), count);
        assert!(count > 500);
    }
}
