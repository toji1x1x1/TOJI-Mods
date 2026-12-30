#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod animations;
mod files;
mod lang;
mod mods;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::files::{ITEMS, Info, Item};
use crate::lang::{Lang, t};

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Folders {
    tequila: Option<PathBuf>,
    game: Option<PathBuf>,
}

#[derive(Default)]
struct App {
    folders: Mutex<Folders>,
    version: Option<String>,
    /// The package brings the animations, so there is nothing to download.
    bundled: bool,
    busy: Mutex<bool>,
}

#[derive(Serialize)]
struct Status {
    language: &'static str,
    version: Option<String>,
    folders: Folders,
    mods: Option<files::State>,
    /// Installed by this program, so it can also remove them.
    recorded: bool,
    animations: Option<files::State>,
    /// The mods are there, so the animations can be added.
    present: bool,
    source: &'static str,
    bundled: bool,
    items: Vec<Info>,
}

fn config_file(handle: &AppHandle) -> Option<PathBuf> {
    Some(handle.path().app_config_dir().ok()?.join("pastas.json"))
}

/// The language picked last time.
fn language_file(handle: &AppHandle) -> Option<PathBuf> {
    Some(handle.path().app_config_dir().ok()?.join("idioma.txt"))
}

/// The folders used last time, else this program's own and the one Tequila's launcher starts.
fn find_folders(handle: &AppHandle) -> Folders {
    let saved: Folders = config_file(handle)
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let own = || std::env::current_exe().ok().and_then(|e| mods::tequila_folder(&e));
    let launcher = || {
        let config = handle.path().config_dir().ok()?.join("app.tequila.launcher").join("launcher-config.json");
        let text = fs::read_to_string(config).ok()?;
        let json: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let dir = json.pointer("/paths/gameDir").or_else(|| json.get("gameDir"))?.as_str()?;
        files::game_folder(Path::new(dir))
    };
    Folders {
        tequila: saved.tequila.and_then(|p| mods::tequila_folder(&p)).or_else(own),
        game: saved.game.and_then(|p| files::game_folder(&p)).or_else(launcher),
    }
}

fn read_status(app: &App) -> Status {
    let folders = app.folders.lock().unwrap().clone();
    Status {
        language: lang::now().code(),
        version: app.version.clone(),
        mods: folders.tequila.as_ref().map(|t| mods::state(t, app.version.as_deref())),
        recorded: folders.tequila.as_ref().is_some_and(|t| mods::recorded(t)),
        animations: folders.tequila.as_ref().map(|t| animations::state(t)),
        present: folders.tequila.as_ref().is_some_and(|t| mods::present(t)),
        source: animations::PAGE,
        bundled: app.bundled,
        items: folders.game.iter().flat_map(|g| ITEMS.map(|i| i.info(g))).collect(),
        folders,
    }
}

#[tauri::command]
async fn status(app: State<'_, App>) -> Result<Status, String> {
    Ok(read_status(&app))
}

#[tauri::command]
async fn set_language(handle: AppHandle, app: State<'_, App>, code: String) -> Result<Status, String> {
    if let Some(picked) = Lang::from_code(&code) {
        lang::set(picked);
        if let Some(file) = language_file(&handle) {
            let _ = file.parent().map(fs::create_dir_all);
            let _ = fs::write(file, picked.code());
        }
    }
    Ok(read_status(&app))
}

#[tauri::command]
async fn pick_folder(
    window: tauri::WebviewWindow,
    handle: AppHandle,
    app: State<'_, App>,
    which: String,
) -> Result<Status, String> {
    let tequila = which == "tequila";
    let mut folders = app.folders.lock().unwrap().clone();
    let title = if tequila { t!("Escolha a pasta do Tequila", "Choose the Tequila folder", "Elige la carpeta de Tequila") } else { t!("Escolha a pasta do jogo", "Choose the game folder", "Elige la carpeta del juego") };
    let mut dialog = rfd::FileDialog::new().set_parent(&window).set_title(title);
    if let Some(p) = if tequila { &folders.tequila } else { &folders.game } {
        dialog = dialog.set_directory(p);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.pick_folder()).await.map_err(|e| e.to_string())?;
    if let Some(p) = picked {
        if tequila {
            folders.tequila = Some(
                mods::tequila_folder(&p)
                    .ok_or(t!("Essa pasta não é a do Tequila. Escolha a que tem o tequila-launcher.exe.", "That is not the Tequila folder. Choose the one with tequila-launcher.exe.", "Esa no es la carpeta de Tequila. Elige la que tiene tequila-launcher.exe."))?,
            );
        } else {
            folders.game = Some(
                files::game_folder(&p)
                    .ok_or(t!("Essa pasta não é a do jogo. Escolha a pasta Game, a que tem data\\ttdb dentro.", "That is not the game folder. Choose the Game folder, the one with data\\ttdb inside.", "Esa no es la carpeta del juego. Elige la carpeta Game, la que tiene data\\ttdb dentro."))?,
            );
        }
        if let Some(file) = config_file(&handle) {
            let _ = file.parent().map(fs::create_dir_all);
            let _ = fs::write(file, serde_json::to_string_pretty(&folders).unwrap_or_default());
        }
        *app.folders.lock().unwrap() = folders;
    }
    Ok(read_status(&app))
}

fn install_all(folders: &Folders, step: &dyn Fn(&str)) -> Result<(), String> {
    let (Some(tequila), Some(game)) = (&folders.tequila, &folders.game) else {
        return Err(t!("Escolha as duas pastas primeiro.", "Choose both folders first.", "Elige primero las dos carpetas."));
    };
    mods::own_package()
        .and_then(|mut zip| mods::install(tequila, &mut zip, step))
        .map_err(|e| format!("Mods: {e}"))?;
    all_items(|i| files::install(i, game, step)).map_err(|e| t!("Os mods foram instalados, mas faltou um arquivo do jogo. {e}", "The mods were installed, but one game file was not. {e}", "Los mods se instalaron, pero faltó un archivo del juego. {e}"))
}

