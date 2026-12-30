//! The animations of Velvet and the extra poses of Lucia Emotes. They are not in this program: when the
//! player asks for them they are downloaded from a repository of their own, always the same release, and
//! compared with what is expected before anything is written. They were made for BBC Mods.

use std::fs::{self, File};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::files::{State, free_space};
use crate::lang::t;
use crate::mods::{self, Entry, Source, hex};

/// The page for the player to look at.
pub const PAGE: &str = "https://github.com/toji1x1x1/Velvet-Animations";
const FILE: &str = "releases/download/1.0/velvet_animations.zip";
/// Of all the paths and contents taken from it, see [`digest`].
const EXPECTED: &str = "9b6a8b41ae1407b144caab5a5e3ce7fe57ae2bfd1887ec736d60740e8aee08b8";
const DOWNLOAD: &str = "toji-download.tmp";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Where they are in the download, and where they go.
const PLACES: [(&str, &str); 3] = [
    ("intimacy/packs/", "mods/intimacy/packs/"),
    ("intimacy/climax/", "mods/intimacy/climax/"),
    ("lucia_emotes/poses/", "mods/lucia_emotes/poses/"),
];

pub fn is_animation(name: &str) -> bool {
    PLACES.iter().any(|(_, to)| name.starts_with(to))
}

pub fn state(tequila: &Path) -> State {
    let Some(record) = mods::read_record(tequila) else { return State::Original };
    let mut ours = record.files.iter().filter(|f| f.path.starts_with(PLACES[0].1) && f.path.ends_with(".panim")).peekable();
    if ours.peek().is_none() {
        State::Original
    } else if ours.all(|f| tequila.join(&f.path).is_file()) {
        State::Installed
    } else {
        State::Partial
    }
}

pub fn install(tequila: &Path, step: &dyn Fn(&str)) -> Result<(), String> {
    if !mods::present(tequila) {
        return Err(t!("Instale os mods primeiro.", "Install the mods first.", "Instala los mods primero."));
    }
    if free_space(tequila).is_some_and(|free| free < 450 * 1024 * 1024) {
        return Err(t!("falta espaço no disco do Tequila: são precisos 450 MB livres.", "not enough space on the Tequila drive: 450 MB free are needed.", "falta espacio en el disco de Tequila: se necesitan 450 MB libres."));
    }
    let file = tequila.join(DOWNLOAD);
    let result = download(&file, step).and_then(|()| {
        let zip = File::open(&file).ok().and_then(|f| ZipArchive::new(f).ok());
        unpack(tequila, &mut zip.ok_or_else(damaged)?, EXPECTED, step)
    });
    let _ = fs::remove_file(&file);
    result
}

fn damaged() -> String {
    t!("o que foi baixado não é o esperado, e nada foi copiado. Tente de novo.", "the download is not what was expected, and nothing was copied. Try again.", "lo descargado no es lo esperado y no se copió nada. Inténtalo de nuevo.")
}

