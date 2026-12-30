//! The windows without the game. `amostra fotos <folder>` draws them into files;
//! `amostra janela <folder>` shows them over a window that stands for the game and takes a picture of the screen.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use toji_ui::*;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

fn item(key: &str, label: &str, help: &str, kind: Kind) -> Item {
    Item { key: key.into(), label: label.into(), help: help.into(), note: None, kind }
}

fn values(all: &[&str]) -> Vec<String> {
    all.iter().map(|s| s.to_string()).collect()
}

fn percent(index: usize) -> Kind {
    Kind::Slider { index, steps: 40, value: format!("{}%", index * 5), max: "200%".into() }
}

fn fresh() -> Vec<Group> {
    let mut all = vec![
        Group {
            name: "Intimacy".into(),
            items: vec![
                item("a", "Sistema de intimidade", "Ativa o sistema de animações em dupla (F7 após a pia de Mandy, F8 para repetir, [ ] etapas, F6 câmera, F10 sair).", Kind::Switch(true)),
                item("b", "Movimento livre da cena", "Permite mover a cena inteira através de paredes, móveis e pisos. Use redefinir posição para voltar. Desligado por padrão.", Kind::Switch(false)),
                item("c", "Intensidade da física", "Intensidade da física 3D em tempo real (0% = desligado, 100% = padrão, 200% = máximo).", percent(10)),
                item("d", "Vibração do controle", "Intensidade da vibração durante impactos e mudanças de etapa em DualSense, Xbox e Bluetooth.", Kind::Choice { values: values(&["Desligada", "Baixa", "Média", "Alta"]), index: 1 }),
                item("e", "Chance de rejeição da paquera", "Ajusta a frequência de rejeição nos clubes e ruas.", Kind::Choice { values: values(&["Fácil (20% clube / 25% rua)", "Normal (40% clube / 50% rua)", "Difícil (60% clube / 70% rua)", "Realista"]), index: 1 }),
                item("f", "Física dos glúteos", "Intensidade da física 3D em tempo real.", percent(30)),
            ],
            locked: false,
            addon: None,
        },
        Group { name: "Guarda-roupa do Porta-malas".into(), items: vec![item("g", "Guarda-roupa do Porta-malas", "Mostra uma interação 3D no porta-malas.", Kind::Switch(true))], locked: false, addon: None },
    ];
    let info = |key: &str, label: &str, value: &str, good| item(key, label, "Compatível com TOJIHook.", Kind::Info { value: value.into(), tone: if good { toji_ui::Tone::Good } else { toji_ui::Tone::Wait } });
    for (name, count) in [("Body Studio", 11), ("Lucia Emotes", 6), ("OBody", 7), ("Idioma", 1)] {
        let items = (0..count).map(|i| item(&format!("{name}{i}"), &format!("Ajuste {}", i + 1), "Uma linha de ajuda.", Kind::Switch(i % 2 == 0))).collect();
        all.push(Group { name: name.into(), items, locked: false, addon: None });
    }
    let hair = item("dlss", "Cabelo mais estável com DLSS (experimental)", "Para cabelo que pisca ou falha com DLSS. Precisa reiniciar o jogo e pode deixar rastros em faíscas e fumaça. O FSR não tem esse ajuste: nele, o que mais ajuda é um modo de qualidade maior.", Kind::Switch(true));
    all.push(Group {
        name: "Correções".into(),
        items: vec![
            item("mouse", "Usar o mouse para clicar nas opções do menu de pausa (TrueKeys)", "No menu do jogo (Esc), passe o mouse por cima de uma opção e clique nela. O botão direito volta.", Kind::Switch(true)),
            item("radio", "Rádio pela roda do mouse (TrueKeys)", "O Tequila já tem isso por padrão. Ligue isto só se não funcionar para você.", Kind::Switch(false)),
            item("arma", "Arma pela roda do mouse (TrueKeys)", "A pé, a roda do mouse troca a arma. O Tequila já tem isso por padrão. Ligue isto só se não funcionar para você.", Kind::Switch(true)),
            Item { note: Some(Note { text: "Reinicie o jogo".into(), tone: Tone::Wait }), ..hair.clone() },
            Item { key: "dlss2".into(), note: Some(Note { text: "Ativo".into(), tone: Tone::Good }), ..hair.clone() },
            Item { key: "dlss3".into(), kind: Kind::Switch(false), note: Some(Note { text: "Desativado".into(), tone: Tone::Off }), ..hair },
        ],
        locked: false,
        addon: None,
    });
    all.push(Group {
        name: "Mod Configs".into(),
        items: vec![item("hue", "Cor do menu", "Vale para o menu, a paquera, o OBody e o painel de Intimacy.", Kind::Color { index: 66, steps: 71 }), item("up", "Procurar atualizações", "Olha a página oficial do TOJI Mods no GitHub. Nada é baixado nem instalado sozinho.", Kind::Button("Verificar agora".into()))],
        locked: false,
        addon: None,
    });
    all.push(Group { name: "Compatibilidades".into(), items: vec![info("x", "ViceHook", "Detectado", true), info("y", "VISE", "Não instalado", false)], locked: false, addon: None });
    all.push(Group { name: "Credits".into(), items: vec![info("t", "Toji", "TOJI and Velvet", true)], locked: false, addon: None });
    let here = std::env::var_os("COM_OSTIM").is_some();
    let why = if here { "Mod opcional (add-on), instalado por fora da TOJI." } else { "Mod opcional (add-on), instalado por fora da TOJI. Instale o OStimGTA se quiser desfrutar de uma experiência mais imersiva." };
    all.push(Group {
        name: "OStimGTA".into(),
        items: if here { vec![item("o", "Tecla do menu do OStimGTA", "Abre o menu do OStimGTA.", Kind::Choice { values: values(&[";", "F8"]), index: 1 })] } else { vec![] },
        locked: !here,
        addon: Some(why.into()),
    });
    all
}

