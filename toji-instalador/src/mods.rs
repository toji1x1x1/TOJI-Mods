//! The mods themselves: the zip at the end of this program, unpacked into Tequila's `mods` folder.
//!
//! - `mods/body_studio/` and the settings of Lucia Emotes are only a start: never written over a file
//!   that is there, and only removed while unchanged.
//! - A name ending in `/` is a folder that begins empty.
//! - Everything else is replaced on install and removed on uninstall.
//! - The animations that were downloaded stay when a package without any is installed.
//! - Files the mods or the player made (presets, `toji.ini`) are in no list, so they stay.

use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::animations::is_animation;
use crate::files::{State, free_space, refuse_if_open};
use crate::lang::t;

const DLL: &str = "mods/TOJI.dll";
/// The only file beside Tequila itself: reads presets into `mods\body_studio`.
const PRESET_INSTALLER: &str = "VI-Body-Preset-Installer.exe";
const RECORD: &str = "toji-instalado.json";
const PACKAGE_INFO: &str = "toji-pacote.json";
/// What the player changes: a file that is there is never replaced.
const PLAYERS: [&str; 3] = ["mods/body_studio/", "mods/lucia_emotes/config.json", "mods/TOJIHook/vice/OStimGTA.ini"];

fn is_players(name: &str) -> bool {
    PLAYERS.iter().any(|p| name.starts_with(p))
}

/// Earlier forms of the same mods. Next to the new DLL they would win over the parts inside it.
const REPLACED: [&str; 12] = [
    "bbc_mods.dll",
    "BBCVIHook.dll",
    "car_wardrobe.dll",
    "custom_radio.dll",
    "lucia_emotes.dll",
    "salon_plus.dll",
    "vi_body.dll",
    "zz_BBCVIFrame.dll",
    "zz_bbc_native_bridge.dll",
    "zz_bbc_menu_ptbr.dll",
    "bbc-native-init.txt",
    "bbc-native-init.example.txt",
];

const OLD_LOADER: &str = "xinput1_4.dll";
const HOOK_FOLDER: &str = "TOJIHook";
const OLD_HOOK_FOLDER: &str = "BBCVIHook";

#[derive(Serialize, Deserialize)]
pub struct Record {
    version: String,
    pub files: Vec<Entry>,
}

impl Record {
    /// Written by the animations alone: the mods were not installed by this program.
    fn only_animations(&self) -> bool {
        self.version.is_empty()
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Entry {
    pub path: String,
    pub sha256: String,
}

#[derive(Deserialize)]
struct PackageInfo {
    version: String,
}

pub trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

/// This program, with the zip after its own bytes.
pub fn own_package() -> Result<ZipArchive<File>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = File::open(exe).map_err(|e| e.to_string())?;
    ZipArchive::new(file).map_err(|_| t!("este instalador está sem o pacote dos mods. Baixe-o de novo.", "this installer is missing the mods package. Download it again.", "a este instalador le falta el paquete de los mods. Descárgalo de nuevo."))
}

pub fn package_version(zip: &mut ZipArchive<impl Source>) -> Option<String> {
    let info: PackageInfo = serde_json::from_reader(zip.by_name(PACKAGE_INFO).ok()?).ok()?;
    Some(info.version)
}

pub fn tequila_folder(picked: &Path) -> Option<PathBuf> {
    picked
        .ancestors()
        .find(|p| p.join("tequila-launcher.exe").is_file() || p.join("native").join("tequila.exe").is_file())
        .map(Path::to_path_buf)
}

fn record_file(tequila: &Path) -> PathBuf {
    tequila.join("mods").join(RECORD)
}

pub fn read_record(tequila: &Path) -> Option<Record> {
    serde_json::from_str(&fs::read_to_string(record_file(tequila)).ok()?).ok()
}

pub fn recorded(tequila: &Path) -> bool {
    read_record(tequila).is_some()
}

/// Whether the package brings the animations itself.
pub fn has_animations(zip: &ZipArchive<impl Source>) -> bool {
    zip.file_names().any(is_animation)
}

fn no_write(e: std::io::Error) -> String {
    t!("não consegui gravar na pasta do Tequila ({e}).", "could not write to the Tequila folder ({e}).", "no se pudo escribir en la carpeta de Tequila ({e}).")
}

/// Writes one file of the mods, whole or not at all.
pub fn put(tequila: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let to = target(tequila, name).ok_or(t!("o pacote dos mods tem um caminho inválido.", "the mods package has an invalid path.", "el paquete de los mods tiene una ruta no válida."))?;
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir).map_err(no_write)?;
    }
    let tmp = to.with_extension("toji-tmp");
    fs::write(&tmp, bytes).map_err(no_write)?;
    fs::rename(&tmp, &to).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        no_write(e)
    })
}

