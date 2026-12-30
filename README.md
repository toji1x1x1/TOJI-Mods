<h1 align="center">TOJI Mods&nbsp; | &nbsp;All-In-One Mods</h1>

<p align="center"><img src=".github/images/cover.png" alt="TOJI Mods: Velvet, Body Studio, OBody, Lucia Emotes, Wardrobe, Classic Mode, Fixes and more"></p>

<p align="center">
  <a href="https://github.com/toji1x1x1/TOJI-Mods/releases/latest"><b>Download</b></a> &nbsp;•&nbsp;
  <a href="#installation"><b>Installation</b></a> &nbsp;•&nbsp;
  <a href="#in-game-images"><b>In-game images</b></a> &nbsp;•&nbsp;
  <a href="#included-mods"><b>Included mods</b></a> &nbsp;•&nbsp;
  <a href="#ostimgta-support"><b>OStimGTA</b></a> &nbsp;•&nbsp;
  <a href="https://github.com/toji1x1x1/TOJI-Mods/issues/new"><b>Report a problem</b></a>
</p>

A set of mods for PC, made for **[Tequila](https://github.com/recompdev/tequila)** in **Native Rendering**. It brings NPC interactions, character customization, emotes, extras and fixes together in one in-game menu.

The project carries on the BBC mods with different ideas, integrations and new fixes.

| | |
|---|---|
| **Version** | 1.8.1 |
| **Compatible with** | Tequila 1.0 and 0.8.2, **Native Rendering only** |
| **Menu key** | **F2** (can be changed) |
| **Menu languages** | English, Portuguese and Spanish (some texts are still only in English) |
| **License** | GPL-3.0 |

> [!WARNING]
> **TOJI Mods is only compatible with Tequila's Native Rendering.** It was made for and tested in that mode only. We don't know whether it works with the Classic version, so use it there at your own risk.

> [!CAUTION]
> **TOJI Mods still has bugs.** It is a young project: stable enough to play, but some things may not work as they should. If you find a problem, please [open an issue](https://github.com/toji1x1x1/TOJI-Mods/issues/new) so we can fix it. What was added and fixed is listed in [Releases](https://github.com/toji1x1x1/TOJI-Mods/releases).

> [!IMPORTANT]
> **Adults only (18+).** This is a non-profit fan project. It is not affiliated with or endorsed by the owners of the game. You need your own copy of the game: none of its files are distributed here.

## In-game images

**Velvet:** talking to someone on the street

![Velvet: a small window with the choices Smooth Compliment, Bold Move and Walk Away beside the two characters](.github/images/game-flirt.jpg)

**Body Studio:** inside the safehouse wardrobe

![Body Studio tab in the wardrobe, with presets, character swap, face, hair, makeup, tattoos and body shape](.github/images/game-body-studio.jpg)

**TOJI Menu:** constantly updated with new features in each release

![TOJI menu open beside the character](.github/images/game-extras.jpg)
## Installation

<p align="center"><img src=".github/images/installation.gif" width="760" alt="Six steps: run the installer, choose the Tequila folder, choose the game folder, click Download and install all, click Confirm, start the game and press F2"></p>

1. Close the game and Tequila.
2. Download **`TOJI-Installer`** from the [latest release](https://github.com/toji1x1x1/TOJI-Mods/releases/latest) and run it.
3. Choose your Tequila folder and your game folder.
4. Pick one:
   - **Download and install all:** everything, including Velvet's optional animation packs (needs internet, about 76 MB).
   - **Install all:** everything except the animation packs. You can add them later with the **Download** button next to **Velvet animation packs**.
5. Start the game in Native Rendering. The menu opens by itself once your save has loaded. After that, press **F2** to open it.

> [!TIP]
> **Recommended:** keep both of these extras installed. Both install buttons include them, and each one also has its own button in the installer.
> - **Mandy skin texture:** adjusts the texture of Mandy's body.
> - **Pester and Fappages art:** adds the profile portraits and the icons of the two phone apps.

**About Velvet's animation packs:** adult content, 18+. They come from **[our own Velvet-Animations repository](https://github.com/toji1x1x1/Velvet-Animations)**, which is dedicated only to animations.

- **Your choice:** nothing is downloaded until you click **Download** and then confirm. The installer shows the address, and you can click it to see the repository first.
- **Animations only:** the download has Velvet's scenes, the climax effects and 12 extra poses for Lucia Emotes. There are no programs in it.
- **Checked:** the installer compares the files with a SHA-256 stored inside it. If anything is different, nothing is installed.
- **Easy to remove:** one click removes the packs. Without them, Velvet's own scenes have no animations.

The installer is available in English, Portuguese and Spanish. It keeps your own presets and settings, sets older versions of the same mods aside, and changes two game files after saving a copy of the originals. **Uninstall all** removes the mods and puts the originals back.

**Windows may show "Windows protected your PC" the first time.** This happens because the installer is not digitally signed. Only download it from this page. To check your copy, run this command in PowerShell and compare the result with the SHA-256 in the release notes:

```powershell
Get-FileHash .\TOJI-Installer-*.exe
```

If they match, choose **More info** and then **Run anyway**. The source code of the mods, the installer and TOJIHook is in this repository.

## Included mods

| Module | What it does |
|---|---|
| **TOJI Menu** (`mods-src/ui`, `mods-src/payload/src/menu.rs`) | Opened with **F2** (can be changed), in its own window above the game. One tab per mod, live search, adjustable color, mouse and keyboard navigation. Changes apply live unless an option says it needs a restart, and are saved to `mods\toji.ini`. |
| **Velvet** (`mods-src/mods/intimacy`) | The continuation of **Intimacy (VISF)**: NPC flirting, street and club interactions, phone contacts and the paired-animation framework for `.panim` packs, now in English, Brazilian Portuguese and Spanish. See [Velvet in detail](#velvet-in-detail). |
| **Body Studio** (`mods-src/mods/vi-body`) | Based on **VI CBBE**. Body, face, hair and makeup editing for Lucia, Mandy, Vicki and Jason, with live preview, inside the safehouse wardrobe. Presets are JSON files in `mods\body_studio`, with an auto-load preset per character. **Character Swap** mixes compatible faces, hair and bodies. A saved look is reapplied when the game rebuilds the character after loading, sleeping, showering or changing clothes. |
| **OBody** (`mods-src/mods/vi-body`) | Live preset list for the NPC you are looking at: **O** on the keyboard, **LB + D-Pad Down** on the controller. Can also spread presets at random across female street and club NPCs (optional). |
| **Lucia Emotes** (`mods-src/mods/lucia-emotes`) | Adds an **EMOTES** tab to the loadout wheel (`WEAPONS \| ITEMS \| EMOTES \| CLOTHES`, cycled with `RB` / `Q`) for Lucia and female character swaps; hidden on Jason. **71 native animation clips**, 8 custom radial icons and 5 `FaceEngine` moods. `Y`/`E` next variant, `X`/`R` facial mood, `B`/`V` stop. Walking does not cancel the emote by default. Custom `.panim` poses are read from `mods\lucia_emotes\poses\`. |
| **Undress and Character Swap** (`mods-src/mods/undress-wardrobe`) | Adds a **CLOTHES** tab to the loadout wheel to take off or put back tops, bras, bottoms, underwear, shoes and accessories one by one. Lets Lucia play as Lucia, Mandy or Vicki. Adds a **Mandy and Vicki** tab to the safehouse wardrobe with 33 outfits and individual pieces that mix with the native tabs. |
| **Car Trunk Wardrobe** (`mods-src/mods/car-wardrobe`) | Stand behind your personal vehicle, or the last one you drove, for a native 3D **Wardrobe** prompt. It opens the game's real safehouse wardrobe controller at the car, with the native camera, savegame persistence, Body Studio and the Mandy and Vicki tab. |
| **Classic Mode** (`mods-src/mods/classic-mode`) | Six independent options: **Free combat** (no restricted weapon areas or protected targets), **Steal any car**, **Kill essential characters**, **Kill mission allies**, **Free karma**, and **Reset karma & relationship to positive max**. |
| **Fixes** (`mods-src/payload/src/fixes.rs`, `mods-src/payload/src/truekeys`) | See [Fixes in detail](#fixes-in-detail). |
| **Extras** (`mods-src/payload/src/extras.rs`) | A key that hides the HUD, a mouse wheel zoom for areas where weapons are not allowed, a background blur for close-ups and makeup that stays on. See [Extras in detail](#extras-in-detail). |
| **TOJIHook** (`tojihook`) | Loads ViceHook `.asi` plugins, VISE plugins and Luau scripts from `mods\TOJIHook`. Based on [BBCVIHook](https://github.com/Bd105/BBCVIHook), by fxceless. It only starts when there is something to load, and it steps back when VISE or ViceHook is installed on its own. The two files in its `compat` folder come ready-made from BBCVIHook and make it work with [ViceHook](https://github.com/0x000NULL/vicehook) and VISE mods. **Compatibility with VISE still has to be confirmed.** |

### Velvet in detail

![Velvet: 348 animation clips in 26 optional packs, 4 phone apps, 3 languages, faces, voices, animation framework, clubs, dancing with NPCs and controllers](.github/images/velvet.jpg)

**Velvet is the continuation of VISF** (the Intimacy module of [BBC Mods](https://github.com/Bd105/bbc-mods), by fxceless, Bd105 and contributors), adapted to Tequila's Native Rendering. It keeps VISF's systems and adds its own fixes, a new interface and translations.

**Kept from VISF**

- **Animation framework.** Loads binary `.panim` clips described by a `pack.json`, samples them with cross-fade blending, and writes the pose of two or three characters inside the game's own skeleton update. Your own packs go in `mods\intimacy\packs\`.
- **Placement.** Finds real furniture, walls and parked cars around the player, and checks the surface with the game's physics probes before offering a prompt. Characters of different heights are aligned automatically.
- **Faces and voices.** Expressions go through the game's native `FaceEngine`, so eyelids, brows, lips and wrinkles react together. Vocal intensity has three levels.
- **Phone apps.** Pester, Fappages, Siren and Strangers use the phone's native screens, with contacts that change with the protagonist. The installer adds 50 AI-generated profile portraits and two app icons to unused texture slots.
- **Club shifts.** Lucia can clock in at Jack of Hearts, Delights Cabaret and NINE1NINE: stage and pole dancing, tips, private booth clients, and clocking out.
- **Both protagonists.** Works with Jason and Lucia, and with Mandy and Vicki through Character Swap.
- **Scene camera and movement.** Orbit and first-person cameras, plus optional free movement of the whole scene.
- **Controllers.** Rumble, DualSense haptics over USB and adaptive triggers. Keyboard and controller bindings can be changed one by one and are saved to `intimacy-keys.ini`.

**New or changed in Velvet**

- **Three languages.** Available in **English, Brazilian Portuguese and Spanish**. Some phone conversations are still in English.
- **Flirting (F8 or the native Flirt prompt).** Talk to the NPC you are looking at, with smooth or bold lines, adjustable rejection odds, and an option to talk to any gender.
- **Clubs.** Dance in a nightclub and up to two NPCs join in, at a comfortable distance. Security guards, police and soldiers stay out of it. Shifts have a smoother pole camera and an adjustable client refusal chance.
- **With OStimGTA.** OStimGTA takes over almost all animations, and Velvet rests while its menu or a scene is open. See [OStimGTA support](#ostimgta-support).

### Extras in detail

![Extras: a key that hides the HUD, a blur for close-ups, a mouse wheel zoom for areas where weapons are not allowed, and lasting makeup](.github/images/extras.jpg)

| Option | How it works |
|---|---|
| **Key to Hide the HUD** | Press **F1** (default) or **Alt+2** in the game to hide the map, the money, the button hints and everything else the game draws. Press it again to bring it all back. The buttons keep working and TOJI Mods' messages still show. It can be turned off. |
| **HUD Comes Back After Safe Areas** | If you hid the HUD, it comes back when you leave an area where weapons are not allowed. On by default. |
| **Zoom While the HUD Is Hidden** | Lets the mouse wheel zoom work anywhere on foot while the HUD is hidden. Off by default. |
| **Mouse wheel zoom** | On foot, wherever the game does not let you use weapons, the mouse wheel brings the camera close to your character. It also works anywhere during an emote, a dance or with a client. Where weapons are allowed, or with **Free combat** on, the camera goes back to the game's normal view by itself. Always on. |
| **Blur When the Camera Is Close** | The background gets blurred as you bring the camera closer with the mouse wheel. On by default. |
| **Lucia's makeup stays** | Adapted from Persistent Makeup: refuses the wear caused by water, sweat, time, showers and sleep. Paused during OStimGTA scenes. On by default. |

> [!WARNING]
> **The blur needs Depth of field turned on in Tequila.** Press **F10**, set **Depth of field** to **On** and restart the game. Without it, the option in **Extras** has no effect.

### Fixes in detail

![Fixes: weapon and radio by mouse wheel, pause menu clicks and steadier hair. More fixes are on the way](.github/images/fixes.jpg)

| Option | How it works |
|---|---|
| **Weapon and radio by mouse wheel** | Ported from TrueKeys, for setups where the wheel input does not reach the game. Tequila already does this for most people, so turn it on only if you need it. |
| **Click the pause menu with the mouse** | Ported from TrueKeys: hover an option and click it; right-click goes back. |
| **Steadier hair with DLSS** (experimental) | For hair that flickers or breaks up with DLSS. Needs a restart and may leave trails behind sparks and smoke. FSR has no equivalent. |

If the game's version is not the expected one, the affected part stays off instead of crashing the game.

**More fixes are coming in future versions.** If something bothers you in the game, [open an issue](https://github.com/toji1x1x1/TOJI-Mods/issues/new) and tell us.

## OStimGTA support

![OStimGTA is optional and recommended: animations from other games, more variety, the TOJI look, and it works together with Velvet](.github/images/ostimgta.jpg)

**OStimGTA**, by charleskleinman, is a separate and **optional** mod. It is not part of TOJI Mods and does not come with it.

**Official repository: https://github.com/charleskleinman/OStimGTA**

**For the fullest and most immersive experience, we recommend having it installed.** Its big advantage is variety: its installer can import OStim Standalone animation packs made for other games, so you can choose from many different animations.

What TOJI Mods does when it is installed:
- **While OStimGTA is active, it is responsible for almost all animations.**
- **TOJI Look:** its interface is drawn in the style and colors of the TOJI menu.
- A tab in the TOJI menu offers its general settings, such as keys, sound, camera and lighting.

### Installing OStimGTA for TOJI Mods

Install TOJI Mods first. OStimGTA is not in the TOJI installer. The adjustments listed above are part of TOJI Mods and turn on by themselves when OStimGTA is detected.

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
7. Start the game and press **F2**. If it worked, the **OStimGTA** tab is no longer grey and shows "Detected".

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
- **Anything else:** check `logs\toji.log` in your Tequila folder. It only has warnings and errors, stays on your PC and is restarted every time the game opens, so copy it before launching again.

### Animations for OStimGTA

**OStimGTA's animations are separate.** They don't come with TOJI Mods, and the **Download** button in our installer only gets Velvet's animations. You need to find OStim Standalone animation packs elsewhere on the internet, download them yourself and import them with the OStimGTA installer.

## Found a problem? Open an issue

Reports help us find and fix more problems, so **please [open an issue](https://github.com/toji1x1x1/TOJI-Mods/issues/new)**, even for something small. Suggestions and translation corrections are welcome too.

It helps to include:
- The versions of TOJI Mods and Tequila.
- What you were doing, what happened and what you expected.
- Other mods you have installed, such as OStimGTA, VISE or ViceHook.
- `logs\toji.log` from your Tequila folder, copied before you open the game again. Look through it first and remove anything personal, such as your Windows user name in a path.

## Building

Requirements: Windows, Rust (MSVC) and the Visual Studio C++ build tools.

```powershell
cd mods-src\payload
cargo build --release
```

The result is `mods-src\payload\target\release\TOJI.dll`. To build `TOJIHook.dll`, run `tojihook\build.cmd`.

| Folder | Contents |
|---|---|
| `mods-src\payload` | `TOJI.dll`: brings together the mods, the menu and the fixes |
| `mods-src\src` | Shared code and translations |
| `mods-src\ui` | Menu windows, dialogs and OBody |
| `mods-src\mods` | The code of each mod |
| `tojihook` | `TOJIHook.dll`: loads scripts and plugins |
| `toji-instalador` | The installer, in English, Portuguese and Spanish |

The installer is made by `toji-instalador\montar-publico.ps1`. GitHub builds each release with it: see `.github\workflows\release.yml`.

**About the PowerShell files:** there are only two, `montar-publico.ps1` and `release-notes\write.ps1`. They put the installer together and write the release page on GitHub. They are not part of the installer or the mods, and neither the installer nor the mods run PowerShell.

### What is not included

- OStimGTA. Get it from its official repository.
- Velvet's animation packs and the extra poses of Lucia Emotes. They are in [Velvet-Animations](https://github.com/toji1x1x1/Velvet-Animations), and the installer downloads them if you want them.
- Game files.

## Credits

| Author | Contribution | License |
|---|---|---|
| **fxceless**, **[Bd105](https://github.com/Bd105/bbc-mods)** and contributors | BBC Mods, Intimacy (VISF) and BBCVIHook, which TOJI and Velvet are based on, and the original release of Velvet's animation packs | GPL-3.0 |
| **toji1x1x1** | TOJI Mods and Velvet: continuation, integrations and new fixes | GPL-3.0 |
| **[FiveNine](https://github.com/FiveNine/truekeys)**, with research by **Night6767** | TrueKeys: mouse wheel and mouse support in the pause menu | GPL-3.0-only |
| **[Vausito](https://github.com/Vausito/persistent-makeup)** | Persistent Makeup | MIT |
| **[0x000NULL](https://github.com/0x000NULL/vicehook)** | ViceHook, whose mods TOJIHook can load | MIT |
| **[charleskleinman](https://github.com/charleskleinman/OStimGTA)** | OStimGTA, a separate mod that Velvet works alongside | GPL-3.0 |
| **[recompdev](https://github.com/recompdev/tequila)** | Tequila | See the project |

AI tools were used during development.

## License

TOJI Mods as a whole is licensed under **[GPL-3.0](LICENSE)** only, because of the parts taken from TrueKeys. Anyone who distributes a modified version must keep the license and credits and make the source code available.

The MIT license text of Persistent Makeup is in `mods-src\payload\native\persistent_makeup.LICENSE`.

## Legal notice

> [!CAUTION]
> **This repository may be taken down at any time.**
>
> TOJI Mods does not include or distribute the game's files. **Even so, a mod like this may be considered illegal or against the game's terms**, and the rights holders may have it removed.
>
> - The project's license grants **no rights** over the game or its owners' material.
> - If the rights holders ask for removal, **this repository will be taken down**.
> - You use TOJI Mods **at your own risk**.