static GROUPS: Mutex<Vec<Group>> = Mutex::new(Vec::new());

fn source() -> MenuSource {
    *GROUPS.lock().unwrap() = fresh();
    MenuSource {
        groups: || GROUPS.lock().unwrap().clone(),
        value: |_, index| Some(format!("{}%", index * 5)),
        set: |key, to| {
            println!("set {key} = {to}");
            for i in GROUPS.lock().unwrap().iter_mut().flat_map(|g| &mut g.items).filter(|i| i.key == key) {
                match &mut i.kind {
                    Kind::Switch(on) => *on = to != 0,
                    Kind::Slider { index, value, .. } => (*index, *value) = (to, format!("{}%", to * 5)),
                    Kind::Choice { index, .. } => *index = to,
                    Kind::Info { .. } | Kind::Button(_) => {}
                    Kind::Color { index, .. } => {
                        *index = to;
                        set_hue(to as u32 * 5);
                    }
                }
            }
        },
        language: || Language::Portuguese,
        set_language: |l| println!("language {l:?}"),
        is_introduced: || true,
        introduced: |key| println!("key {}", MENU_KEYS[key].0),
        load_place: || None,
        save_place: |p| println!("place {p:?}"),
        load_tab: || None,
        save_tab: |name| println!("tab {name}"),
        in_menus: || false,
    }
}

fn dialog() -> Dialog {
    let b = |title: &str, detail: &str| Button { title: title.into(), detail: detail.into() };
    Dialog {
        heading: "Paquera em Vice City".into(),
        text: "Você troca olhares com ele na rua. Vá em frente:".into(),
        buttons: vec![
            b("Elogio discreto", "Paquerar um pouco e convidá-lo"),
            b("Abordagem ousada", "Convidá-lo direto para sua casa"),
            b("Ir embora", ""),
        ],
        answer: |i| println!("answer {i}"),
        hearts: false, free: false, wait_ms: 30_000,
    }
}