fn write_record(tequila: &Path, record: &Record) -> Result<(), String> {
    let json = serde_json::to_string_pretty(record).map_err(|e| e.to_string())?;
    fs::write(record_file(tequila), json).map_err(no_write)
}

/// Adds files to what is noted as installed.
pub fn note(tequila: &Path, files: Vec<Entry>) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    let mut record = read_record(tequila).unwrap_or(Record { version: String::new(), files: Vec::new() });
    record.files.retain(|f| !files.iter().any(|n| n.path == f.path));
    record.files.extend(files);
    write_record(tequila, &record)
}

/// Removes some of the installed files, and only those.
pub fn take_out(tequila: &Path, which: impl Fn(&str) -> bool) -> Result<(), String> {
    let Some(mut record) = read_record(tequila) else { return Ok(()) };
    let (out, stay): (Vec<Entry>, Vec<Entry>) = record.files.into_iter().partition(|f| which(&f.path));
    let left = remove(tequila, &out);
    if left > 0 {
        return Err(t!("{left} arquivos dos mods não puderam ser apagados. Feche o jogo e tente de novo.", "{left} mod files could not be deleted. Close the game and try again.", "no se pudieron borrar {left} archivos de los mods. Cierra el juego e inténtalo de nuevo."));
    }
    if stay.is_empty() && record.version.is_empty() {
        return fs::remove_file(record_file(tequila)).map_err(no_write);
    }
    record.files = stay;
    write_record(tequila, &record)
}

/// `Partial`: another version, put there without this program, or with files missing.
pub fn state(tequila: &Path, version: Option<&str>) -> State {
    if !tequila.join(DLL).is_file() && !tequila.join("mods/bbc_mods.dll").is_file() {
        return State::Original;
    }
    let whole = |r: &Record| {
        let needed = |f: &&Entry| !f.path.ends_with('/') && !is_players(&f.path) && !is_animation(&f.path);
        r.files.iter().filter(needed).all(|f| target(tequila, &f.path).is_some_and(|p| p.is_file()))
    };
    match read_record(tequila) {
        Some(r) if Some(r.version.as_str()) == version && whole(&r) => State::Installed,
        _ => State::Partial,
    }
}

/// A path of the list, only if it stays inside Tequila's `mods` folder or is the preset installer.
fn target(tequila: &Path, name: &str) -> Option<PathBuf> {
    if name == PRESET_INSTALLER {
        return Some(tequila.join(name));
    }
    let rel = Path::new(name);
    let plain = rel.components().all(|c| matches!(c, Component::Normal(_)));
    (plain && rel.starts_with("mods") && rel != Path::new("mods") && !name.contains(':')).then(|| tequila.join(rel))
}

