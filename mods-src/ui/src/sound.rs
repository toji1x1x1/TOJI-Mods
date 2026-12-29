//! Two soft notes when a window opens or closes, and a faint tick for a change.

use std::sync::OnceLock;

use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

const RATE: u32 = 44_100;

#[derive(Clone, Copy)]
pub(crate) enum Sound {
    Open,
    Close,
    Tick,
}

/// (frequency, begins at, lasts, loudness)
type Note = (f32, f32, f32, f32);

fn wave(notes: &[Note]) -> Vec<u8> {
    let end = notes.iter().map(|n| n.1 + n.2).fold(0.0, f32::max);
    let count = (end * RATE as f32) as usize;
    let mut bytes = Vec::with_capacity(44 + count * 2);
    let data = (count * 2) as u32;
    bytes.extend(b"RIFF");
    bytes.extend((36 + data).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data.to_le_bytes());
    for i in 0..count {
        let t = i as f32 / RATE as f32;
        let mut sum = 0.0;
        for &(frequency, from, lasts, loud) in notes {
            let at = t - from;
            if at < 0.0 || at > lasts {
                continue;
            }
            // Up in 12 ms, then away softly.
            let shape = (at / 0.012).min(1.0) * (1.0 - at / lasts).powi(2);
            sum += (at * frequency * std::f32::consts::TAU).sin() * shape * loud;
        }
        bytes.extend(((sum.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    bytes
}

pub(crate) fn play(sound: Sound) {
    static ALL: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        [
            wave(&[(523.25, 0.0, 0.22, 0.055), (783.99, 0.07, 0.30, 0.055)]),
            wave(&[(659.25, 0.0, 0.18, 0.05), (440.0, 0.06, 0.26, 0.05)]),
            wave(&[(1174.66, 0.0, 0.05, 0.022)]),
        ]
    });
    // SAFETY: the sounds are never freed, as it needs while it plays them on.
    unsafe {
        let _ = PlaySoundW(PCWSTR(all[sound as usize].as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_says_its_own_length() {
        let bytes = wave(&[(440.0, 0.0, 0.1, 0.05)]);
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize, bytes.len() - 44);
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize, bytes.len() - 8);
        let peak = bytes[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
        assert!(peak > 500 && peak < 2000, "{peak}");
    }
}