fn offer() -> Dialog {
    let b = |title: &str, detail: &str| Button { title: title.into(), detail: detail.into() };
    Dialog {
        heading: "Jack of Hearts".into(),
        text: "Ela se aproxima de você sorrindo. Como vai responder?".into(),
        buttons: vec![b("Abordagem discreta", "Oferecer uma bebida"), b("Ser ousado", "Convidá-la para sua casa"), b("Ir embora", "")],
        hearts: true, free: false,
        ..dialog()
    }
}

fn list() -> List {
    let mut rows = vec![
        Row { id: 1, label: "Salvar nova predefinição".into(), tag: String::new(), look: Tag::Plain, action: true },
        Row { id: 2, label: "Predefinição aleatória".into(), tag: String::new(), look: Tag::Plain, action: true },
    ];
    for (i, name) in ["Curvilínea volumosa", "CBBE silhueta curvilínea", "Eu", "Fisiculturista feminina", "Atlética com curvas suaves e um nome bem comprido", "Esbelta", "Padrão do jogo", "Praia", "Noite", "Treino", "Clássica", "Suave"].iter().enumerate() {
        let (tag, look) = match i {
            2 => ("Ativo", Tag::Active),
            4 => ("Salvo", Tag::Saved),
            _ => ("", Tag::Plain),
        };
        rows.push(Row { id: 10 + i, label: name.to_string(), tag: tag.into(), look, action: false });
    }
    List { heading: "OBody".into(), title: "Lucia".into(), note: "Você · corpo atual: Eu".into(), rows, photo: None }
}

fn toast() -> Toast {
    Toast { title: "Paquera em Vice City".into(), text: "Ele é todo seu. Leve-o até o carro e volte para casa.".into(), lasts: std::time::Duration::from_secs(5), hearts: true }
}

fn hud() -> Hud {
    let k = |key: &str, what: &str, value: &str| HudKey { key: key.into(), what: what.into(), value: value.into() };
    Hud {
        heading: "Intimacy".into(),
        title: "Etapa 2 de 5".into(),
        note: "Pacote 3 de 9".into(),
        keys: vec![
            k("[   ]", "Etapa anterior / próxima", "2/5"),
            k("\\   INS", "Pacote anterior / próximo", "3/9"),
            k("-   =", "Velocidade", "1,0x"),
            k("F6", "Câmera", "Livre"),
            k("F8", "Esconder este painel", ""),
            k("F10", "Encerrar", ""),
        ],
    }
}

