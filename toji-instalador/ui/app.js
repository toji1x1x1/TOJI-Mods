"use strict";
const { core, event, window: win } = window.__TAURI__;
const $ = (s, root = document) => root.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];
const TEXTS = {
  pt: {
    html: "pt-BR", window: "TOJI Instalador", language: "Idioma", minimize: "Minimizar", close: "Fechar",
    tequilaFolder: "Pasta do Tequila", version: "Versão do Tequila compatível com estes mods", gameFolder: "Pasta do jogo",
    modsText: "Body Studio, Velvet, Lucia Emotes, guarda-roupa do carro, TOJIHook e instalador de presets.",
    animations: "Pacotes de animação do Velvet", animationsText: "Cenas (18+) e poses extras, do nosso repositório:",
    optional: "Opcional", download: "Baixar", take: "Remover", downloadAll: "Baixar e instalar tudo", itemRemoved: "removido",
    pester: "Arte do Pester e do Fappages", pesterText: "Retratos de perfil e ícones dos dois aplicativos no celular.",
    mandy: "Textura de pele da Mandy", mandyText: "Ajuste na textura do corpo da personagem.",
    states: { original: "Necessário", installed: "Ativado", partial: "Outra versão", unknown: "Versão desconhecida", missing: "Arquivo não encontrado" },
    noFolder: "Escolha a pasta", change: "Trocar pasta", choose: "Escolher pasta", restore: "Restaurar original", install: "Instalar",
    titleDone: "Mods instalados", titleUpdate: "Atualizar os mods", titleInstall: "Instalar os mods",
    again: "Reinstalar", updateAll: "Atualizar tudo", installAll: "Instalar tudo", removeAll: "Desinstalar tudo", confirm: "Confirmar",
    noPackage: "Este instalador está sem o pacote dos mods.", checking: "Conferindo os arquivos",
    itemInstalled: "instalado", itemRestored: "original restaurado", allInstalled: "Tudo instalado. Pode abrir o jogo.",
    sure: "Isto remove os mods e devolve os arquivos originais do jogo. Seus presets e ajustes ficam.",
    removed: "Mods removidos e arquivos originais de volta. Seus presets e ajustes continuam na pasta mods.",
    wait: "Espere terminar antes de fechar.",
    nativeOnly: "Compatível apenas com a versão NATIVE RENDERING do Tequila",
    nativeText: "A versão CLASSIC não foi testada. Não sabemos se os mods funcionam nela.",
    useThat: "Usar essa pasta", elsewhere: "O Tequila abre o jogo de outra pasta", allElsewhere: "Instalado, mas o Tequila abre o jogo de outra pasta. Veja o aviso em amarelo.",
    elsewhereText: "{path}. Instale os mods nela ou, no launcher do Tequila, troque em Configurações → Launcher → Pastas → Núcleo do TEQUILA.",
    askDownload: "Vou baixar 76 MB de {source}. São só animações, com conteúdo adulto (18+). Clique em Confirmar para continuar.",
  },
  en: {
    html: "en", window: "TOJI Installer", language: "Language", minimize: "Minimize", close: "Close",
    tequilaFolder: "Tequila folder", version: "Tequila version these mods work with", gameFolder: "Game folder",
    modsText: "Body Studio, Velvet, Lucia Emotes, car wardrobe, TOJIHook and preset installer.",
    animations: "Velvet animation packs", animationsText: "Scenes (18+) and extra poses, from our repository:",
    optional: "Optional", download: "Download", take: "Remove", downloadAll: "Download and install all", itemRemoved: "removed",
    pester: "Pester and Fappages art", pesterText: "Profile portraits and icons for the two phone apps.",
    mandy: "Mandy skin texture", mandyText: "Adjustment to the character's body texture.",
    states: { original: "Required", installed: "Enabled", partial: "Other version", unknown: "Unknown version", missing: "File not found" },
    noFolder: "Choose the folder", change: "Change folder", choose: "Choose folder", restore: "Restore original", install: "Install",
    titleDone: "Mods installed", titleUpdate: "Update the mods", titleInstall: "Install the mods",
    again: "Reinstall", updateAll: "Update all", installAll: "Install all", removeAll: "Uninstall all", confirm: "Confirm",
    noPackage: "This installer is missing the mods package.", checking: "Checking the files",
    itemInstalled: "installed", itemRestored: "original restored", allInstalled: "All installed. You can start the game.",
    sure: "This removes the mods and brings back the original game files. Your presets and settings stay.",
    removed: "Mods removed and original files restored. Your presets and settings are still in the mods folder.",
    wait: "Wait until it has finished before closing.",
    nativeOnly: "Only the NATIVE RENDERING version of Tequila is supported",
    nativeText: "The CLASSIC version has not been tested. We don't know whether the mods work with it.",
    useThat: "Use that folder", elsewhere: "Tequila starts the game from another folder", allElsewhere: "Installed, but Tequila starts the game from another folder. See the yellow notice.",
    elsewhereText: "{path}. Install the mods there or, in Tequila's launcher, change it in Settings → Launcher → Folders → TEQUILA core.",
    askDownload: "This downloads 76 MB from {source}. Only animations, with adult content (18+). Click Confirm to continue.",
  },
  es: {
    html: "es", window: "TOJI Instalador", language: "Idioma", minimize: "Minimizar", close: "Cerrar",
    tequilaFolder: "Carpeta de Tequila", version: "Versión de Tequila compatible con estos mods", gameFolder: "Carpeta del juego",
    modsText: "Body Studio, Velvet, Lucia Emotes, armario del coche, TOJIHook e instalador de presets.",
    animations: "Paquetes de animación de Velvet", animationsText: "Escenas (18+) y poses extra, de nuestro repositorio:",
    optional: "Opcional", download: "Descargar", take: "Quitar", downloadAll: "Descargar e instalar todo", itemRemoved: "quitado",
    pester: "Arte de Pester y Fappages", pesterText: "Retratos de perfil e iconos de las dos aplicaciones del móvil.",
    mandy: "Textura de piel de Mandy", mandyText: "Ajuste en la textura del cuerpo del personaje.",
    states: { original: "Necesario", installed: "Activado", partial: "Otra versión", unknown: "Versión desconocida", missing: "Archivo no encontrado" },
    noFolder: "Elige la carpeta", change: "Cambiar carpeta", choose: "Elegir carpeta", restore: "Restaurar original", install: "Instalar",
    titleDone: "Mods instalados", titleUpdate: "Actualizar los mods", titleInstall: "Instalar los mods",
    again: "Reinstalar", updateAll: "Actualizar todo", installAll: "Instalar todo", removeAll: "Desinstalar todo", confirm: "Confirmar",
    noPackage: "A este instalador le falta el paquete de los mods.", checking: "Comprobando los archivos",
    itemInstalled: "instalado", itemRestored: "original restaurado", allInstalled: "Todo instalado. Ya puedes abrir el juego.",
    sure: "Esto quita los mods y devuelve los archivos originales del juego. Tus presets y ajustes se quedan.",
    removed: "Mods quitados y archivos originales restaurados. Tus presets y ajustes siguen en la carpeta mods.",
    wait: "Espera a que termine antes de cerrar.",
    nativeOnly: "Compatible solo con la versión NATIVE RENDERING de Tequila",
    nativeText: "La versión CLASSIC no se ha probado. No sabemos si los mods funcionan en ella.",
    useThat: "Usar esa carpeta", elsewhere: "Tequila abre el juego desde otra carpeta", allElsewhere: "Instalado, pero Tequila abre el juego desde otra carpeta. Mira el aviso en amarillo.",
    elsewhereText: "{path}. Instala los mods en ella o cambia la carpeta en el launcher de Tequila: Ajustes → Lanzador → Carpetas → Núcleo de TEQUILA.",
    askDownload: "Se descargarán 76 MB de {source}. Son solo animaciones, con contenido adulto (18+). Haz clic en Confirmar para continuar.",
  },
};
let T = TEXTS.en;
let busy = false;
let source = "";

