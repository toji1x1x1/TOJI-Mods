//! Display-only labels for Lucia Emotes in Portuguese and Spanish (where `es` is set).
use std::borrow::Cow;

fn exact(s: &str, es: bool) -> Option<&'static str> {
    let (portuguese, spanish) = match s {
        "Stop Emote" => ("Parar emote", "Parar emote"),
        "Stop Current Emote" => ("Parar emote atual", "Parar el emote actual"),
        "Next Emote Move" => ("Próximo movimento", "Siguiente movimiento"),
        "Set Mood" => ("Alterar expressão", "Cambiar expresión"),
        "Perform Emote" => ("Executar emote", "Hacer emote"),
        "Facial Mood" => ("Expressão facial", "Expresión facial"),
        "Natural" => ("Natural", "Natural"),
        "Flirty Smile" => ("Sorriso charmoso", "Sonrisa coqueta"),
        "Lip Bite" => ("Morder o lábio", "Morderse el labio"),
        "Kissy Face" => ("Mandar beijo", "Cara de beso"),
        "Sultry Gaze" => ("Olhar charmoso", "Mirada seductora"),
        "Twerk" => ("Dança", "Twerk"),
        "Seductive Dance" => ("Dança", "Baile seductor"),
        "Floor & Lounge" => ("Poses no chão", "Poses en el suelo"),
        "Flirt & Model" => ("Paquera e poses", "Coqueteo y poses"),
        "Custom Poses" => ("Poses personalizadas", "Poses personalizadas"),
        "Custom Pose" => ("Pose personalizada", "Pose personalizada"),
        "Drop .panim in poses/" => ("Coloque arquivos .panim em poses/", "Pon archivos .panim en poses/"),
        "Front Squat Twerk" => ("Dança agachada", "Twerk agachado"),
        "Stage Lean Twerk" => ("Dança inclinada no palco", "Twerk inclinado en el escenario"),
        "Standing Twerk" => ("Dança em pé", "Twerk de pie"),
        "Hands-on-Ground Twerk" => ("Dança com mãos no chão", "Twerk con manos en el suelo"),
        "Drop-Down Twerk" => ("Dança descendo", "Twerk bajando"),
        "Pop-Up Twerk" => ("Dança subindo", "Twerk subiendo"),
        "Street Twerk (Style A)" => ("Dança de rua (estilo A)", "Twerk callejero (estilo A)"),
        "Street Twerk (Style B)" => ("Dança de rua (estilo B)", "Twerk callejero (estilo B)"),
        "Club Twerk Groove" => ("Dança de clube", "Twerk de club"),
        "Twerk Bounce 1" => ("Dança com balanço 1", "Twerk con rebote 1"),
        "Twerk Bounce 2" => ("Dança com balanço 2", "Twerk con rebote 2"),
        "Twerk Bounce 3" => ("Dança com balanço 3", "Twerk con rebote 3"),
        "Twerk Bounce 4" => ("Dança com balanço 4", "Twerk con rebote 4"),
        "Duo Showoff Twerk" => ("Dança em dupla", "Twerk en pareja"),
        "On-Back Floor Twerk" => ("Dança deitada", "Twerk acostada"),
        "Railing Lean Twerk" => ("Dança apoiada no corrimão", "Twerk apoyada en la baranda"),
        "Booth Lean Twerk" => ("Dança apoiada no banco", "Twerk apoyada en el asiento"),
        "Party Girl Groove 1" => ("Dança de festa 1", "Baile de fiesta 1"),
        "Party Girl Groove 2" => ("Dança de festa 2", "Baile de fiesta 2"),
        "Floor Pose G" => ("Pose no chão G", "Pose en el suelo G"),
        "Floor Pose H" => ("Pose no chão H", "Pose en el suelo H"),
        "Sunbathe (Face-Down)" => ("Tomar sol (de bruços)", "Tomar el sol (boca abajo)"),
        "Sunbathe (Face-Up)" => ("Tomar sol (de costas)", "Tomar el sol (boca arriba)"),
        "Ground Yoga Pose" => ("Pose de ioga no chão", "Pose de yoga en el suelo"),
        "Flirty Gaze" => ("Olhar charmoso", "Mirada coqueta"),
        "Blow Kiss Pose" => ("Mandar beijo", "Lanzar un beso"),
        "Model Stance" => ("Pose de modelo", "Pose de modelo"),
        "Confident Stare" => ("Olhar confiante", "Mirada segura"),
        "Dancer Stance Loop" => ("Pose de dança", "Pose de baile"),
        "Club Pose High L" => ("Pose alta à esquerda", "Pose alta a la izquierda"),
        "Club Action High L" => ("Movimento alto à esquerda", "Movimiento alto a la izquierda"),
        "Club Pose High R" => ("Pose alta à direita", "Pose alta a la derecha"),
        "Club Pose Low L" => ("Pose baixa à esquerda", "Pose baja a la izquierda"),
        "Club Action Low R" => ("Movimento baixo à direita", "Movimiento bajo a la derecha"),
        _ => return None,
    };
    Some(if es { spanish } else { portuguese })
}