pub fn install(tequila: &Path, zip: &mut ZipArchive<impl Source>, step: impl Fn(&str)) -> Result<(), String> {
    let text = no_write;
    let version = package_version(zip).ok_or(t!("o pacote dos mods está incompleto. Baixe o instalador de novo.", "the mods package is incomplete. Download the installer again.", "el paquete de los mods está incompleto. Descarga el instalador de nuevo."))?;
    let mut size = 0;
    for i in 0..zip.len() {
        size += zip.by_index_raw(i).map_err(|e| e.to_string())?.size();
    }
    if free_space(tequila).is_some_and(|free| free < size + 64 * 1024 * 1024) {
        return Err(t!("falta espaço no disco do Tequila: são precisos {} MB livres.", "not enough space on the Tequila drive: {} MB free are needed.", "falta espacio en el disco de Tequila: se necesitan {} MB libres.", size / 1_000_000 + 64));
    }
    let mods = tequila.join("mods");
    fs::create_dir_all(&mods).map_err(text)?;
    for dll in [tequila.join(DLL), mods.join("bbc_mods.dll")] {
        if dll.is_file() {
            refuse_if_open(&dll)?;
        }
    }

    let previous = read_record(tequila);
    let mut files: Vec<Entry> = Vec::new();
    let total = zip.len();
    // The DLL last: with it the mods start, and by then everything they read is there.
    let mut order: Vec<usize> = (0..total).collect();
    order.sort_by_key(|&i| zip.name_for_index(i) == Some(DLL));
    for (done, i) in order.into_iter().enumerate() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().replace('\\', "/");
        if name == PACKAGE_INFO {
            continue;
        }
        let to = target(tequila, &name).ok_or(t!("o pacote dos mods tem um caminho inválido.", "the mods package has an invalid path.", "el paquete de los mods tiene una ruta no válida."))?;
        if entry.is_dir() {
            fs::create_dir_all(&to).map_err(text)?;
            files.push(Entry { path: name, sha256: String::new() });
            continue;
        }
        if done % 25 == 0 {
            step(&t!("Mods: copiando {} de {total}", "Mods: copying {} of {total}", "Mods: copiando {} de {total}", done + 1));
        }
        if is_players(&name) && to.exists() {
            // Still ours if an earlier installation put it there.
            if let Some(old) = previous.as_ref().and_then(|r| r.files.iter().find(|f| f.path == name)) {
                files.push(old.clone());
            }
            continue;
        }
        if name == DLL {
            step(&t!("Mods: separando as versões antigas", "Mods: setting old versions aside", "Mods: apartando las versiones antiguas"));
            set_aside(tequila, previous.as_ref().is_none_or(Record::only_animations))?;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes).map_err(|_| t!("o pacote dos mods está danificado. Baixe o instalador de novo.", "the mods package is damaged. Download the installer again.", "el paquete de los mods está dañado. Descarga el instalador de nuevo."))?;
        put(tequila, &name, &bytes)?;
        files.push(Entry { sha256: hex(&Sha256::digest(&bytes)), path: name });
    }
    if let Some(old) = &previous {
        if !files.iter().any(|f| is_animation(&f.path)) {
            files.extend(old.files.iter().filter(|f| is_animation(&f.path)).cloned());
        }
        // Files of the earlier version that this one no longer has.
        let gone: Vec<Entry> = old.files.iter().filter(|f| !files.iter().any(|n| n.path == f.path)).cloned().collect();
        remove(tequila, &gone);
    }
    write_record(tequila, &Record { version, files })
}

/// Moves the earlier forms of the mods out of `mods`, so they do not run too.
fn set_aside(tequila: &Path, with_dll: bool) -> Result<(), String> {
    let mods = tequila.join("mods");
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let dir = tequila.join("TOJI-versoes-antigas").join(stamp.to_string());
    let mut moves: Vec<(PathBuf, PathBuf)> =
        REPLACED.into_iter().map(|n| (mods.join(n), dir.join(n))).filter(|(from, _)| from.is_file()).collect();
    if with_dll && tequila.join(DLL).is_file() {
        moves.push((tequila.join(DLL), dir.join("TOJI.dll")));
    }
    let loader = tequila.join(OLD_LOADER);
    if is_old_loader(&loader) {
        moves.push((loader, dir.join(OLD_LOADER)));
    }
    let text = |e: std::io::Error| t!("não consegui separar as versões antigas dos mods ({e}).", "the old versions of the mods could not be set aside ({e}).", "no se pudieron apartar las versiones antiguas de los mods ({e}).");
    // The Hook's folder has a new name. What the player put in it goes along; its own parts are already there.
    let (old, new) = (mods.join(OLD_HOOK_FOLDER), mods.join(HOOK_FOLDER));
    let mut dirs = Vec::new();
    if old.is_dir() {
        let mut found = Vec::new();
        walk(&old, &mut found, &mut dirs).map_err(text)?;
        for from in found {
            let rel = from.strip_prefix(&old).unwrap_or(&from).to_path_buf();
            let part = rel.starts_with("compat") || rel.extension().is_some_and(|e| e.eq_ignore_ascii_case("log"));
            let to = new.join(&rel);
            let to = if part || to.exists() { dir.join(OLD_HOOK_FOLDER).join(&rel) } else { to };
            moves.push((from, to));
        }
    }
    for (from, to) in moves {
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(text)?;
        }
        fs::rename(from, to).map_err(text)?;
    }
    for d in dirs.into_iter().rev() {
        let _ = fs::remove_dir(d); // only if empty
    }
    Ok(())
}

