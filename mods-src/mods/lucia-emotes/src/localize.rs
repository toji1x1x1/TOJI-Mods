//! Display-only PT-BR labels for Lucia Emotes. The host's other locales remain intact.
use std::borrow::Cow;

fn ptbr_exact(s: &str) -> Option<&'static str> {
    Some(match s {
        "Stop Emote" => "Parar emote",
        "Stop Current Emote" => "Parar emote atual",
        "Next Emote Move" => "Próximo movimento",
        "Set Mood" => "Alterar expressão",
        "Perform Emote" => "Executar emote",
        "Facial Mood" => "Expressão facial",
        "Natural" => "Natural",
        "Flirty Smile" => "Sorriso charmoso",
        "Lip Bite" => "Morder o lábio",
        "Kissy Face" => "Mandar beijo",
        "Sultry Gaze" => "Olhar charmoso",
        "Twerk" => "Dança",
        "Seductive Dance" => "Dança",
        "Floor & Lounge" => "Poses no chão",
        "Flirt & Model" => "Paquera e poses",
        "Custom Poses" => "Poses personalizadas",
        "Custom Pose" => "Pose personalizada",
        "Drop .panim in poses/" => "Coloque arquivos .panim em poses/",
        "Front Squat Twerk" => "Dança agachada",
        "Stage Lean Twerk" => "Dança inclinada no palco",
        "Standing Twerk" => "Dança em pé",
        "Hands-on-Ground Twerk" => "Dança com mãos no chão",
        "Drop-Down Twerk" => "Dança descendo",
        "Pop-Up Twerk" => "Dança subindo",
        "Street Twerk (Style A)" => "Dança de rua (estilo A)",
        "Street Twerk (Style B)" => "Dança de rua (estilo B)",
        "Club Twerk Groove" => "Dança de clube",
        "Twerk Bounce 1" => "Dança com balanço 1",
        "Twerk Bounce 2" => "Dança com balanço 2",
        "Twerk Bounce 3" => "Dança com balanço 3",
        "Twerk Bounce 4" => "Dança com balanço 4",
        "Duo Showoff Twerk" => "Dança em dupla",
        "On-Back Floor Twerk" => "Dança deitada",
        "Railing Lean Twerk" => "Dança apoiada no corrimão",
        "Booth Lean Twerk" => "Dança apoiada no banco",
        "Party Girl Groove 1" => "Dança de festa 1",
        "Party Girl Groove 2" => "Dança de festa 2",
        "Floor Pose G" => "Pose no chão G",
        "Floor Pose H" => "Pose no chão H",
        "Sunbathe (Face-Down)" => "Tomar sol (de bruços)",
        "Sunbathe (Face-Up)" => "Tomar sol (de costas)",
        "Ground Yoga Pose" => "Pose de ioga no chão",
        "Flirty Gaze" => "Olhar charmoso",
        "Blow Kiss Pose" => "Mandar beijo",
        "Model Stance" => "Pose de modelo",
        "Confident Stare" => "Olhar confiante",
        "Dancer Stance Loop" => "Pose de dança",
        "Club Pose High L" => "Pose alta à esquerda",
        "Club Action High L" => "Movimento alto à esquerda",
        "Club Pose High R" => "Pose alta à direita",
        "Club Pose Low L" => "Pose baixa à esquerda",
        "Club Action Low R" => "Movimento baixo à direita",
        _ => return None,
    })
}

fn ptbr(s: &str) -> Option<Cow<'_, str>> {
    if let Some(exact) = ptbr_exact(s) { return Some(Cow::Borrowed(exact)); }
    if let Some(mood) = s.strip_prefix("Mood: ").and_then(ptbr_exact) {
        return Some(Cow::Owned(format!("Expressão: {mood}")));
    }
    if let Some((category, count)) = s.strip_prefix("Next ").and_then(|v| v.rsplit_once(" (")) {
        if let Some(numbers) = count.strip_suffix(')') {
            if let Some((a,b)) = numbers.split_once('/') {
                if a.parse::<usize>().is_ok() && b.parse::<usize>().is_ok() {
                    return Some(Cow::Owned(match ptbr_exact(category) {
                        Some(label) => format!("Próximo movimento: {label} ({count}"),
                        None => format!("Próximo emote ({count}"),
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
        if let Some(label) = ptbr_exact(name) {
            return Some(Cow::Owned(format!("EMOTES - {label}{}", if with_variant { "  (LT/RT Variação)" } else { "" })));
        }
    }
    None
}

pub fn tr(s: &str) -> Cow<'_, str> {
    if crate::sdk::language::mode() == 3 {
        if let Some(v) = ptbr(s) { return v; }
    }
    crate::sdk::language::tr(s)
}

#[cfg(test)]
mod tests {
    use super::*;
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