/// As an add-on draws its settings, its bar of keys and a sign over somebody.
fn guest() -> Vec<Mark> {
    let mut all = Vec::new();
    let mut boxed = |x: f32, y: f32, w: f32, h: f32, color: u32| all.push(Mark::Box { at: [x, y, w, h], color });
    let frame = |boxed: &mut dyn FnMut(f32, f32, f32, f32, u32), x: f32, y: f32, w: f32, h: f32| {
        boxed(x, y, w, h, 0x0D1117D8);
        for (x, y, w, h) in [(x, y, w, 0.002), (x, y + h - 0.002, w, 0.002), (x, y, 0.0012, h), (x + w - 0.0012, y, 0.0012, h)] {
            boxed(x, y, w, h, 0x30363DD8);
        }
    };
    let (x, y, w, h) = (0.018, 0.045, 0.34, 0.41);
    frame(&mut boxed, x, y, w, h);
    boxed(x, y, w, 0.056, 0x161B22EE);
    boxed(x, y, w, 0.0034, 0xEC4899FF);
    boxed(x, y + 0.0546, w, 0.0014, 0x374151AA);
    for (i, color) in [0x14B8A655, 0x1F293788, 0x1F293788].into_iter().enumerate() {
        boxed(x + 0.008 + i as f32 * 0.108, y + 0.062, 0.106, 0.028, color);
    }
    boxed(x + 0.009, y + 0.0875, 0.106, 0.0025, 0x14B8A6FF);
    let row = |i: usize| y + 0.10 + i as f32 * 0.036;
    boxed(x + 0.006, row(1) + 0.0015, w - 0.016, 0.033, 0x14B8A638);
    boxed(x + 0.006, row(1) + 0.0015, 0.0032, 0.033, 0x14B8A6FF);
    boxed(x + w - 0.006, row(0), 0.0035, 0.25, 0x1F293799);
    boxed(x + w - 0.006, row(0), 0.0035, 0.08, 0xEC4899FF);
    boxed(x + 0.014, row(5) + 0.012, 0.15, 0.0075, 0x1F2937E0);
    boxed(x + 0.014, row(5) + 0.012, 0.09, 0.0075, 0x3B82F6FF);
    boxed(x + 0.2, row(5) + 0.008, 0.05, 0.017, 0x22C55E38);
    boxed(x, y + h - 0.03, w, 0.03, 0x11161DE8);
    frame(&mut boxed, 0.2, 0.963, 0.6, 0.026);
    frame(&mut boxed, 0.6, 0.3, 0.1, 0.028);
    boxed(0.6, 0.3, 0.0032, 0.028, 0xFF4F8BFF);
    boxed(0.6, 0.3256, 0.1, 0.0024, 0xFF4F8BFF);
    let mut text = |text: &str, x: f32, y: f32, size: f32, color: u32, align: i32| all.push(Mark::Text { text: text.into(), at: [x, y], size, color, align });
    text("Configurações", x + 0.012, y + 0.010, 0.0185, 0xF3F4F6FF, 0);
    text("Câmera e tela · 24 opções", x + 0.012, y + 0.033, 0.0128, 0x9CA3AFFF, 0);
    for (i, name) in ["Câmera", "Tela", "Luz"].into_iter().enumerate() {
        text(name, x + 0.061 + i as f32 * 0.108, y + 0.067, 0.0128, if i == 0 { 0xF3F4F6FF } else { 0x9CA3AFFF }, 1);
    }
    let rows = [("Câmera cinematográfica ao iniciar", "Desligado", 0x6B7280FF), ("FreeCam auto ao iniciar", "Ligado", 0x22C55EFF), ("Velocidade da câmera", "3,0 m/s", 0xEC4899FF), ("Campo de visão", "55°", 0xEC4899FF), ("Mostrar dicas de teclas", "Ligado", 0x22C55EFF)];
    for (i, (name, value, color)) in rows.into_iter().enumerate() {
        text(name, x + 0.014, row(i) + 0.010, 0.014, if i == 1 { 0xF3F4F6FF } else { 0x9CA3AFFF }, 0);
        text(value, x + w - 0.014, row(i) + 0.011, 0.0122, color, 2);
    }
    text("60%", x + 0.225, row(5) + 0.009, 0.011, 0x22C55EFF, 1);
    text("[↑↓] Escolher   [←→] Mudar   [Backspace] Voltar", x + 0.010, y + h - 0.023, 0.0115, 0x6B7280FF, 0);
    text("[F8] Menu  [C] Câmera  [F6] FreeCam  [-][=] Velocidade  [F7] HUD  [H] Esconder UI  [Backspace] Encerrar", 0.5, 0.9682, 0.0114, 0x9CA3AFFF, 1);
    text("Lucia", 0.6515, 0.3055, 0.0132, 0xF3F4F6FF, 1);
    text("▼", 0.6508, 0.3277, 0.0155, 0x000000CC, 1);
    text("▼", 0.65, 0.3265, 0.0155, 0xFF4F8BFF, 1);
    all
}

/// Points as those of a photo: a face, sort of.
fn with_photo(mut l: List) -> List {
    let mut points = Vec::new();
    for y in 0..128i32 {
        for x in 0..128i32 {
            let inside = (x - 64).pow(2) + (y - 58).pow(2) < 40 * 40;
            points.extend(if inside { [120, 160, 220, 255] } else { [150, 90, 60, 255] });
        }
    }
    l.photo = Some(std::sync::Arc::new(points));
    l
}