/// Every file below `dir`, and every folder with `dir` first (a folder before what is in it).
fn walk(dir: &Path, files: &mut Vec<PathBuf>, dirs: &mut Vec<PathBuf>) -> std::io::Result<()> {
    dirs.push(dir.to_path_buf());
    for item in fs::read_dir(dir)? {
        let item = item?;
        // (A link is moved as it is, never followed.)
        if item.file_type()?.is_dir() {
            walk(&item.path(), files, dirs)?;
        } else {
            files.push(item.path());
        }
    }
    Ok(())
}

/// BBC's own loader, for Classic. `TOJI.dll` starts without it, and while it is there Tequila refuses to install
/// VISE, which has a file of the same name. VISE's file is never touched.
fn is_old_loader(file: &Path) -> bool {
    let small = fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() < 4 * 1024 * 1024);
    let has = |bytes: &[u8], what: &[u8]| bytes.windows(what.len()).any(|w| w == what);
    small && fs::read(file).is_ok_and(|b| has(&b, b"bbc_loader_active") && !has(&b, b"vise_core"))
}

pub fn uninstall(tequila: &Path, step: impl Fn(&str)) -> Result<(), String> {
    let dll = tequila.join(DLL);
    if dll.is_file() {
        refuse_if_open(&dll)?;
    }
    step(&t!("Mods: removendo", "Mods: removing", "Mods: quitando"));
    let record = read_record(tequila)
        .ok_or(t!("os mods não foram instalados por este programa. Clique em Instalar primeiro e desinstale depois.", "the mods were not installed by this program. Click Install first, then uninstall.", "los mods no se instalaron con este programa. Haz clic en Instalar primero y desinstala después."))?;
    let left = remove(tequila, &record.files);
    if left > 0 {
        return Err(t!("{left} arquivos dos mods não puderam ser apagados. Feche o jogo e tente de novo.", "{left} mod files could not be deleted. Close the game and try again.", "no se pudieron borrar {left} archivos de los mods. Cierra el juego e inténtalo de nuevo."));
    }
    fs::remove_file(record_file(tequila)).map_err(|e| t!("não consegui terminar a remoção ({e}).", "the removal could not be finished ({e}).", "no se pudo terminar la eliminación ({e})."))
}