/// The mods, the game's files and the animations. The last need the internet: without it all the rest is there.
fn download_and_install_all(folders: &Folders, step: &dyn Fn(&str)) -> Result<(), String> {
    install_all(folders, step)?;
    let tequila = folders.tequila.as_ref().expect("checked by install_all");
    animations::install(tequila, step).map_err(|e| t!("Tudo foi instalado, menos as animações: {e}", "Everything was installed except the animations: {e}", "Todo se instaló, menos las animaciones: {e}"))
}

fn uninstall_all(folders: &Folders, step: &dyn Fn(&str)) -> Result<(), String> {
    let (Some(tequila), Some(game)) = (&folders.tequila, &folders.game) else {
        return Err(t!("Escolha as duas pastas primeiro.", "Choose both folders first.", "Elige primero las dos carpetas."));
    };
    mods::uninstall(tequila, step).map_err(|e| format!("Mods: {e}"))?;
    all_items(|i| files::restore(i, game, step)).map_err(|e| t!("Os mods foram removidos, mas faltou um arquivo do jogo. {e}", "The mods were removed, but one game file was not restored. {e}", "Los mods se quitaron, pero faltó restaurar un archivo del juego. {e}"))
}

/// One file that fails does not stop the other.
fn all_items(run: impl Fn(Item) -> Result<(), String>) -> Result<(), String> {
    let failed: Vec<String> =
        ITEMS.into_iter().filter_map(|i| run(i).err().map(|e| format!("{}: {e}", i.name()))).collect();
    if failed.is_empty() { Ok(()) } else { Err(failed.join(" ")) }
}

#[tauri::command]
async fn run(handle: AppHandle, app: State<'_, App>, action: String, item: Option<String>) -> Result<Status, String> {
    if game_running() {
        return Err(t!("Feche o jogo antes de continuar.", "Close the game before continuing.", "Cierra el juego antes de continuar."));
    }
    if std::mem::replace(&mut *app.busy.lock().unwrap(), true) {
        return Err(t!("Já há uma operação em andamento.", "Something is already running.", "Ya hay una operación en curso."));
    }
    let folders = app.folders.lock().unwrap().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let step = |m: &str| {
            let _ = handle.emit("step", m);
        };
        if item.as_deref() == Some("animations") {
            let tequila = folders.tequila.as_deref().ok_or(t!("Escolha a pasta do Tequila primeiro.", "Choose the Tequila folder first.", "Elige primero la carpeta de Tequila."))?;
            return match action.as_str() {
                "install" => animations::install(tequila, &step),
                "restore" => animations::remove(tequila, &step),
                _ => Err(t!("Ação desconhecida.", "Unknown action.", "Acción desconocida.")),
            }
            .map_err(|e| t!("Animações: {e}", "Animations: {e}", "Animaciones: {e}"));
        }
        match (action.as_str(), item.as_deref().map(Item::from_id)) {
            ("download", None) => download_and_install_all(&folders, &step),
            ("install", None) => install_all(&folders, &step),
            ("uninstall", None) => uninstall_all(&folders, &step),
            (action @ ("install" | "restore"), Some(Some(item))) => {
                let game = folders.game.as_deref().ok_or(t!("Escolha a pasta do jogo primeiro.", "Choose the game folder first.", "Elige primero la carpeta del juego."))?;
                if action == "install" { files::install(item, game, step) } else { files::restore(item, game, step) }
                    .map_err(|e| format!("{}: {e}", item.name()))
            }
            _ => Err(t!("Ação desconhecida.", "Unknown action.", "Acción desconocida.")),
        }
    })
    .await;
    *app.busy.lock().unwrap() = false;
    result.map_err(|e| e.to_string())??;
    Ok(read_status(&app))
}

/// The page the animations come from, in the player's browser.
#[tauri::command]
fn open_source() {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let _ = std::process::Command::new(Path::new(&windows).join("explorer.exe")).arg(animations::PAGE).spawn();
}

fn game_running() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more && !found {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
            found = matches!(name.as_str(), "tequila.exe" | "tequila-native.exe");
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
        found
    }
}

fn main() {
    let package = mods::own_package().ok();
    let bundled = package.as_ref().is_some_and(mods::has_animations);
    let version = package.and_then(|mut zip| mods::package_version(&mut zip));
    tauri::Builder::default()
        .manage(App { version, bundled, ..App::default() })
        .setup(|app| {
            let saved = language_file(app.handle()).and_then(|p| fs::read_to_string(p).ok());
            lang::set(saved.and_then(|s| Lang::from_code(&s)).unwrap_or_else(Lang::windows));
            let folders = find_folders(app.handle());
            *app.state::<App>().folders.lock().unwrap() = folders;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![status, set_language, pick_folder, run, open_source])
        .run(tauri::generate_context!())
        .expect("não foi possível abrir a janela");
}

#[cfg(test)]
pub(crate) mod tests {
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::path::{Path, PathBuf};

    pub fn sum(p: &Path) -> Vec<u8> {
        let mut h = Sha256::new();
        std::io::copy(&mut fs::File::open(p).unwrap(), &mut h).unwrap();
        h.finalize().to_vec()
    }

    pub fn scratch(name: &str) -> PathBuf {
        let base = std::env::var_os("TOJI_TESTE").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = base.join(format!("toji-instalador-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