fn main() {
    tracing_subscriber::fmt().with_ansi(false).init();
    let args: Vec<String> = std::env::args().collect();
    let folder = PathBuf::from(args.get(2).map_or(".", String::as_str));
    match args.get(1).map(String::as_str) {
        Some("fotos") => {
            let menu = source();
            let all = [
                ("menu", Sample::Menu(menu, vec![])),
                ("inicio-idioma", Sample::Intro(menu, true, vec![], 900)),
                ("inicio-idioma-2", Sample::Intro(menu, true, vec![], 2380)),
                ("inicio-idioma-3", Sample::Intro(menu, true, vec![], 3600)),
                ("inicio-idioma-4", Sample::Intro(menu, true, vec![], 6200)),
                ("inicio-tecla", Sample::Intro(menu, true, vec![0x0D], 900)),
                ("inicio-lista", Sample::Intro(menu, true, vec![0x0D, 490 << 16 | 300, 490 << 16 | 300, 490 << 16 | 400], 900)),
                ("inicio-botao", Sample::Intro(menu, true, vec![0x0D, 490 << 16 | 474], 900)),
                ("inicio-recusada", Sample::Intro(menu, true, vec![0x0D, 0x77], 900)),
                ("inicio-bem-vindo", Sample::Intro(menu, false, vec![], 1000)),
                ("inicio-passagem", Sample::Intro(menu, false, vec![], 2250)),
                ("menu-addon", Sample::Menu(menu, vec![0x22, 0x21, 33 << 16 | 526])),
                ("menu-teclas", Sample::Menu(menu, vec![0x28, 0x28, 0x28])),
                ("menu-aviso", Sample::Menu(menu, vec![0x22; 10])),
            ("menu-correcoes", Sample::Menu(menu, vec![0x22; 6])),
                ("menu-lista", Sample::Menu(menu, vec![0x28, 0x28, 0x28, 0x28, 0x28, 0x0D])),
                ("dialogo", Sample::Dialog(dialog())),
                ("proposta", Sample::Dialog(offer())),
                ("obody", Sample::List(list(), None)),
                ("obody-foto", Sample::List(with_photo(list()), None)),
                ("painel", Sample::Hud(hud())),
                ("convidado", Sample::Guest(guest())),
                ("emote", Sample::Tips([("Parar emote", "segure", "R"), ("Expressão", "Olhar charmoso", "Espaço"), ("Próximo movimento", "Dança (4/18)", "F")].map(|(what, value, key)| HudKey { key: key.into(), what: what.into(), value: value.into() }).into())),
        ("mensagem", Sample::Toast(toast())),
                ("obody-nome", Sample::List(list(), Some("Nome da predefinição".into()))),
            ];
            for (name, sample) in all {
                draw_to_file(sample, 1.4, &folder.join(format!("{name}.bmp"))).unwrap();
            }
            // More mods than there is room for.
            let menu = source();
            (menu.groups)();
            for i in 1..=12 {
                GROUPS.lock().unwrap().push(Group { name: format!("Add-on {i}"), items: vec![], locked: false, addon: Some("Mod opcional.".into()) });
            }
            for percent in [75, 125] {
                toji_ui::set_menu_opacity(percent);
                draw_to_file(Sample::Menu(menu, vec![]), 1.0, &folder.join(format!("opacidade-{percent}.bmp"))).unwrap();
            }
            toji_ui::set_menu_opacity(100);
            toji_ui::set_low_vision(true);
            draw_to_file(Sample::Menu(menu, vec![]), 1.4, &folder.join("visao-menu.bmp")).unwrap();
            draw_to_file(Sample::Intro(menu, true, vec![0x0D], 900), 1.4, &folder.join("visao-tecla.bmp")).unwrap();
            toji_ui::set_low_vision(false);
            draw_to_file(Sample::Menu(menu, vec![]), 1.4, &folder.join("menu-barra.bmp")).unwrap();
            draw_to_file(Sample::Menu(menu, vec![0x21]), 1.4, &folder.join("menu-barra-fim.bmp")).unwrap();
        }
        // The same menu in some colours.
        Some("cores") => {
            for degrees in [0, 46, 120, 190, 240, 280] {
                set_hue(degrees);
                draw_to_file(Sample::Menu(source(), vec![0x28, 0x28]), 0.7, &folder.join(format!("cor-{degrees:03}.bmp"))).unwrap();
            }
        }
        Some("janela") => live(&folder, false),
        Some("mensagem") => live(&folder, true),
        // The question beside the game, for a few seconds.
        Some("proposta") => beside(&folder),
        _ => println!("amostra fotos|janela <pasta>"),
    }
}