function speak(code) {
  T = TEXTS[code] ?? TEXTS.en;
  document.documentElement.lang = T.html;
  document.title = T.window;
  for (const el of $$("[data-t]")) el.textContent = T[el.dataset.t];
  $(".tag").title = T.version;
  $("#langs").setAttribute("aria-label", T.language);
  $("#min").setAttribute("aria-label", T.minimize);
  $("#close").setAttribute("aria-label", T.close);
  for (const b of $$("#langs button")) b.setAttribute("aria-pressed", String(b.dataset.lang === code));
}

function say(text, error = false) {
  $("#message").textContent = text;
  $("#message").classList.toggle("error", error);
}

function setBusy(on) {
  busy = on;
  $("#bar").hidden = !on;
  for (const b of $$("main button, #langs button")) b.disabled = on || b.dataset.off === "1";
}

const allow = (button, on) => { button.dataset.off = on ? "0" : "1"; };

function show(status) {
  speak(status.language);
  for (const row of $$("[data-folder]")) {
    const path = status.folders[row.dataset.folder];
    $("output", row).textContent = $("output", row).title = path ?? T.noFolder;
    $("button", row).textContent = path ? T.change : T.choose;
    $("button", row).classList.toggle("main", !path);
  }
  $("#elsewhere").hidden = !status.elsewhere;
  $("#elsewhere h2").textContent = T.elsewhere;
  $("#elsewhere p").textContent = T.elsewhereText.replace("{path}", () => status.elsewhere ?? "");
  for (const row of $$("[data-id]")) {
    const mods = row.dataset.id === "mods";
    const info = mods ? { state: status.mods } : row.dataset.id === "animations" ? null : status.items.find((i) => i.id === row.dataset.id);
    const label = $(".state", row);
    label.textContent = T.states[info?.state] ?? "";
    label.dataset.state = info?.state ?? "";
    if (mods) continue;
    if (row.dataset.id === "animations") {
      const there = status.animations === "installed";
      label.textContent = there ? T.states.installed : status.animations === "partial" ? T.states.partial : T.optional;
      label.dataset.state = there ? "installed" : "optional";
      const button = $("button", row);
      button.textContent = there ? T.take : T.download;
      button.dataset.action = there ? "restore" : "install";
      allow(button, there ? status.recorded : status.folders.tequila);
      // Where the download comes from: written in the row, and on hover.
      source = status.source.replace("https://", "");
      $("#source").textContent = source;
      $("#source").title = button.title = status.source;
      continue;
    }
    row.title = info?.file ?? "";
    const button = $("button", row);
    const restore = info?.state === "installed" || (info?.state === "missing" && info.backup);
    button.textContent = restore ? T.restore : T.install;
    button.dataset.action = restore ? "restore" : "install";
    allow(button, restore ? info.backup : ["original", "partial"].includes(info?.state));
  }
  const ready = status.folders.tequila && status.folders.game;
  const complete = status.mods === "installed" && status.items.every((i) => i.state === "installed");
  const recorded = status.mods === "installed" || status.mods === "partial";
  const removable = status.recorded;
  $("#title").textContent = complete ? T.titleDone : recorded ? T.titleUpdate : T.titleInstall;
  $("#install").textContent = complete ? T.again : recorded ? T.updateAll : T.installAll;
  const fetch = !status.bundled && status.animations !== "installed";
  $("#download").textContent = T.downloadAll;
  $("#download").title = status.source;
  $("#download").hidden = !fetch;
  allow($("#download"), ready && status.version);
  $("#install").classList.toggle("main", !!ready && !complete && !fetch);
  allow($("#install"), ready && status.version);
  $("#remove").textContent = T.removeAll;
  $("#remove").hidden = !removable;
  allow($("#remove"), ready);
  setBusy(false);
  return status;
}