/// With the curl that comes with Windows.
fn download(to: &Path, step: &dyn Fn(&str)) -> Result<(), String> {
    let failed = || t!("não consegui baixar do GitHub. Confira a internet e tente de novo.", "could not download from GitHub. Check your connection and try again.", "no se pudo descargar de GitHub. Revisa tu conexión e inténtalo de nuevo.");
    let _ = fs::remove_file(to);
    step(&t!("Animações: baixando do GitHub", "Animations: downloading from GitHub", "Animaciones: descargando de GitHub"));
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let mut curl = Command::new(Path::new(&windows).join("System32").join("curl.exe"))
        .args(["--fail", "--location", "--silent", "--proto", "=https", "--retry", "3", "--connect-timeout", "20", "--speed-limit", "1000", "--speed-time", "60", "--output"])
        .arg(to)
        .arg(format!("{PAGE}/{FILE}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|_| failed())?;
    let mut shown = 0;
    loop {
        if let Some(end) = curl.try_wait().map_err(|_| failed())? {
            return if end.success() { Ok(()) } else { Err(failed()) };
        }
        let now = fs::metadata(to).map_or(0, |m| m.len() / 1_000_000);
        if now != shown {
            shown = now;
            step(&t!("Animações: baixando do GitHub, {now} MB", "Animations: downloading from GitHub, {now} MB", "Animaciones: descargando de GitHub, {now} MB"));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The path in Tequila of a file of the download, if it is wanted.
fn place(name: &str) -> Option<String> {
    PLACES.iter().find_map(|(from, to)| Some(format!("{to}{}", name.strip_prefix(from)?)))
}

/// One number for all of the files, which come sorted by their path.
fn digest(files: &[Entry]) -> String {
    let mut all = Sha256::new();
    for f in files {
        all.update(format!("{}\n{}\n", f.path, f.sha256));
    }
    hex(&all.finalize())
}

fn unpack(tequila: &Path, zip: &mut ZipArchive<impl Source>, expected: &str, step: &dyn Fn(&str)) -> Result<(), String> {
    step(&t!("Animações: conferindo", "Animations: checking", "Animaciones: comprobando"));
    let mut wanted: Vec<(usize, Entry)> = Vec::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|_| damaged())?;
        let Some(path) = place(file.name()).filter(|_| file.is_file()) else { continue };
        let mut sum = Sha256::new();
        std::io::copy(&mut file, &mut sum).map_err(|_| damaged())?;
        wanted.push((i, Entry { path, sha256: hex(&sum.finalize()) }));
    }
    wanted.sort_by(|a, b| a.1.path.cmp(&b.1.path));
    let files: Vec<Entry> = wanted.iter().map(|w| w.1.clone()).collect();
    if files.is_empty() || digest(&files) != expected {
        return Err(damaged());
    }
    let total = wanted.len();
    let mut written = Vec::with_capacity(total);
    let mut result = Ok(());
    for (done, (i, entry)) in wanted.into_iter().enumerate() {
        if done % 25 == 0 {
            step(&t!("Animações: copiando {} de {total}", "Animations: copying {} of {total}", "Animaciones: copiando {} de {total}", done + 1));
        }
        let mut bytes = Vec::new();
        result = match zip.by_index(i).map_err(|_| damaged()).and_then(|mut f| f.read_to_end(&mut bytes).map_err(|_| damaged())) {
            Ok(_) => mods::put(tequila, &entry.path, &bytes),
            Err(e) => Err(e),
        };
        if result.is_err() {
            break;
        }
        written.push(entry);
    }
    // (What was copied is noted even if the rest failed, so that it can be removed.)
    mods::note(tequila, written).and(result)
}

/// Only the animations, whoever installed them: this program's download or a complete package.
pub fn remove(tequila: &Path, step: &dyn Fn(&str)) -> Result<(), String> {
    step(&t!("Animações: removendo", "Animations: removing", "Animaciones: quitando"));
    mods::take_out(tequila, is_animation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::scratch;
    use std::io::{Cursor, Write};

    fn archive(files: &[(&str, &str)]) -> ZipArchive<Cursor<Vec<u8>>> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opt = zip::write::SimpleFileOptions::default();
        z.add_directory("intimacy/packs/", opt).unwrap();
        for (name, text) in files {
            z.start_file(*name, opt).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        ZipArchive::new(z.finish().unwrap()).unwrap()
    }

    fn with_mods(name: &str) -> std::path::PathBuf {
        let t = scratch(name);
        fs::create_dir_all(t.join("mods")).unwrap();
        fs::write(t.join("mods/toji-instalado.json"), r#"{"version":"1","files":[]}"#).unwrap();
        fs::write(t.join("mods/TOJI.dll"), "dll").unwrap();
        t
    }

    fn sum(path: &str, text: &str) -> Entry {
        Entry { path: path.into(), sha256: hex(&Sha256::digest(text)) }
    }

    #[test]
    fn only_what_is_expected_is_copied_and_removed() {
        let t = with_mods("animacoes");
        let mut zip = archive(&[
            ("lucia_emotes/poses/1.panim", "pose"),
            ("intimacy/packs/a/1.panim", "um"),
            ("intimacy/src/lib.rs", "codigo"), ("lucia_emotes/config.json", "outro"),
            ("README.md", "texto"),
        ]);
        let expected = digest(&[sum("mods/intimacy/packs/a/1.panim", "um"), sum("mods/lucia_emotes/poses/1.panim", "pose")]);
        assert_eq!(state(&t), State::Original);
        assert!(unpack(&t, &mut zip, "outro", &|_| {}).is_err());
        assert!(!t.join("mods/intimacy").exists(), "nothing is copied from another download");
        unpack(&t, &mut zip, &expected, &|_| {}).unwrap();
        assert_eq!(state(&t), State::Installed);
        assert_eq!(fs::read_to_string(t.join("mods/lucia_emotes/poses/1.panim")).unwrap(), "pose");
        assert!(!t.join("mods/intimacy/src").exists() && !t.join("mods/lucia_emotes/config.json").exists());
        // Again: noted once.
        unpack(&t, &mut zip, &expected, &|_| {}).unwrap();
        assert_eq!(mods::read_record(&t).unwrap().files.len(), 2);
        fs::write(t.join("mods/lucia_emotes/poses/minha.panim"), "do jogador").unwrap();
        remove(&t, &|_| {}).unwrap();
        assert_eq!(state(&t), State::Original);
        assert!(!t.join("mods/intimacy").exists());
        assert!(t.join("mods/lucia_emotes/poses/minha.panim").is_file() && mods::recorded(&t));
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn the_mods_come_first() {
        let t = scratch("animacoes-sem-mods");
        assert!(install(&t, &|_| {}).is_err());
        fs::remove_dir_all(&t).unwrap();
        // The record alone is not enough.
        let t = with_mods("animacoes-so-registro");
        fs::remove_file(t.join("mods/TOJI.dll")).unwrap();
        assert!(install(&t, &|_| {}).is_err());
        assert!(!t.join("mods/intimacy").exists());
        fs::remove_dir_all(&t).unwrap();
    }

    /// The real download, into a folder of its own. TOJI_COMPARE = a complete `mods` folder, if there is one.
    #[test]
    #[ignore = "downloads 90 MB"]
    fn the_real_download() {
        let t = with_mods("baixado");
        install(&t, &|m| println!("{m}")).unwrap();
        assert_eq!(state(&t), State::Installed);
        assert!(!t.join(DOWNLOAD).exists());
        let files = mods::read_record(&t).unwrap().files;
        println!("{} arquivos", files.len());
        if let Some(full) = std::env::var_os("TOJI_COMPARE") {
            for f in &files {
                let same = |p: &Path| String::from_utf8_lossy(&fs::read(p).unwrap()).replace('\r', "");
                let other = Path::new(&full).join(f.path.strip_prefix("mods/").unwrap());
                if other.exists() || f.path.ends_with(".panim") {
                    assert_eq!(same(&t.join(&f.path)), same(&other), "{}", f.path);
                }
            }
        }
        remove(&t, &|_| {}).unwrap();
        assert_eq!(fs::read_dir(t.join("mods")).unwrap().count(), 2, "only the record and the DLL");
        fs::remove_dir_all(&t).unwrap();
    }
}
