# TOJI Mods

A set of mods for PC, made for **[Tequila](https://github.com/recompdev/tequila)** in **Native Rendering**. Everything is in a single DLL, with its own in-game menu.

The project carries on the BBC mods with different ideas, integrations and new fixes.

| | |
|---|---|
| **Version** | 1.6.2 |
| **Compatible with** | Tequila 0.8.2, **Native Rendering only** |
| **Classic version** | Untested: we don't know whether it works |
| **Menu key** | **Home** |
| **Menu languages** | English, Portuguese and Chinese (some texts are still only in English) |
| **License** | GPL-3.0 |

> [!WARNING]
> **TOJI Mods is only compatible with Tequila's Native Rendering.** It was made for and tested in that mode only. We don't know whether it works with the Classic version, so use it there at your own risk.

> [!IMPORTANT]
> **Adults only (18+).** This is a non-profit fan project. It is not affiliated with or endorsed by the owners of the game. You need your own copy of the game: none of its files are distributed here.

> [!NOTE]
> The [Releases](https://github.com/toji1x1x1/TOJI-Mods/releases) contain **`TOJI.dll` only**, built by GitHub from this source. There is no installer to download yet. See [what is not included](#what-is-not-included).

## Installation

1. Close the game and Tequila.
2. Download the latest .zip from [Releases](https://github.com/toji1x1x1/TOJI-Mods/releases) and extract it.
3. Copy its `mods` folder into your Tequila folder, so that you have `<Tequila folder>\mods\TOJI.dll`.
4. Start the game in Native Rendering and press **Home**.

TOJIHook, Velvet's animations and the installer are not part of this download.

## Included mods

### Velvet
The continuation of Intimacy, focused on interactions with NPCs.
- Flirt with whoever is in the middle of the screen (**F8**), using TOJI's own dialogs. The NPC stays calm during the conversation.
- Nearby NPCs can dance along with you, come closer, and then go back to what they were doing.
- While you dance in the street, a client may walk up to you. The chance is adjustable from 10% to 75%.
- Club shifts with pole dancing, clients and a private booth.
- Camera zoom with the mouse wheel while dancing.

### Body Studio and OBody
Body, face, hair and makeup settings for the characters, with presets you can save and switch. OBody opens the preset list in its own window while you look at an NPC (**O** by default).

### Lucia Emotes
Poses and dances you can use at any time.

### Wardrobe
- **Car trunk:** change clothes using your car.
- **Mandy and Vicki:** a tab with their clothes.
- **Undress:** take off individual pieces of clothing.

### Classic Mode
Options such as free combat, free karma and being able to steal any car.

### Fixes
- Switch weapons and radio stations with the mouse wheel (TrueKeys).
- Click the pause menu options with the mouse (TrueKeys).
- Lucia's makeup stays on (Persistent Makeup).
- Steadier hair with DLSS (experimental).

### TOJI menu
Search, adjustable color, one tab per mod, and mouse and keyboard support. The installed version is shown in the footer.

### TOJIHook
Loads scripts and plugins made for ViceHook and VISE. It is based on BBCVIHook, and its code is **not in this repository**.

## OStimGTA support

**OStimGTA**, by charleskleinman, is a separate and **optional** mod. It is not part of TOJI Mods, does not come with it, and is not modified by it.

**Official repository: https://github.com/charleskleinman/OStimGTA**

What TOJI Mods does when it is installed:
- **While OStimGTA is active, it is responsible for almost all animations.**
- **TOJI Look:** its interface is drawn in the style and colors of the TOJI menu.
- **No Constant Washing (Bugfix):** works around an issue in OStimGTA, which washes the characters every second during its scenes, even when they are already clean.
- The makeup fix pauses during a scene and resumes afterwards.
- A tab in the TOJI menu offers its general settings, such as keys, sound, camera and lighting.

### Installing OStimGTA for TOJI Mods

Install TOJI Mods first. The steps below need TOJIHook, which is not in the download yet. Without it, use VISE or ViceHook, as explained at the end of this section.

1. Close the game and Tequila.
2. Download the latest version from the [OStimGTA releases](https://github.com/charleskleinman/OStimGTA/releases) and extract it.
3. Run `OStimGTA_Installer.exe`.
4. **Do not use the suggested target folder.** Choose TOJIHook's plugin folder, inside your Tequila folder:
   ```
   <Tequila folder>\mods\TOJIHook\vice
   ```
5. Keep **Install / update OStimGTA.asi** checked and click **Install / Update**.
6. Check that the result looks like this:
   ```
   mods\
   ├── TOJI.dll
   ├── TOJIHook.dll
   └── TOJIHook\
       └── vice\
           ├── OStimGTA.asi
           ├── OStimGTA.ini
           └── OStimGTA\
   ```
7. Start the game and press **Home**. If it worked, the **OStimGTA** tab is no longer grey and shows "Detected".

**If you already use a separate installation of VISE or ViceHook**, put OStimGTA in that loader's folder instead, following the official repository's instructions. Do not install it in both places.

### Keys with OStimGTA

TOJI Mods comes with an `OStimGTA.ini` that sets the keys below. An existing file is never replaced; in that case, the keys in that file apply.

| Key | Action |
|---|---|
| **F8** | Talk to the NPC (TOJI) |
| **F7** | OStimGTA menu |
| **Backspace** | End the scene |
| **F6** | Free camera |
| **F3** | Show or hide the panels |
| **-** and **=** | Speed |

Changes made in the OStimGTA tab of the TOJI menu take effect the next time the game starts, except for TOJI's own options, which apply immediately.

### Troubleshooting
- **The tab is grey:** `OStimGTA.asi` was not loaded. Check the folder from step 4.
- **The menu opens but there are no animations:** the `OStimGTA\` folder is missing next to the `.asi` file. Run its installer again.
- **Anything else:** check `logs\toji.log` in your Tequila folder. It is restarted every time the game opens, so copy it before launching again.

## Building

Requirements: Windows, Rust (MSVC) and the Visual Studio C++ build tools.

```powershell
cd mods-src\payload
cargo build --release
```

The result is `mods-src\payload\target\release\TOJI.dll`.

| Folder | Contents |
|---|---|
| `mods-src\payload` | `TOJI.dll`: brings together the mods, the menu and the fixes |
| `mods-src\src` | Shared code and translations |
| `mods-src\ui` | Menu windows, dialogs and OBody |
| `mods-src\mods` | The code of each mod |
| `toji-instalador` | The installer, in English, Portuguese and Spanish |

### What is not included

- Executables, prebuilt DLLs and game files.

This means `TOJI.dll` can be built, but Velvet will not have its animations. The installer only builds with `mods-src\tools\pester-ui-patcher\assets\pester_ui_pack.bin`, which is also left out.

## Credits

| Author | Contribution | License |
|---|---|---|
| **fxceless**, **[Bd105](https://github.com/Bd105/bbc-mods)** and contributors | BBC Mods and Intimacy (VISF), which TOJI and Velvet are based on | GPL-3.0 |
| **toji1x1x1** | TOJI Mods and Velvet: continuation, integrations and new fixes | GPL-3.0 |
| **[FiveNine](https://github.com/FiveNine/truekeys)**, with research by **Night6767** | TrueKeys: mouse wheel and mouse support in the pause menu | GPL-3.0-only |
| **[Vausito](https://github.com/Vausito/persistent-makeup)** | Persistent Makeup | MIT |
| **[charleskleinman](https://github.com/charleskleinman/OStimGTA)** | OStimGTA, a separate mod that Velvet works alongside | GPL-3.0 |
| **[recompdev](https://github.com/recompdev/tequila)** | Tequila | See the project |

AI tools were used during development.

## License

TOJI Mods as a whole is licensed under **[GPL-3.0](LICENSE)** only, because of the parts taken from TrueKeys. Anyone who distributes a modified version must keep the license and credits and make the source code available.

The MIT license text of Persistent Makeup is in `mods-src\payload\native\persistent_makeup.LICENSE`. The project's license grants no rights over the game or its owners' material. If the rights holders ask for removal, this repository will be taken down.