// ------------------------------------------------------------------ over a window

unsafe extern "system" fn game(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_KEYDOWN | WM_LBUTTONDOWN | WM_MOUSEWHEEL => println!("THE GAME HEARD {message:#x} {:#x}", wparam.0),
            WM_KILLFOCUS => println!("game: without the keyboard"),
            WM_SETFOCUS => println!("game: has the keyboard"),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(window, &mut r);
                for i in 0..48 {
                    let color = COLORREF(0x40_30_20 + (i * 4) + ((i % 7) * 24 << 8) + ((i % 5) * 34 << 16));
                    let brush = CreateSolidBrush(color);
                    let wide = r.right / 48 + 1;
                    FillRect(dc, &RECT { left: i as i32 * wide, top: 0, right: (i as i32 + 1) * wide, bottom: r.bottom }, brush);
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(window, &ps);
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

fn pump(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        let mut m = MSG::default();
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Nothing may be typed or clicked into somebody's other window.
fn only_here() {
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    unsafe {
        // (Asked past our own patches, which say that nothing is in front.)
        let user = GetModuleHandleW(w!("user32.dll")).unwrap();
        let ask: unsafe extern "system" fn() -> HWND = std::mem::transmute(GetProcAddress(user, windows::core::s!("GetForegroundWindow")).unwrap());
        let mut owner = 0;
        GetWindowThreadProcessId(ask(), Some(&mut owner));
        if owner != std::process::id() {
            println!("GIVEN UP: another window came to the front");
            std::process::exit(3);
        }
    }
}

fn press(key: u16) {
    only_here();
    for up in [false, true] {
        let flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
        let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(key), dwFlags: flags, ..Default::default() } } };
        unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
        pump(60);
    }
}

fn mouse(at: [i32; 2], flags: MOUSE_EVENT_FLAGS) {
    only_here();
    unsafe {
        let _ = SetCursorPos(at[0], at[1]);
        let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } };
        SendInput(&[input], size_of::<INPUT>() as i32);
    }
    pump(60);
}

