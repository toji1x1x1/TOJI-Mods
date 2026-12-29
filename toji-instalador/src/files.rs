//! The two files of the game that the mods change: their state, install and restore. The changes
//! themselves are made by the patchers of the mods' source.

use std::fs::{self, OpenOptions};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::lang::t;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Pester,
    Mandy,
}

pub const ITEMS: [Item; 2] = [Item::Pester, Item::Mandy];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The game's own file.
    Original,
    Installed,
    /// Another version of the same change, or part of it.
    Partial,
    /// Not a version this program knows: never written to.
    Unknown,
    Missing,
}

#[derive(Serialize, Debug)]
pub struct Info {
    pub id: &'static str,
    pub state: State,
    pub file: String,
    /// The copy of the original is next to the file.
    pub backup: bool,
}

impl Item {
    pub fn id(self) -> &'static str {
        match self {
            Item::Pester => "pester",
            Item::Mandy => "mandy",
        }
    }

    pub fn name(self) -> String {
        match self {
            Item::Pester => t!("Arte do Pester e do Fappages", "Pester and Fappages art", "Arte de Pester y Fappages"),
            Item::Mandy => t!("Textura de pele da Mandy", "Mandy skin texture", "Textura de piel de Mandy"),
        }
    }

    pub fn from_id(id: &str) -> Option<Item> {
        ITEMS.into_iter().find(|i| i.id() == id)
    }

    pub fn file(self, game: &Path) -> PathBuf {
        let ttdb = game.join("data").join("ttdb");
        match self {
            Item::Pester => ttdb.join("ui").join("ttdb_ui.ttpf"),
            Item::Mandy => ttdb.join("peds").join("ttdb_peds_1_3.ttpf"),
        }
    }

    fn state_of(self, file: &Path) -> State {
        if !file.is_file() {
            return State::Missing;
        }
        match self {
            Item::Pester => {
                use pester_ui_patcher::{PatchState, STOCK_52_SHA256, inspect};
                let i = inspect(file);
                match i.state {
                    PatchState::Patched => State::Installed,
                    PatchState::Stock if i.chunks_sha256.as_deref() == Some(STOCK_52_SHA256) => State::Original,
                    PatchState::Stock => State::Partial,
                    PatchState::NotFound => State::Missing,
                    PatchState::Unknown => State::Unknown,
                }
            }
            Item::Mandy => {
                use mandy_areola_patcher::{PatchState, inspect};
                match inspect(file).state {
                    PatchState::Patched => State::Installed,
                    PatchState::Stock => State::Original,
                    PatchState::NotFound => State::Missing,
                    PatchState::Unknown => State::Unknown,
                }
            }
        }
    }

    pub fn info(self, game: &Path) -> Info {
        let file = self.file(game);
        Info {
            id: self.id(),
            state: self.state_of(&file),
            backup: backup_of(&file).is_file(),
            file: file.display().to_string(),
        }
    }
}

pub fn backup_of(file: &Path) -> PathBuf {
    with_suffix(file, ".bbc-orig")
}

fn with_suffix(file: &Path, suffix: &str) -> PathBuf {
    let mut s = file.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// The game's folder for whatever folder inside it (or right above it) was picked.
pub fn game_folder(picked: &Path) -> Option<PathBuf> {
    let is_game = |p: &Path| p.join("data").join("ttdb").is_dir();
    if let Some(p) = picked.ancestors().find(|p| is_game(p)) {
        return Some(p.to_path_buf());
    }
    let inner = picked.join("Game");
    is_game(&inner).then_some(inner)
}

/// Whoever has the file open would keep the old one, or break.
pub fn refuse_if_open(file: &Path) -> Result<(), String> {
    match OpenOptions::new().read(true).write(true).share_mode(0).open(file) {
        Ok(_) => Ok(()),
        // Sharing violation; a section of the file is mapped.
        Err(e) if matches!(e.raw_os_error(), Some(32 | 1224)) => {
            Err(t!("o arquivo está em uso. Feche o jogo e tente de novo.", "the file is in use. Close the game and try again.", "el archivo está en uso. Cierra el juego e inténtalo de nuevo."))
        }
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            Err(t!("o Windows não deixou alterar o arquivo. Veja se ele está como somente leitura.", "Windows did not allow the file to be changed. Check whether it is read-only.", "Windows no permitió modificar el archivo. Comprueba si es de solo lectura."))
        }
        Err(e) => Err(t!("não consegui abrir o arquivo ({e}).", "the file could not be opened ({e}).", "no se pudo abrir el archivo ({e}).")),
    }
}