/// How many could not be deleted.
fn remove(tequila: &Path, files: &[Entry]) -> usize {
    let mut left = 0;
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mods = tequila.join("mods");
    for f in files {
        let Some(path) = target(tequila, &f.path) else { continue };
        if f.path.ends_with('/') {
            dirs.extend(path.ancestors().take_while(|d| *d != mods && d.starts_with(&mods)).map(Path::to_path_buf));
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let changed = is_players(&f.path) && fs::read(&path).map_or(true, |b| hex(&Sha256::digest(&b)) != f.sha256);
        if changed {
            continue;
        }
        if fs::remove_file(&path).is_err() {
            left += 1;
            continue;
        }
        dirs.extend(path.ancestors().skip(1).take_while(|d| *d != mods && d.starts_with(&mods)).map(Path::to_path_buf));
    }
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    dirs.dedup();
    for d in dirs {
        let _ = fs::remove_dir(d); // only if empty
    }
    left
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::scratch;
    use std::io::{Cursor, Write};

    fn package(version: &str, files: &[(&str, &str)]) -> ZipArchive<Cursor<Vec<u8>>> {
        // As in the program: other bytes come first.
        let mut out = Cursor::new(b"MZ outro conteudo".to_vec());
        out.set_position(17);
        let mut z = zip::ZipWriter::new(out);
        let opt = zip::write::SimpleFileOptions::default();
        z.start_file(PACKAGE_INFO, opt).unwrap();
        write!(z, "{{\"version\":\"{version}\"}}").unwrap();
        for (name, text) in files {
            z.start_file(*name, opt).unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        ZipArchive::new(z.finish().unwrap()).unwrap()
    }

    fn read(p: PathBuf) -> String {
        fs::read_to_string(p).unwrap()
    }

    #[test]
    fn install_update_and_uninstall_keep_what_the_player_made() {
        let t = scratch("mods");
        let m = t.join("mods");
        let presets = m.join("body_studio").join("presets");
        fs::create_dir_all(&presets).unwrap();
        fs::write(m.join("bbc_mods.dll"), "antiga").unwrap();
        fs::write(m.join("vi_body.dll"), "antiga").unwrap();
        fs::write(m.join("BBCVIHook.dll"), "antiga").unwrap();
        let old_hook = m.join("BBCVIHook");
        for (file, text) in [
            ("compat/ViceHook.dll", "antiga"), ("compat/outra.asi", "antiga"), ("lib/ajuda.luau", "antiga"), ("vise.log", "log"),
            ("scripts/dele.luau", "script"), ("scripts/.data/dele.json", "dados"), ("plugins/x.dll", "plugin"), ("BBCVIHook.ini", "ini"),
        ] {
            fs::create_dir_all(old_hook.join(file).parent().unwrap()).unwrap();
            fs::write(old_hook.join(file), text).unwrap();
        }
        fs::create_dir_all(old_hook.join("vice")).unwrap();
        fs::write(t.join("xinput1_4.dll"), "MZ bbc_loader_active").unwrap();
        fs::create_dir_all(m.join("lucia_emotes")).unwrap();
        fs::write(m.join("lucia_emotes").join("config.json"), "meu ajuste").unwrap();
        fs::write(m.join("outro_mod.dll"), "de outra pessoa").unwrap();
        fs::write(m.join("toji.ini"), "a = 1").unwrap();
        fs::write(presets.join("meu.json"), "meu").unwrap();
        fs::write(presets.join("b.json"), "ja existia").unwrap();
        assert_eq!(state(&t, Some("1")), State::Partial);
        assert!(uninstall(&t, |_| {}).is_err(), "nothing recorded yet");
        assert_eq!(read(m.join("bbc_mods.dll")), "antiga");

        let mut one = package("1", &[
            ("mods/TOJI.dll", "nova"),
            ("mods/TOJIHook/scripts/", ""),
            ("mods/TOJIHook/vice/", ""),
            ("mods/lucia_emotes/config.json", "padrao"),
            ("mods/TOJIHook/lib/ajuda.luau", "nova"),
            ("mods/TOJIHook/compat/ViceHook.dll", "nova"),
            ("mods/intimacy/packs/x/1.panim", "1"),
            ("mods/intimacy/packs/y/2.panim", "2"),
            (PRESET_INSTALLER, "presets"),
            ("mods/body_studio/presets/a.json", "a"),
            ("mods/body_studio/presets/b.json", "b"),
            ("mods/body_studio/presets/c.json", "c"),
        ]);
        install(&t, &mut one, |_| {}).unwrap();
        assert_eq!(state(&t, Some("1")), State::Installed);
        assert_eq!(read(m.join("TOJI.dll")), "nova");
        assert_eq!(read(presets.join("b.json")), "ja existia");
        assert!(!m.join("vi_body.dll").exists());
        let aside = fs::read_dir(t.join("TOJI-versoes-antigas")).unwrap().next().unwrap().unwrap().path();
        assert_eq!(read(aside.join("vi_body.dll")), "antiga");
        assert_eq!(read(aside.join("bbc_mods.dll")), "antiga");
        assert_eq!(read(aside.join("BBCVIHook.dll")), "antiga");
        assert!(!m.join("bbc_mods.dll").exists() && !m.join("BBCVIHook.dll").exists());
        let hook = m.join("TOJIHook");
        assert!(!old_hook.exists(), "the folder with the earlier name is gone");
        for (file, text) in [
            ("compat/ViceHook.dll", "nova"), ("lib/ajuda.luau", "nova"), ("scripts/dele.luau", "script"),
            ("scripts/.data/dele.json", "dados"), ("plugins/x.dll", "plugin"), ("BBCVIHook.ini", "ini"),
        ] {
            assert_eq!(read(hook.join(file)), text, "{file}");
        }
        assert!(!hook.join("compat/outra.asi").exists());
        for (file, text) in [("compat/ViceHook.dll", "antiga"), ("compat/outra.asi", "antiga"), ("lib/ajuda.luau", "antiga"), ("vise.log", "log")] {
            assert_eq!(read(aside.join("BBCVIHook").join(file)), text, "{file}");
        }
        assert_eq!(read(aside.join("xinput1_4.dll")), "MZ bbc_loader_active");
        assert!(!t.join("xinput1_4.dll").exists());
        // VISE, put in later, has a file of the same name: it stays through update and removal.
        let vise = "MZ vise_core.dll vise_core_bootstrap";
        fs::write(t.join("xinput1_4.dll"), vise).unwrap();
        assert!(hook.join("scripts").is_dir());
        fs::write(m.join("TOJIHook").join("scripts").join("meu.luau"), "x").unwrap();

        fs::write(presets.join("a.json"), "a mudado").unwrap();
        let mut two = package("2", &[
            ("mods/TOJI.dll", "mais nova"),
            ("mods/TOJIHook/scripts/", ""),
            ("mods/TOJIHook/vice/", ""),
            ("mods/lucia_emotes/config.json", "padrao"),
            (PRESET_INSTALLER, "presets 2"),
            ("mods/intimacy/packs/x/1.panim", "1"),
            ("mods/body_studio/presets/a.json", "a"),
            ("mods/body_studio/presets/c.json", "c"),
        ]);
        assert_eq!(state(&t, Some("2")), State::Partial);
        install(&t, &mut two, |_| {}).unwrap();
        assert_eq!(read(m.join("TOJI.dll")), "mais nova");
        assert!(!m.join("intimacy").join("packs").join("y").exists());
        assert_eq!(read(t.join(PRESET_INSTALLER)), "presets 2");
        assert_eq!(read(presets.join("a.json")), "a mudado");

        // A package without animations leaves those that are there, and they are still removed at the end.
        let mut three = package("3", &[
            ("mods/TOJI.dll", "a mais nova"),
            ("mods/TOJIHook/scripts/", ""),
            ("mods/TOJIHook/vice/", ""),
            ("mods/lucia_emotes/config.json", "padrao"),
            (PRESET_INSTALLER, "presets 3"),
            ("mods/body_studio/presets/a.json", "a"),
            ("mods/body_studio/presets/c.json", "c"),
        ]);
        assert!(has_animations(&two) && !has_animations(&three));
        install(&t, &mut three, |_| {}).unwrap();
        assert_eq!(read(m.join("intimacy/packs/x/1.panim")), "1");
        {
            let _open = File::open(m.join("TOJI.dll")).unwrap();
            assert!(uninstall(&t, |_| {}).unwrap_err().contains("em uso"));
        }
        uninstall(&t, |_| {}).unwrap();
        assert_eq!(state(&t, Some("2")), State::Original);
        assert!(!m.join("intimacy").exists());
        assert!(!m.join("TOJIHook").join("vice").exists());
        assert_eq!(read(m.join("TOJIHook").join("scripts").join("meu.luau")), "x");
        assert_eq!(read(t.join("xinput1_4.dll")), vise);
        assert_eq!(read(hook.join("scripts/dele.luau")), "script");
        assert_eq!(read(m.join("lucia_emotes").join("config.json")), "meu ajuste");
        assert!(!t.join(PRESET_INSTALLER).exists());
        assert!(!presets.join("c.json").exists());
        for (file, text) in [("outro_mod.dll", "de outra pessoa"), ("toji.ini", "a = 1")] {
            assert_eq!(read(m.join(file)), text);
        }
        for (file, text) in [("meu.json", "meu"), ("a.json", "a mudado"), ("b.json", "ja existia")] {
            assert_eq!(read(presets.join(file)), text);
        }
        fs::remove_dir_all(&t).unwrap();
    }

    /// The finished installer: TOJI_EXE = its path.
    #[test]
    #[ignore = "needs the finished installer"]
    fn finished_installer_installs_and_uninstalls() {
        let mut zip = ZipArchive::new(File::open(std::env::var_os("TOJI_EXE").expect("TOJI_EXE")).unwrap()).unwrap();
        let version = package_version(&mut zip).unwrap();
        let t = scratch("pronto");
        install(&t, &mut zip, |_| {}).unwrap();
        assert_eq!(state(&t, Some(&version)), State::Installed);
        // Deleted by hand, with the record left behind: they are not there, and installing puts them back.
        fs::remove_file(t.join("mods/TOJIHook.dll")).unwrap();
        assert_eq!(state(&t, Some(&version)), State::Partial);
        fs::remove_file(t.join(DLL)).unwrap();
        fs::remove_dir_all(t.join("mods/TOJIHook")).unwrap();
        assert!(recorded(&t) && !t.join(DLL).is_file());
        assert_eq!(state(&t, Some(&version)), State::Original);
        install(&t, &mut zip, |_| {}).unwrap();
        assert!(recorded(&t) && t.join(DLL).is_file() && t.join("mods/TOJIHook.dll").is_file() && t.join("mods/TOJIHook/compat/ViceHook.dll").is_file());
        assert_eq!(state(&t, Some(&version)), State::Installed);
        let record = read_record(&t).unwrap();
        assert_eq!(record.files.len(), zip.len() - 1);
        for f in &record.files {
            if f.path.ends_with('/') {
                assert!(t.join(&f.path).is_dir(), "{}", f.path);
                continue;
            }
            assert_eq!(hex(&Sha256::digest(fs::read(t.join(&f.path)).unwrap())), f.sha256);
        }
        println!("{} arquivos, versao {version}", record.files.len());
        uninstall(&t, |_| {}).unwrap();
        assert_eq!(fs::read_dir(t.join("mods")).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&t).unwrap().count(), 1, "only the empty mods folder");
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    #[ignore = "needs the real files: BBC_XINPUT and VISE_XINPUT"]
    fn only_the_loader_of_bbc_is_set_aside() {
        let file = |name| PathBuf::from(std::env::var_os(name).expect(name));
        assert!(is_old_loader(&file("BBC_XINPUT")));
        assert!(!is_old_loader(&file("VISE_XINPUT")));
    }

    /// Downloaded before the mods: they stay when the mods come, and a DLL from elsewhere is still kept aside.
    #[test]
    fn animations_from_before_the_mods_stay() {
        let t = scratch("animacoes-antes");
        let pack = "mods/intimacy/packs/a/1.panim";
        put(&t, pack, b"um").unwrap();
        note(&t, vec![Entry { path: pack.into(), sha256: hex(&Sha256::digest("um")) }]).unwrap();
        fs::write(t.join(DLL), "de outro lugar").unwrap();
        install(&t, &mut package("1.0", &[(DLL, "nova")]), |_| {}).unwrap();
        assert_eq!(state(&t, Some("1.0")), State::Installed);
        assert_eq!(crate::animations::state(&t), State::Installed);
        let aside = fs::read_dir(t.join("TOJI-versoes-antigas")).unwrap().next().unwrap().unwrap().path();
        assert_eq!(fs::read_to_string(aside.join("TOJI.dll")).unwrap(), "de outro lugar");
        uninstall(&t, |_| {}).unwrap();
        assert!(!t.join(pack).exists() && !recorded(&t));
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn only_paths_inside_the_mods_folder_are_accepted() {
        let t = Path::new("T");
        for bad in ["mods", "tequila.exe", "/mods/a", "mods/../a", "C:/mods/a", "mods/a:b", "../mods/a"] {
            assert!(target(t, bad).is_none(), "{bad}");
        }
        assert_eq!(target(t, "mods/a/b.txt"), Some(t.join("mods").join("a").join("b.txt")));
    }
}