/// The screen where the window lies.
fn photo(window: HWND, path: &Path) {
    unsafe {
        let mut r = RECT::default();
        let mut at = POINT::default();
        GetClientRect(window, &mut r).unwrap();
        let _ = ClientToScreen(window, &mut at);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let picture = CreateCompatibleBitmap(screen, r.right, r.bottom);
        SelectObject(dc, picture.into());
        BitBlt(dc, 0, 0, r.right, r.bottom, Some(screen), at.x, at.y, SRCCOPY).unwrap();
        let mut head = BITMAPINFO::default();
        head.bmiHeader = BITMAPINFOHEADER { biSize: 40, biWidth: r.right, biHeight: -r.bottom, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = vec![0u8; (r.right * r.bottom * 4) as usize];
        GetDIBits(dc, picture, 0, r.bottom as u32, Some(bits.as_mut_ptr().cast()), &mut head, DIB_RGB_COLORS);
        let mut out = b"BM".to_vec();
        out.extend((54 + bits.len() as u32).to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend(54u32.to_le_bytes());
        out.extend(40u32.to_le_bytes());
        out.extend(r.right.to_le_bytes());
        out.extend((-r.bottom).to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend([0u8; 24]);
        out.extend(&bits);
        std::fs::write(path, out).unwrap();
        let _ = DeleteDC(dc);
        let _ = DeleteObject(picture.into());
        ReleaseDC(None, screen);
    }
}

fn message(window: HWND, folder: &Path) {
    let t = toast();
    println!("message: {}", show_toast(&t.title, &t.text, 4.0, true));
    for (name, wait) in [("a", 150), ("b", 700), ("c", 1500), ("d", 2600)] {
        pump(wait);
        photo(window, &folder.join(format!("viva-mensagem-{name}.bmp")));
    }
}

fn beside(folder: &Path) {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(game), lpszClassName: w!("StandsForTheGame"), ..Default::default() };
        RegisterClassW(&class);
        let window =
            CreateWindowExW(WS_EX_TOPMOST, class.lpszClassName, w!("TOJI: teste rapido da janela"), WS_POPUP | WS_VISIBLE, 60, 60, 1600, 900, None, None, None, None)
                .unwrap();
        let _ = SetForegroundWindow(window);
        start(source());
        let begun = Instant::now();
        while !ready() && begun.elapsed().as_secs() < 10 {
            pump(20);
        }
        pump(200);
        // (Windows does not let every program come to the front by itself; a click on it does.)
        let at = POINT { x: 90, y: 90 };
        if WindowFromPoint(at) == window {
            let _ = SetCursorPos(at.x, at.y);
            for flags in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
                let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } };
                SendInput(&[input], size_of::<INPUT>() as i32);
                pump(40);
            }
        }
        pump(200);
        println!("beside: {}", show_dialog(Dialog { free: true, ..offer() }));
        pump(1000);
        println!("blocking {}, open {}", blocking(), dialog_open());
        photo(window, &folder.join("viva-proposta.bmp"));
        println!("W, which the game is to hear:");
        press(0x57);
        println!("2, which it is not to hear:");
        press(0x32);
        pump(400);
        println!("open {}; 2 again, now for the game:", dialog_open());
        press(0x32);
        println!("beside: {}", show_dialog(Dialog { free: true, ..offer() }));
        pump(900);
        println!("esc, not for the game:");
        press(0x1B);
        pump(300);
        println!("open {}", dialog_open());
        println!("beside: {}", show_dialog(Dialog { free: true, ..offer() }));
        pump(300);
        close_dialog();
        pump(100);
        println!("taken away: open {}", dialog_open());
        let _ = DestroyWindow(window);
    }
}