pub fn free_space(folder: &Path) -> Option<u64> {
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

pub fn install(item: Item, game: &Path, step: impl Fn(&str)) -> Result<(), String> {
    let file = item.file(game);
    let state = item.state_of(&file);
    match state {
        State::Installed => return Ok(()),
        State::Missing => return Err(t!("o arquivo não existe na pasta do jogo.", "the file does not exist in the game folder.", "el archivo no existe en la carpeta del juego.")),
        State::Unknown => {
            return Err(t!("o arquivo é de uma versão do jogo que este instalador não conhece. Nada foi alterado nele.", "the file is from a game version this installer does not know. Nothing in it was changed.", "el archivo es de una versión del juego que este instalador no conoce. No se modificó nada en él."));
        }
        State::Original | State::Partial => {}
    }
    refuse_if_open(&file)?;

    let backup = backup_of(&file);
    if state == State::Partial && item.state_of(&backup) != State::Original {
        return Err(t!("o arquivo já foi alterado e não há cópia do original. Verifique os arquivos do jogo e tente de novo.", "the file has already been changed and there is no copy of the original. Verify the game files and try again.", "el archivo ya fue modificado y no hay copia del original. Verifica los archivos del juego e inténtalo de nuevo."));
    }
    let size = fs::metadata(&file).map_err(|e| e.to_string())?.len();
    // The new file, and the copy of the original.
    let needed = size * 2 + 64 * 1024 * 1024;
    if let Some(free) = file.parent().and_then(free_space)
        && free < needed
    {
        return Err(t!("falta espaço no disco do jogo: são precisos {:.1} GB livres.", "not enough space on the game drive: {:.1} GB free are needed.", "falta espacio en el disco del juego: se necesitan {:.1} GB libres.", needed as f64 / 1e9));
    }
    // A game update replaces the file; the copy next to it is then of the older version.
    if state == State::Original && backup.is_file() && !same_content(&file, &backup)? {
        fs::rename(&backup, free_name(&with_suffix(&backup, "-antigo")))
            .map_err(|e| t!("não consegui separar a cópia antiga do original ({e}).", "the old copy of the original could not be set aside ({e}).", "no se pudo apartar la copia antigua del original ({e})."))?;
    }

    let tell = |m: &str| step(&format!("{}: {}", item.name(), stage(m)));
    match item {
        Item::Pester => pester_ui_patcher::apply_patch_in_place(&file, tell).map(|_| ()),
        Item::Mandy => mandy_areola_patcher::apply_patch_in_place(&file, tell).map(|_| ()),
    }
    .map_err(|e| t!("a gravação falhou ({e}).", "writing the file failed ({e}).", "la escritura falló ({e})."))?;
    if item.state_of(&file) != State::Installed || !backup.is_file() {
        return Err(t!("a conferência final falhou. Use Restaurar original.", "the final check failed. Use Restore original.", "la comprobación final falló. Usa Restaurar original."));
    }
    Ok(())
}

pub fn restore(item: Item, game: &Path, step: impl Fn(&str)) -> Result<(), String> {
    let file = item.file(game);
    let state = item.state_of(&file);
    match state {
        State::Original => return Ok(()),
        State::Unknown => {
            return Err(t!("o arquivo é de uma versão do jogo que este instalador não conhece. Nada foi alterado nele.", "the file is from a game version this installer does not know. Nothing in it was changed.", "el archivo es de una versión del juego que este instalador no conoce. No se modificó nada en él."));
        }
        _ => {}
    }
    let backup = backup_of(&file);
    if !backup.is_file() {
        return Err(t!("não há cópia do original ao lado do arquivo. Verifique os arquivos do jogo para baixá-lo de novo.", "there is no copy of the original next to the file. Verify the game files to download it again.", "no hay copia del original junto al archivo. Verifica los archivos del juego para descargarlo de nuevo."));
    }
    if item.state_of(&backup) != State::Original {
        return Err(t!("a cópia guardada não é o arquivo original do jogo. Nada foi alterado.", "the saved copy is not the original game file. Nothing was changed.", "la copia guardada no es el archivo original del juego. No se modificó nada."));
    }
    step(&t!("{}: colocando o original no lugar", "{}: putting the original back", "{}: poniendo el original en su lugar", item.name()));
    // The changed file only goes away once the original is in its place.
    let aside = free_name(&with_suffix(&file, ".toji-troca"));
    let moved = file.is_file();
    if moved {
        refuse_if_open(&file)?;
        fs::rename(&file, &aside).map_err(|e| t!("não consegui trocar o arquivo ({e}).", "the file could not be replaced ({e}).", "no se pudo reemplazar el archivo ({e})."))?;
    }
    if let Err(e) = fs::rename(&backup, &file) {
        if moved {
            let _ = fs::rename(&aside, &file);
        }
        return Err(t!("não consegui trocar o arquivo ({e}).", "the file could not be replaced ({e}).", "no se pudo reemplazar el archivo ({e})."));
    }
    if moved {
        let _ = fs::remove_file(&aside);
    }
    Ok(())
}

fn free_name(wanted: &Path) -> PathBuf {
    (1..)
        .map(|n| if n == 1 { wanted.to_path_buf() } else { with_suffix(wanted, &format!("-{n}")) })
        .find(|p| !p.exists())
        .unwrap()
}

fn same_content(a: &Path, b: &Path) -> Result<bool, String> {
    use std::io::Read;
    let text = |e: std::io::Error| e.to_string();
    let (mut fa, mut fb) = (fs::File::open(a).map_err(text)?, fs::File::open(b).map_err(text)?);
    if fa.metadata().map_err(text)?.len() != fb.metadata().map_err(text)?.len() {
        return Ok(false);
    }
    let (mut ba, mut bb) = (vec![0u8; 4 << 20], vec![0u8; 4 << 20]);
    loop {
        let n = fa.read(&mut ba).map_err(text)?;
        if n == 0 {
            return Ok(true);
        }
        fb.read_exact(&mut bb[..n]).map_err(text)?;
        if ba[..n] != bb[..n] {
            return Ok(false);
        }
    }
}

/// The patchers report in English.
fn stage(message: &str) -> String {
    let m = message.to_ascii_lowercase();
    if m.contains("backup") || m.contains("backing") {
        t!("guardando o original", "saving the original", "guardando el original")
    } else if m.contains("verif") {
        t!("conferindo", "checking", "comprobando")
    } else if m.starts_with("install") || m.contains("complete") {
        t!("colocando no lugar", "putting it in place", "poniéndolo en su lugar")
    } else {
        t!("gravando", "writing", "escribiendo")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{scratch, sum};

    #[test]
    fn any_folder_of_the_game_leads_to_the_game() {
        let root = scratch("pasta");
        let game = root.join("Jogo").join("Game");
        let ui = game.join("data").join("ttdb").join("ui");
        fs::create_dir_all(&ui).unwrap();
        for picked in [game.clone(), game.join("data"), ui, root.join("Jogo")] {
            assert_eq!(game_folder(&picked), Some(game.clone()), "{}", picked.display());
        }
        assert_eq!(game_folder(&root), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unknown_or_open_files_are_left_alone() {
        let game = scratch("recusa");
        for item in ITEMS {
            let file = item.file(&game);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            assert_eq!(item.info(&game).state, State::Missing);
            fs::write(&file, b"outra coisa").unwrap();
            assert_eq!(item.info(&game).state, State::Unknown);
            assert!(install(item, &game, |_| {}).is_err());
            fs::write(backup_of(&file), b"nem isto").unwrap();
            assert!(restore(item, &game, |_| {}).is_err());
            assert_eq!(fs::read(&file).unwrap(), b"outra coisa");
            let _open = fs::File::open(&file).unwrap();
            assert!(refuse_if_open(&file).unwrap_err().contains("em uso"));
        }
        fs::remove_dir_all(&game).unwrap();
    }

    /// With copies of the real files: TOJI_JOGO = the game's folder, TOJI_TESTE = where to copy to.
    fn real_round_trip(item: Item) {
        let real = PathBuf::from(std::env::var_os("TOJI_JOGO").expect("TOJI_JOGO"));
        let game = scratch(item.id());
        let (source, file) = (item.file(&real), item.file(&game));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        assert_eq!(item.info(&real).state, State::Installed);
        let original = backup_of(&source);
        fs::copy(&original, &file).unwrap();
        let sum_original = sum(&original);

        assert_eq!(item.info(&game).state, State::Original);
        install(item, &game, |m| println!("{m}")).unwrap();
        assert_eq!(item.info(&game).state, State::Installed);
        assert_eq!(sum(&backup_of(&file)), sum_original);
        println!("igual ao instalado hoje: {}", sum(&file) == sum(&source));

        {
            let _open = fs::File::open(&file).unwrap();
            assert!(restore(item, &game, |_| {}).unwrap_err().contains("em uso"));
        }
        restore(item, &game, |_| {}).unwrap();
        assert_eq!(item.info(&game).state, State::Original);
        assert_eq!(sum(&file), sum_original);
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "nothing left behind");
        fs::remove_dir_all(&game).unwrap();
    }

    #[test]
    #[ignore = "needs the game's files"]
    fn real_pester() {
        real_round_trip(Item::Pester);
    }

    #[test]
    #[ignore = "needs the game's files"]
    fn real_mandy() {
        real_round_trip(Item::Mandy);
    }
}