async function call(command, args, done) {
  if (busy) return;
  setBusy(true);
  try {
    const status = show(await core.invoke(command, args));
    if (done === T.allInstalled && status.elsewhere) return say(T.allElsewhere, true);
    say(done ?? (status.version ? "" : T.noPackage), !done && !status.version);
  } catch (e) {
    try { show(await core.invoke("status")); } catch { setBusy(false); }
    say(String(e), true);
  }
}

for (const row of $$("[data-folder]")) {
  $("button", row).onclick = () => { say(""); call("pick_folder", { which: row.dataset.folder }); };
}
$("#elsewhere button").onclick = () => { calm(); call("use_launched"); };
for (const row of $$("[data-id]:not([data-id=mods])")) {
  $("button", row).onclick = (e) => {
    const { action } = e.currentTarget.dataset;
    const name = $("h2", row).textContent;
    const animations = row.dataset.id === "animations";
    const go = () => {
      say(T.checking);
      call("run", { action, item: row.dataset.id }, `${name}: ${action === "install" ? T.itemInstalled : animations ? T.itemRemoved : T.itemRestored}.`);
    };
    if (animations && action === "install") ask(e.currentTarget, askDownload(), go);
    else { calm(); go(); }
  };
}
$("#install").onclick = () => {
  calm();
  say(T.checking);
  call("run", { action: "install", item: null }, T.allInstalled);
};

$("#download").onclick = (e) => ask(e.currentTarget, askDownload(), () => {
  say(T.checking);
  call("run", { action: "download", item: null }, T.allInstalled);
});

$("#source").onclick = (e) => {
  e.preventDefault();
  core.invoke("open_source");
};

// Baixar e desinstalar pedem um segundo clique.
const askDownload = () => T.askDownload.replace("{source}", source);
let sure = null;
function ask(button, text, go) {
  if (sure?.button === button) {
    calm();
    go();
    return;
  }
  calm();
  say(text);
  sure = { button, label: button.textContent, timer: setTimeout(calm, 12000) };
  button.textContent = T.confirm;
}
function calm() {
  if (!sure) return;
  clearTimeout(sure.timer);
  sure.button.textContent = sure.label;
  sure = null;
  if (!busy) say("");
}
$("#remove").onclick = (e) => ask(e.currentTarget, T.sure, () => call("run", { action: "uninstall", item: null }, T.removed));
for (const b of $$("#langs button")) {
  b.onclick = () => {
    if (busy) return;
    if (sure) calm();
    say("");
    call("set_language", { code: b.dataset.lang });
  };
}

event.listen("step", (e) => busy && say(e.payload));
$("#min").onclick = () => win.getCurrentWindow().minimize();
$("#close").onclick = () => (busy ? say(T.wait, true) : win.getCurrentWindow().close());
// Something may have been changed in Tequila's launcher meanwhile.
window.addEventListener("focus", async () => {
  if (busy || sure) return;
  try {
    const status = await core.invoke("status");
    if (!busy && !sure) show(status);
  } catch { /* What is shown stays. */ }
});
call("status");