fn live(folder: &Path, only_message: bool) {
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(game), lpszClassName: w!("StandsForTheGame"), ..Default::default() };
        RegisterClassW(&class);
        let window =
            CreateWindowExW(WS_EX_TOPMOST, class.lpszClassName, w!("TOJI: teste rapido da janela"), WS_POPUP | WS_VISIBLE, 60, 60, 1600, 900, None, None, None, None)
                .unwrap();
        let _ = SetForegroundWindow(window);
        start(source());
        let begun = Instant::now();
        while !ready() && begun.elapsed().as_secs() < 10 {
            pump(20);
        }
        println!("ready {} after {:?}", ready(), begun.elapsed());
        pump(200);
        let front = || GetForegroundWindow() == window;
        if !front() {
            // Windows gives the front only to who was clicked: one click on our own window, if it is what lies there.
            let at = POINT { x: 90, y: 90 };
            let there = WindowFromPoint(at);
            println!("under the click: ours {}", there == window);
            if there == window {
                let _ = SetCursorPos(at.x, at.y);
                for flags in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
                    let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: flags, ..Default::default() } } };
                    SendInput(&[input], size_of::<INPUT>() as i32);
                    pump(60);
                }
                pump(200);
            }
        }
        println!("the game is in front: {}", front());
        if !front() {
            println!("GIVEN UP: something else has the keyboard");
            return;
        }
        if only_message {
            message(window, folder);
            let _ = DestroyWindow(window);
            return;
        }
        press(0x24);
        pump(700);
        println!("menu open, blocking {}, game sees a window in front: {}", blocking(), !GetForegroundWindow().is_invalid());
        photo(window, &folder.join("viva-menu.bmp"));
        // The menu is 980x640 in a room of 1920x1080, here at 900/1080.
        let k = 900.0 / 1080.0;
        let spot = |x: f32, y: f32| [60 + ((470.0 + x) * k) as i32, 60 + ((220.0 + y) * k) as i32];
        mouse(spot(300.0, 30.0), MOUSEEVENTF_LEFTDOWN);
        for i in 1..=10 {
            let at = spot(300.0 - 20.0 * i as f32, 30.0 - 12.0 * i as f32);
            let _ = SetCursorPos(at[0], at[1]);
            pump(16);
        }
        mouse(spot(100.0, -90.0), MOUSEEVENTF_LEFTUP);
        pump(300);
        photo(window, &folder.join("viva-arrastada.bmp"));
        // Larger by its corner, with a picture in the middle of the movement: nothing may turn white.
        let corner = |i: i32| spot(780.0 + 20.0 * i as f32, 510.0 + 8.0 * i as f32);
        mouse(corner(0), MOUSEEVENTF_LEFTDOWN);
        for i in 1..=16 {
            let at = corner(i);
            let _ = SetCursorPos(at[0], at[1]);
            pump(16);
            if i % 4 == 0 {
                photo(window, &folder.join(format!("viva-tamanho-{i:02}.bmp")));
            }
        }
        mouse(corner(16), MOUSEEVENTF_LEFTUP);
        pump(200);
        press(0x28);
        press(0x0D);
        press(0x1B);
        pump(500);
        println!("menu closed, blocking {}, game in front: {}", blocking(), front());

        println!("dialog: {}", show_dialog(dialog()));
        pump(700);
        photo(window, &folder.join("viva-dialogo.bmp"));
        press(0x57);
        press(0x32);
        pump(500);
        println!("dialog closed, blocking {}, game in front: {}", blocking(), front());

        println!("offer: {}", show_dialog(offer()));
        pump(300);
        press(0x31);
        pump(500);
        println!("still open, for it came only now: {}", dialog_open());
        photo(window, &folder.join("viva-proposta.bmp"));
        press(0x31);
        pump(500);
        println!("offer closed: {}", !dialog_open());

        println!("list: {}", show_list(list()));
        pump(700);
        photo(window, &folder.join("viva-obody.bmp"));
        press(0x28);
        press(0x0D);
        pump(100);
        println!("list says {:?}", take_list_event());
        ask_text("Nome da predefinição", 28);
        pump(100);
        for c in "TOJI".bytes() {
            press(u16::from(c));
        }
        pump(100);
        photo(window, &folder.join("viva-nome.bmp"));
        press(0x0D);
        println!("list says {:?}", take_list_event());
        press(0x1B);
        pump(500);
        println!("list says {:?}, open {}, blocking {}, game in front: {}", take_list_event(), list_open(), blocking(), front());

        // The panel and the sign, with the game in front; its keys are kept from it.
        for i in 0..40 {
            show_hud(hud());
            set_marker(Some([0.3 + i as f32 * 0.005, 0.5]));
            keep_game_out(true);
            pump(20);
        }
        photo(window, &folder.join("viva-painel.bmp"));
        println!("panel; game in front: {}; the next key is not heard", front());
        press(0x57);
        println!("wheel {}", take_wheel());
        keep_game_out(false);
        println!("the next one is:");
        press(0x58);
        reserve_key(0x77);
        println!("F8 is not:");
        press(0x77);
        pump(1100);
        photo(window, &folder.join("viva-sem-painel.bmp"));
        message(window, folder);
        let _ = DestroyWindow(window);
    }
}
