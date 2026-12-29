//! The photos the phone has of the four leads and friends, read from the player's own game files.
//! Nothing of them is in this program; if anything is not as expected there is simply no photo.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const SIDE: usize = 128;
const BYTES: usize = SIDE * SIDE;

/// Whose photo, and the number of its name (`contact_lucia` and so on) in the file.
const PEOPLE: [(&str, u64); 4] = [
    ("lucia", 0x36EE_9397_EF89_C669),
    ("jason", 0x5D6B_EE33_AE68_1F21),
    ("vick", 0x9FA9_6A34_6534_3C0D),
    ("mandy", 0x7027_4B59_CD28_5231),
];

type Photos = HashMap<&'static str, Arc<Vec<u8>>>;
static PHOTOS: OnceLock<Photos> = OnceLock::new();

/// The photo for a name such as "Lucia" or "Vicky (You)", if there is one: see [`crate::List::photo`].
pub fn photo_of(name: &str) -> Option<Arc<Vec<u8>>> {
    let name = name.to_lowercase();
    PHOTOS.get()?.iter().find(|(who, _)| name.starts_with(**who)).map(|(_, p)| p.clone())
}

/// Reads them on a thread of its own.
pub(crate) fn start() {
    let _ = std::thread::Builder::new().name("toji-photos".into()).spawn(|| {
        let Some(game) = game_dir() else { return };
        match read_all(&game) {
            Ok(photos) => {
                tracing::info!("toji ui: {} photos of people read from the game", photos.len());
                let _ = PHOTOS.set(photos);
            }
            Err(e) => tracing::info!("toji ui: no photos of people: {e}"),
        }
    });
}

/// Where Tequila was told the game is.
fn game_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LARP_GAME_DIR") {
        return Some(dir.into());
    }
    let config = PathBuf::from(std::env::var_os("APPDATA")?).join("app.tequila.launcher").join("launcher-config.json");
    let text = std::fs::read_to_string(config).ok()?;
    let value = text.split_once("\"gameDir\"")?.1.split_once('"')?.1.split_once('"')?.0;
    Some(value.replace("\\\\", "\\").into())
}

fn word(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn read_all(game: &Path) -> Result<Photos, String> {
    let path = game.join("data").join("ttdb").join("ui").join("ttdb_ui.ttpf");
    let file = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    read_from(BufReader::new(file), length)
}

struct Chunk {
    at: u64,
    length: usize,
    from: u64,
    to: u64,
}

fn read_from<F: Read + Seek>(mut f: F, length: u64) -> Result<Photos, String> {
    let take = |f: &mut F, n: u64| -> Result<Vec<u8>, String> {
        if n > length {
            return Err("a table longer than the file".into());
        }
        let mut b = vec![0; n as usize];
        f.read_exact(&mut b).map_err(|e| e.to_string())?;
        Ok(b)
    };
    let head = take(&mut f, 24)?;
    let table = take(&mut f, u64::from(word(&head, 4)) * 8)?;
    let index_at = u64::from(word(&head, 16)) << 8;

    let mut chunks = Vec::with_capacity(table.len() / 8);
    let (mut at, mut from) = (index_at, 0u64);
    for entry in table.chunks_exact(8) {
        let (a, b) = (word(entry, 0), word(entry, 4));
        let end = u64::from(a & 0x3FF_FFFF) << 8;
        let to = u64::from(b & 0xF_FFFF) * 0x4000 + u64::from((a >> 30) & 3) * 0x1000;
        if end > at && to > from {
            chunks.push(Chunk { at, length: (end - at) as usize, from, to });
            from = to;
        }
        at = end;
    }

    f.seek(SeekFrom::Start(index_at)).map_err(|e| e.to_string())?;
    let head = take(&mut f, 16)?;
    let count = word(&head, 8) as usize;
    let about = take(&mut f, count as u64 * 16)?;
    let names = take(&mut f, count as u64 * 8)?;

    let mut photos = Photos::new();
    for (who, number) in PEOPLE {
        let Some(i) = names.chunks_exact(8).position(|n| n == number.to_le_bytes()) else { continue };
        let place = u64::from(word(&about, i * 16 + 8) & 0x1F_FFFF) << 12;
        let Some(chunk) = chunks.iter().find(|c| place >= c.from && place < c.to) else { continue };
        f.seek(SeekFrom::Start(chunk.at)).map_err(|e| e.to_string())?;
        let packed = take(&mut f, chunk.length as u64)?;
        let Ok(open) = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&packed, 1 << 22) else { continue };
        let skip = (place - chunk.from) as usize;
        if let Some(points) = open.get(skip..skip + BYTES).and_then(points_of) {
            photos.insert(who, Arc::new(points));
        }
    }
    Ok(photos)
}

/// The blocks lie in pieces of 16 by 16, each in the console's own order.
fn in_order(raw: &[u8]) -> Vec<u8> {
    let side = SIDE / 4;
    let mut out = vec![0u8; BYTES];
    for y in 0..side {
        for x in 0..side {
            let bit = |v: usize, b: usize| (v >> b) & 1;
            let inside = (y & 3) | ((x & 3) << 2) | (bit(y, 2) << 4) | (bit(x, 2) << 5) | (bit(y, 3) << 6) | (bit(x, 3) << 7);
            let from = ((y / 16 * (side / 16) + x / 16) * 256 + inside) * 16;
            let to = (y * side + x) * 16;
            out[to..to + 16].copy_from_slice(&raw[from..from + 16]);
        }
    }
    out
}

/// Blue green red alpha, the colours multiplied by the alpha.
fn points_of(raw: &[u8]) -> Option<Vec<u8>> {
    let mut points = vec![0u32; SIDE * SIDE];
    texture2ddecoder::decode_bc7(&in_order(raw), SIDE, SIDE, &mut points).ok()?;
    let mut out = Vec::with_capacity(points.len() * 4);
    for p in points {
        let [b, g, r, a] = p.to_le_bytes();
        let by = |v: u8| (u16::from(v) * u16::from(a) / 255) as u8;
        out.extend([by(b), by(g), by(r), a]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_gives_no_photos() {
        let read = |b: Vec<u8>| read_from(std::io::Cursor::new(b.clone()), b.len() as u64);
        assert!(read(vec![]).is_err());
        assert!(read(vec![0xFF; 4096]).is_err());
        assert!(read(vec![0; 4096]).is_ok_and(|p| p.is_empty()));
    }

    /// Only where the game is installed.
    #[test]
    fn the_four_photos_are_in_the_game() {
        let Some(game) = game_dir().filter(|d| d.join("data").is_dir()) else { return };
        let photos = read_all(&game).unwrap();
        assert_eq!(photos.len(), 4);
        for (who, p) in &photos {
            assert_eq!(p.len(), SIDE * SIDE * 4);
            if let Some(dir) = std::env::var_os("TOJI_FOTOS") {
                std::fs::write(Path::new(&dir).join(format!("{who}.bgra")), &**p).unwrap();
            }
        }
        PHOTOS.set(photos).ok().unwrap();
        assert!(photo_of("Vicky (You)").is_some() && photo_of("Lucia").is_some() && photo_of("Brian").is_none());
    }
}