fn localized(s: &str, es: bool) -> Option<Cow<'_, str>> {
    if let Some(known) = exact(s, es) { return Some(Cow::Borrowed(known)); }
    if let Some(mood) = s.strip_prefix("Mood: ").and_then(|m| exact(m, es)) {
        return Some(Cow::Owned(format!("{}: {mood}", if es { "Expresión" } else { "Expressão" })));
    }
    if let Some((category, count)) = s.strip_prefix("Next ").and_then(|v| v.rsplit_once(" (")) {
        if let Some(numbers) = count.strip_suffix(')') {
            if let Some((a,b)) = numbers.split_once('/') {
                if a.parse::<usize>().is_ok() && b.parse::<usize>().is_ok() {
                    let next = if es { "Siguiente" } else { "Próximo" };
                    let mv = if es { "movimiento" } else { "movimento" };
                    return Some(Cow::Owned(match exact(category, es) {
                        Some(label) => format!("{next} {mv}: {label} ({count}"),
                        None => format!("{next} emote ({count}"),
                    }));
                }
            }
        }
    }
    if let Some(category) = s.strip_prefix("EMOTES - ") {
        let (name, with_variant) = match category.strip_suffix("  (LT/RT Variant)") {
            Some(n) => (n, true),
            None => (category, false),
        };
        let with = if es { "  (LT/RT Variante)" } else { "  (LT/RT Variação)" };
        if let Some(label) = exact(name, es) {
            return Some(Cow::Owned(format!("EMOTES - {label}{}", if with_variant { with } else { "" })));
        }
    }
    None
}

pub fn tr(s: &str) -> Cow<'_, str> {
    let mode = crate::sdk::language::mode();
    if matches!(mode, 3 | 4) {
        if let Some(v) = localized(s, mode == 4) { return v; }
    }
    crate::sdk::language::tr(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ptbr(s: &str) -> Option<Cow<'_, str>> { localized(s, false) }
    #[test]
    fn spanish_labels() {
        assert_eq!(localized("Mood: Lip Bite", true).unwrap(), "Expresión: Morderse el labio");
        assert_eq!(localized("Next Twerk (1/18)", true).unwrap(), "Siguiente movimiento: Twerk (1/18)");
        assert_eq!(localized("EMOTES - Custom Poses  (LT/RT Variant)", true).unwrap(), "EMOTES - Poses personalizadas  (LT/RT Variante)");
    }
    #[test]
    fn neutral_hud_labels_and_counts() {
        assert_eq!(ptbr("Stop Emote").unwrap(), "Parar emote");
        assert_eq!(ptbr("Mood: Flirty Smile").unwrap(), "Expressão: Sorriso charmoso");
        assert_eq!(ptbr("Next Twerk (1/18)").unwrap(), "Próximo movimento: Dança (1/18)");
        assert_eq!(ptbr("EMOTES - Twerk  (LT/RT Variant)").unwrap(), "EMOTES - Dança  (LT/RT Variação)");
        assert_eq!(ptbr("Next Twerk (a/18)"), None);
        assert_eq!(ptbr("Next Unknown Category (1/17)").unwrap(), "Próximo emote (1/17)");
        assert_eq!(ptbr("Next Unknown Category (a/17)"), None);
        assert_eq!(ptbr("My custom label"), None);
    }
}
