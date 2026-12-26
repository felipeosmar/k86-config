//! Janela principal: barra superior, menu lateral e as abas de configuração.

use crate::device::{DevInfo, Event, Job, Worker};
use crate::kbview::{self, Mode};
use crate::keys;
use crate::layout_data::{DEFAULT_FN_MATRIX, DEFAULT_MATRIX};
use crate::live::{self, LiveMode};
use crate::model::{self, KbState};
use crate::protocol::{self as p, KeyAction, MacroEvent, MacroMode};
use crate::screen;
use crate::theme;
use egui::{Color32, RichText};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Device,
    Keys,
    FnLayer,
    Macros,
    Lighting,
    Screen,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 7] = [Tab::Device, Tab::Keys, Tab::FnLayer, Tab::Macros, Tab::Lighting, Tab::Screen, Tab::Settings];
    fn label(self) -> &'static str {
        match self {
            Tab::Device => "Dispositivo",
            Tab::Keys => "Teclas",
            Tab::FnLayer => "Camada Fn",
            Tab::Macros => "Macros",
            Tab::Lighting => "Iluminação",
            Tab::Screen => "Tela",
            Tab::Settings => "Ajustes",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Tab::Device => "⌂",
            Tab::Keys => "⌨",
            Tab::FnLayer => "★",
            Tab::Macros => "⟲",
            Tab::Lighting => "☀",
            Tab::Screen => "▣",
            Tab::Settings => "⚙",
        }
    }
    pub fn from_name(s: &str) -> Option<Tab> {
        Some(match s {
            "dispositivo" | "device" => Tab::Device,
            "teclas" | "keys" => Tab::Keys,
            "fn" => Tab::FnLayer,
            "macros" => Tab::Macros,
            "iluminacao" | "lighting" => Tab::Lighting,
            "tela" | "screen" => Tab::Screen,
            "ajustes" | "settings" => Tab::Settings,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cat {
    Key,
    Media,
    Mouse,
    Macro,
    Shortcut,
    Special,
    System,
    Disable,
}

impl Cat {
    const ALL: [Cat; 8] = [Cat::Key, Cat::Media, Cat::Mouse, Cat::Macro, Cat::Shortcut, Cat::Special, Cat::System, Cat::Disable];
    fn label(self) -> &'static str {
        match self {
            Cat::Key => "Tecla / combinação",
            Cat::Media => "Multimídia",
            Cat::Mouse => "Mouse",
            Cat::Macro => "Macro",
            Cat::Shortcut => "Atalhos",
            Cat::Special => "Funções do teclado",
            Cat::System => "Sistema",
            Cat::Disable => "Desativar",
        }
    }
}

struct Editor {
    cat: Cat,
    modifier: u8,
    key: u8,
    key2: u8,
    media: u16,
    mouse: usize,
    shortcut: usize,
    special: usize,
    system: u8,
    macro_idx: u8,
    macro_mode: MacroMode,
    capturing: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            cat: Cat::Key,
            modifier: 0,
            key: 4,
            key2: 0,
            media: 205,
            mouse: 0,
            shortcut: 0,
            special: 0,
            system: 129,
            macro_idx: 0,
            macro_mode: MacroMode::RepeatTimes,
            capturing: false,
        }
    }
}

impl Editor {
    fn load(&mut self, b: [u8; 4]) {
        self.capturing = false;
        if let Some(i) = keys::SPECIALS.iter().position(|(c, _)| *c == b) {
            self.cat = Cat::Special;
            self.special = i;
            return;
        }
        if let Some(i) = keys::SHORTCUTS.iter().position(|(c, _)| *c == b) {
            self.cat = Cat::Shortcut;
            self.shortcut = i;
            return;
        }
        match KeyAction::from_bytes(b) {
            KeyAction::Combo { modifier, key, key2 } => {
                self.cat = Cat::Key;
                self.modifier = modifier;
                self.key = key;
                self.key2 = key2;
            }
            KeyAction::Disabled => self.cat = Cat::Disable,
            KeyAction::Mouse { code, extra } => {
                self.cat = Cat::Mouse;
                self.mouse = keys::MOUSE.iter().position(|(c, x, _)| *c == code && (*x == extra || code < 245)).unwrap_or(0);
            }
            KeyAction::Media(u) => {
                self.cat = Cat::Media;
                self.media = u;
            }
            KeyAction::System(c) => {
                self.cat = Cat::System;
                self.system = c;
            }
            KeyAction::Fn => {
                self.cat = Cat::Special;
                self.special = 0;
            }
            KeyAction::Macro { mode, index } => {
                self.cat = Cat::Macro;
                self.macro_mode = mode;
                self.macro_idx = index.min(p::MAX_MACROS as u8 - 1);
            }
            KeyAction::Raw(_) => self.cat = Cat::Special,
        }
    }

    fn bytes(&self) -> [u8; 4] {
        match self.cat {
            Cat::Key => KeyAction::Combo { modifier: self.modifier, key: self.key, key2: self.key2 }.to_bytes(),
            Cat::Media => KeyAction::Media(self.media).to_bytes(),
            Cat::Mouse => {
                let (c, x, _) = keys::MOUSE[self.mouse.min(keys::MOUSE.len() - 1)];
                KeyAction::Mouse { code: c, extra: x }.to_bytes()
            }
            Cat::Macro => KeyAction::Macro { mode: self.macro_mode, index: self.macro_idx }.to_bytes(),
            Cat::Shortcut => keys::SHORTCUTS[self.shortcut.min(keys::SHORTCUTS.len() - 1)].0,
            Cat::Special => keys::SPECIALS[self.special.min(keys::SPECIALS.len() - 1)].0,
            Cat::System => KeyAction::System(self.system).to_bytes(),
            Cat::Disable => [0, 0, 0, 0],
        }
    }
}

struct Recorder {
    last: f64,
    mods: egui::Modifiers,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Reset,
    Erase,
    RestoreAll { fn_layer: bool },
}

struct Shot {
    path: PathBuf,
    frames: u32,
    requested: bool,
    done: Arc<AtomicBool>,
}

pub struct K86App {
    worker: Option<Worker>,
    demo: bool,
    state: KbState,
    profile: u8,
    info: Option<DevInfo>,
    conn_msg: String,
    tab: Tab,
    busy: u32,
    progress: Option<(String, f32)>,
    toast: Option<(String, bool, f64)>,
    next_poll: f64,
    sel_key: Option<usize>,
    sel_fn: Option<usize>,
    editor: Editor,
    sel_macro: usize,
    recorder: Option<Recorder>,
    add_key: u8,
    led_pending: Option<f64>,
    brush: [u8; 3],
    screen: Option<screen::Loaded>,
    screen_tex: Vec<egui::TextureHandle>,
    screen_name: String,
    screen_layer: u8,
    gif_delay: u8,
    confirm: Option<Confirm>,
    shot: Option<Shot>,
    /// Há alterações só no app (feitas sem o teclado ou abertas de arquivo) que ainda não foram gravadas.
    dirty: bool,
    writing_all: bool,
    /// Modo ao vivo que o trabalhador está enviando agora (som ou cor da tela).
    live_mode: Option<LiveMode>,
}

impl K86App {
    pub fn new(cc: &eframe::CreationContext<'_>, shot: Option<PathBuf>, tab: Option<Tab>, live: bool) -> Self {
        theme::apply(&cc.egui_ctx);
        // Na foto de tela o app não toca no teclado, a menos que `--live` peça a leitura real.
        let demo = shot.is_some() && !live;
        let worker = if demo { None } else { Some(Worker::start(cc.egui_ctx.clone())) };
        let mut state = KbState::default();
        model::apply_macro_names(&mut state, &model::load_macro_names());
        let mut app = Self {
            worker,
            demo,
            state,
            profile: 0,
            info: None,
            conn_msg: "Procurando o teclado…".into(),
            tab: tab.unwrap_or(Tab::Keys),
            busy: 0,
            progress: None,
            toast: None,
            next_poll: 0.0,
            sel_key: None,
            sel_fn: None,
            editor: Editor::default(),
            sel_macro: 0,
            recorder: None,
            add_key: 4,
            led_pending: None,
            brush: [0x74, 0xEB, 0xD5],
            screen: None,
            screen_tex: Vec::new(),
            screen_name: String::new(),
            screen_layer: 0,
            gif_delay: p::GIF_DEFAULT_DELAY,
            confirm: None,
            shot: shot.map(|path| Shot { path, frames: 0, requested: false, done: Arc::new(AtomicBool::new(false)) }),
            dirty: false,
            writing_all: false,
            live_mode: None,
        };
        if demo {
            app.setup_demo(&cc.egui_ctx);
        }
        app
    }

    /// Estado de demonstração para a foto de tela: nada é lido nem gravado no teclado.
    fn setup_demo(&mut self, ctx: &egui::Context) {
        self.conn_msg = "Modo demonstração".into();
        self.sel_key = Some(3); // Caps Lock
        self.editor.load(self.state.key(false, 3));
        self.state.set_key(false, 18, KeyAction::Media(205).to_bytes()); // demonstração: F3 = tocar/pausar
        self.state.macros[0] = p::Macro {
            name: "Copiar e colar".into(),
            repeat: 1,
            events: vec![
                MacroEvent::Key { hid: 224, down: true, delay: 15 },
                MacroEvent::Key { hid: 6, down: true, delay: 30 },
                MacroEvent::Key { hid: 6, down: false, delay: 15 },
                MacroEvent::Key { hid: 224, down: false, delay: 200 },
            ],
        };
        for (i, k) in crate::layout_data::LAYOUT.iter().enumerate() {
            let t = i as f32 / crate::layout_data::LAYOUT.len() as f32;
            let c = [(116.0 + 120.0 * t) as u8, (235.0 - 100.0 * t) as u8, (213.0 + 30.0 * t) as u8];
            self.state.set_key_color(k.index, c);
        }
        let c = screen::demo_canvas();
        self.screen_tex = vec![ctx.load_texture("tela0", screen::to_color_image(&c), egui::TextureOptions::LINEAR)];
        self.screen = Some(screen::Loaded { frames: vec![c], delays_ms: vec![0], animated: false, truncated: false });
        self.screen_name = "demonstração".into();
    }

    fn connected(&self) -> bool {
        self.info.is_some()
    }

    fn can_write(&self) -> bool {
        self.info.as_ref().map(|i| i.supported).unwrap_or(false)
    }

    fn send(&mut self, j: Job) {
        if let Some(w) = &self.worker {
            if !matches!(j, Job::Connect | Job::Live(_)) {
                self.busy += 1;
            }
            w.send(j);
        }
    }

    fn toast(&mut self, msg: impl Into<String>, error: bool, now: f64) {
        self.toast = Some((msg.into(), error, now));
    }

    /// Envia uma gravação ao teclado ou avisa que ficou só no app.
    fn write(&mut self, j: Job, now: f64) {
        if self.can_write() {
            self.send(j);
        } else if self.connected() {
            self.dirty = true;
            self.toast("Este modelo está em modo leitura: a alteração ficou só no app.", true, now);
        } else {
            self.dirty = true;
            self.toast("Alteração guardada no app. Conecte o teclado e use “Gravar tudo” para enviá-la.", false, now);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let mut events = Vec::new();
        if let Some(w) = &self.worker {
            while let Ok(e) = w.rx.try_recv() {
                events.push(e);
            }
        }
        for e in events {
            match e {
                Event::Connected(info) => {
                    self.conn_msg = if info.supported && info.bluetooth {
                        "Conectado pelo Bluetooth".into()
                    } else if info.supported {
                        "Conectado".into()
                    } else {
                        "Conectado (modelo sem gravação liberada)".into()
                    };
                    self.info = Some(info);
                    if self.dirty {
                        // Não lê sozinho para não apagar o que a pessoa mudou sem o teclado.
                        self.toast(
                            "Teclado conectado. Há alterações feitas no app: use “Gravar tudo no teclado” para enviá-las ou “Ler do teclado” para descartá-las.",
                            false,
                            now,
                        );
                    } else {
                        self.send(Job::ReadAll);
                    }
                }
                Event::NotFound(m) => {
                    self.info = None;
                    self.conn_msg = m;
                }
                Event::Disconnected(m) => {
                    self.info = None;
                    self.live_mode = None;
                    self.conn_msg = m.clone();
                    self.busy = 0;
                    self.writing_all = false;
                    self.progress = None;
                    self.toast(m, true, now);
                }
                Event::State(s, profile) => {
                    let names: Vec<String> = self.state.macros.iter().map(|m| m.name.clone()).collect();
                    self.state = *s;
                    self.dirty = false;
                    model::apply_macro_names(&mut self.state, &names);
                    self.profile = profile;
                    if let Some(i) = self.sel_key {
                        self.editor.load(self.state.key(false, i));
                    }
                }
                Event::Progress(m, f) => self.progress = Some((m, f)),
                Event::Done(m) => {
                    if self.writing_all {
                        self.writing_all = false;
                        self.dirty = false;
                    }
                    self.busy = self.busy.saturating_sub(1);
                    if self.busy == 0 {
                        self.progress = None;
                    }
                    self.toast(m, false, now);
                }
                Event::Live(mode, m, failed) => {
                    self.live_mode = mode;
                    self.toast(m, failed, now);
                }
                Event::Error(m) => {
                    self.writing_all = false;
                    self.busy = self.busy.saturating_sub(1);
                    if self.busy == 0 {
                        self.progress = None;
                    }
                    self.toast(m, true, now);
                }
            }
        }
        if self.worker.is_some() && now >= self.next_poll && self.busy == 0 {
            self.next_poll = now + if self.connected() { 4.0 } else { 2.0 };
            self.send(Job::Connect);
        }
        // Iluminação: grava quando a pessoa para de mexer.
        if let Some(t) = self.led_pending {
            let down = ctx.input(|i| i.pointer.any_down());
            if !down && now - t > 0.35 {
                self.led_pending = None;
                let l = self.state.light;
                // Trocou para um efeito que não é ao vivo (ou para o outro modo): para o envio.
                if self.live_mode.is_some() && live::mode_for_effect(l.effect) != self.live_mode {
                    self.send(Job::Live(None));
                }
                self.write(Job::Led(l), now);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        if self.worker.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    fn screenshot_logic(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        if shot.done.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        shot.frames += 1;
        ctx.request_repaint();
        let wait_live = !self.demo && ctx.input(|i| i.time) < 8.0;
        if shot.frames >= 120 && !wait_live && !shot.requested {
            shot.requested = true;
            let path = shot.path.clone();
            let done = shot.done.clone();
            ctx.request_screenshot(move |img: Arc<egui::ColorImage>| {
                let [w, h] = img.size;
                let mut buf = image::RgbaImage::new(w as u32, h as u32);
                for (i, px) in img.pixels.iter().enumerate() {
                    let c = px.to_srgba_unmultiplied();
                    buf.put_pixel((i % w) as u32, (i / w) as u32, image::Rgba(c));
                }
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Err(e) = buf.save(&path) {
                    eprintln!("não foi possível salvar a foto: {e}");
                }
                done.store(true, Ordering::SeqCst);
            });
        }
    }

    // ------------------------------------------------------------------ barra superior

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        ui.horizontal_centered(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("⌨").size(26.0).color(theme::ACCENT));
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("Configurador K86").size(19.0).strong());
                let (dot, txt) = if self.demo {
                    (theme::BLUE, self.conn_msg.clone())
                } else if self.connected() {
                    (theme::ACCENT, self.conn_msg.clone())
                } else {
                    (theme::DANGER, "Desconectado".to_string())
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").color(dot).size(11.0));
                    ui.label(RichText::new(txt).size(12.0).color(theme::TEXT_SOFT));
                });
            });
            ui.add_space(24.0);
            ui.label(RichText::new("Perfil").color(theme::TEXT_SOFT));
            for pf in 0..p::PROFILES {
                let sel = self.profile == pf;
                let b = egui::Button::new(RichText::new(format!("{}", pf + 1)).strong().color(if sel { Color32::WHITE } else { theme::TEXT }))
                    .fill(if sel { theme::ACCENT } else { Color32::from_rgba_premultiplied(255, 255, 255, 200) })
                    .min_size(egui::vec2(36.0, 30.0))
                    .corner_radius(egui::CornerRadius::same(15));
                if ui.add(b).on_hover_text(format!("Ativar o perfil {}", pf + 1)).clicked() && !sel {
                    if self.can_write() {
                        self.send(Job::SetProfile(pf));
                    } else {
                        self.profile = pf;
                        self.toast("Perfil escolhido no app (o teclado não está conectado).", false, now);
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                let can = self.can_write() && self.busy == 0;
                if ui
                    .add_enabled(can, theme::accent_button("Gravar tudo no teclado"))
                    .on_hover_text("Envia teclas, camada Fn, macros, cores, iluminação e ajustes para o perfil atual")
                    .clicked()
                {
                    let s = Box::new(self.state.clone());
                    self.writing_all = true;
                    self.send(Job::WriteAll(s, self.profile));
                }
                if ui.button("💾 Salvar arquivo").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Configuração do K86", &["json"])
                        .set_file_name(format!("k86-perfil{}.json", self.profile + 1))
                        .save_file()
                    {
                        match model::save_file(&path, &self.state) {
                            Ok(()) => self.toast("Configuração salva no arquivo.", false, now),
                            Err(e) => self.toast(format!("Não foi possível salvar: {e}"), true, now),
                        }
                    }
                }
                if ui.button("📂 Abrir arquivo").clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Configuração do K86", &["json"]).pick_file() {
                        match model::load_file(&path) {
                            Ok(s) => {
                                self.state = s;
                                self.dirty = true;
                                model::save_macro_names(&self.state);
                                self.toast("Arquivo aberto. Use “Gravar tudo no teclado” para enviá-lo.", false, now);
                            }
                            Err(e) => self.toast(format!("Não foi possível abrir: {e}"), true, now),
                        }
                    }
                }
                if ui.add_enabled(self.connected() && self.busy == 0, egui::Button::new("⟳ Ler do teclado")).clicked() {
                    self.send(Job::ReadAll);
                }
            });
        });
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        for t in Tab::ALL {
            let sel = self.tab == t;
            let text = RichText::new(format!("{}   {}", t.icon(), t.label()))
                .size(15.5)
                .color(if sel { Color32::WHITE } else { theme::TEXT });
            let b = egui::Button::new(text)
                .fill(if sel { theme::ACCENT } else { Color32::TRANSPARENT })
                .frame_when_inactive(sel)
                .min_size(egui::vec2(ui.available_width(), 42.0))
                .corner_radius(egui::CornerRadius::same(12));
            if ui.add(b).clicked() {
                self.tab = t;
                self.recorder = None;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
            ui.add_space(8.0);
            theme::hint(ui, "Projeto independente,\nsem ligação com o fabricante.");
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        ui.horizontal_centered(|ui| {
            ui.add_space(8.0);
            if let Some((m, f)) = &self.progress {
                ui.add(egui::Spinner::new());
                ui.label(m.as_str());
                ui.add(egui::ProgressBar::new(*f).desired_width(260.0).show_percentage());
            } else if let Some((m, err, t)) = &self.toast {
                if now - t < 8.0 {
                    let col = if *err { theme::DANGER } else { theme::ACCENT_DARK };
                    ui.label(RichText::new(if *err { "⚠" } else { "✔" }).color(col));
                    ui.label(RichText::new(m.as_str()).color(col));
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                }
            } else if !self.connected() && !self.demo {
                theme::hint(ui, &self.conn_msg);
            }
        });
    }

    // ------------------------------------------------------------------ abas

    fn tab_device(&mut self, ui: &mut egui::Ui) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Teclado");
            ui.add_space(4.0);
            match &self.info {
                Some(info) => {
                    egui::Grid::new("info").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
                        ui.label("Modelo");
                        ui.label(RichText::new(if info.product.is_empty() { "K86".to_string() } else { format!("K86 ({})", info.product) }).strong());
                        ui.end_row();
                        ui.label("Conexão");
                        ui.label(if info.bluetooth { "Bluetooth" } else { "Cabo USB" });
                        ui.end_row();
                        ui.label("Identificação");
                        ui.label(format!(
                            "{} ({:04X}:{:04X})",
                            info.device_id.map(|d| d.to_string()).unwrap_or("—".into()),
                            p::VID,
                            info.pid
                        ));
                        ui.end_row();
                        ui.label("Firmware do teclado");
                        ui.label(info.firmware.map(p::version_text).unwrap_or("—".into()));
                        ui.end_row();
                        ui.label("Firmware da tela");
                        ui.label(info.screen_version.map(p::version_text).unwrap_or("—".into()));
                        ui.end_row();
                        ui.label("Perfil ativo");
                        ui.label(format!("{}", self.profile + 1));
                        ui.end_row();
                    });
                    if !info.supported {
                        ui.add_space(6.0);
                        ui.colored_label(
                            theme::DANGER,
                            "Esta variante do teclado usa outro protocolo. O app mostra a configuração, mas não grava nada nela.",
                        );
                    }
                }
                None if self.demo => {
                    ui.label("Modo demonstração: nenhum teclado é lido nem alterado.");
                }
                None => {
                    ui.label(RichText::new(&self.conn_msg).strong());
                    theme::hint(ui, "O app procura o teclado sozinho a cada 2 segundos. Ligue o teclado pelo cabo USB ou pelo Bluetooth (pareado com o computador). Pelo receptor 2.4G esta versão ainda não consegue configurá-lo.");
                }
            }
        });
        ui.add_space(12.0);
        if cfg!(target_os = "linux") {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                theme::section_title(ui, "Permissão no Linux");
                ui.label(
                    "No Linux, o sistema só deixa programas comuns falarem com o teclado depois de instalar uma regra de acesso. \
                     Faça isso uma vez, copiando o comando abaixo num terminal, e depois desconecte e reconecte o teclado.",
                );
                let lines: Vec<String> = UDEV_RULE.lines().filter(|l| !l.trim().is_empty()).map(|l| format!("'{l}'")).collect();
                let cmd = format!(
                    "printf '%s\\n' {} | sudo tee /etc/udev/rules.d/70-k86-keyboard.rules && sudo udevadm control --reload && sudo udevadm trigger",
                    lines.join(" ")
                );
                let mut c = cmd.clone();
                ui.add(egui::TextEdit::multiline(&mut c).code_editor().desired_rows(3).desired_width(f32::INFINITY));
                if ui.button("Copiar comando").clicked() {
                    ui.ctx().copy_text(cmd);
                }
            });
            ui.add_space(12.0);
        }
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Agentes de IA (MCP)");
            ui.label(
                "Este programa também funciona como servidor MCP: um agente de IA que aceita MCP pode ler e mudar tudo o que \
                 esta janela muda: luz, teclas, macros, tela e ajustes. Cole a configuração abaixo nas configurações de MCP do \
                 agente (Claude Desktop, Claude Code e Cursor usam este formato; outros pedem o mesmo comando com --mcp, num \
                 formato um pouco diferente).",
            );
            // No modo demonstração (fotos do manual) mostra um caminho de exemplo.
            let exe = if self.demo {
                "/caminho/para/k86-config".to_string()
            } else {
                std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "k86-config".into())
            };
            let snippet = format!(
                "{{\n  \"mcpServers\": {{\n    \"teclado-k86\": {{\n      \"command\": {},\n      \"args\": [\"--mcp\"]\n    }}\n  }}\n}}",
                serde_json::to_string(&exe).unwrap_or_default()
            );
            let mut c = snippet.clone();
            ui.add(egui::TextEdit::multiline(&mut c).code_editor().desired_rows(7).desired_width(f32::INFINITY));
            if ui.button("Copiar configuração").clicked() {
                ui.ctx().copy_text(snippet);
            }
            theme::hint(
                ui,
                "Feche esta janela enquanto o agente usa o teclado: dois programas falando com ele ao mesmo tempo podem trocar as respostas. \
                 Restaurar o padrão de fábrica e apagar a tela só acontecem com uma confirmação explícita (o agente é orientado a perguntar a você antes).",
            );
        });
        ui.add_space(12.0);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Sobre");
            ui.label("Configurador multiplataforma (Windows, macOS e Linux) para o teclado K86 de 89 teclas com tela e botão giratório.");
            ui.add_space(6.0);
            egui::Grid::new("about").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new("Autor").color(theme::TEXT_SOFT));
                ui.label(AUTHOR);
                ui.end_row();
                ui.label(RichText::new("GitHub").color(theme::TEXT_SOFT));
                ui.hyperlink_to(AUTHOR_GITHUB.trim_start_matches("https://"), AUTHOR_GITHUB);
                ui.end_row();
                ui.label(RichText::new("Código e manual").color(theme::TEXT_SOFT));
                ui.hyperlink_to(REPOSITORY.trim_start_matches("https://"), REPOSITORY);
                ui.end_row();
                ui.label(RichText::new("Versão").color(theme::TEXT_SOFT));
                ui.label(env!("CARGO_PKG_VERSION"));
                ui.end_row();
            });
            ui.add_space(4.0);
            theme::hint(
                ui,
                "Atualização de firmware, compartilhamento na nuvem, assistente de IA do programa original e clima ficaram fora desta versão.",
            );
        });
    }

    fn tab_keys(&mut self, ui: &mut egui::Ui, fn_layer: bool) {
        let now = ui.input(|i| i.time);
        let tex = self.screen_tex.first().cloned();
        let selected = if fn_layer { self.sel_fn } else { self.sel_key };
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::section_title(ui, if fn_layer { "Camada Fn — o que cada tecla faz junto com Fn" } else { "Escolha uma tecla para mudar o que ela faz" });
            });
            // Perfil com todas as teclas desativadas: o teclado não digita nada nele.
            let layer = if fn_layer { &self.state.fn_matrix } else { &self.state.matrix };
            let empty = layer.iter().all(|b| *b == 0);
            let broken = !crate::hid::key_page_ok(layer);
            if self.connected() && (empty || broken) {
                ui.horizontal_wrapped(|ui| {
                    let what = if broken { "estão trocadas por dados de outros comandos" } else { "estão desativadas" };
                    ui.label(
                        RichText::new(format!(
                            "⚠ As teclas{} do perfil {} {what}.",
                            if fn_layer { " da camada Fn" } else { "" },
                            self.profile + 1
                        ))
                        .color(theme::DANGER),
                    );
                    if ui.button("Voltar este perfil ao padrão").clicked() {
                        self.confirm = Some(Confirm::RestoreAll { fn_layer });
                    }
                });
            }
            let mode = if fn_layer { Mode::FnLayer } else { Mode::Keys };
            let r = ui.vertical_centered(|ui| kbview::keyboard(ui, &self.state, mode, selected, tex.as_ref())).inner;
            if let Some(i) = r.clicked {
                if fn_layer {
                    self.sel_fn = Some(i);
                } else {
                    self.sel_key = Some(i);
                }
                self.editor.load(self.state.key(fn_layer, i));
            }
            ui.horizontal(|ui| {
                theme::hint(ui, "Teclas em verde já foram alteradas.");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Restaurar todas as teclas").clicked() {
                        self.confirm = Some(Confirm::RestoreAll { fn_layer });
                    }
                });
            });
        });
        ui.add_space(12.0);
        let Some(idx) = selected else {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label("Clique numa tecla do desenho acima para configurá-la.");
            });
            return;
        };
        let current = self.state.key(fn_layer, idx);
        let mut apply: Option<[u8; 4]> = None;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Tecla “{}”", kbview::label_of(idx))).size(17.0).strong());
                ui.label(RichText::new(format!("faz agora: {}", if current == [0; 4] && fn_layer { "nada".into() } else { keys::describe(current) })).color(theme::TEXT_SOFT));
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for c in Cat::ALL {
                    if ui.selectable_label(self.editor.cat == c, c.label()).clicked() {
                        self.editor.cat = c;
                        self.editor.capturing = false;
                    }
                }
            });
            ui.separator();
            self.editor_body(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(theme::accent_button("Aplicar")).clicked() {
                    apply = Some(self.editor.bytes());
                }
                if ui.button("Restaurar esta tecla").clicked() {
                    let d = if fn_layer { &DEFAULT_FN_MATRIX } else { &DEFAULT_MATRIX };
                    let b = [d[idx * 4], d[idx * 4 + 1], d[idx * 4 + 2], d[idx * 4 + 3]];
                    self.editor.load(b);
                    apply = Some(b);
                }
                theme::hint(ui, &format!("Novo: {}", keys::describe(self.editor.bytes())));
            });
        });
        if let Some(b) = apply {
            self.state.set_key(fn_layer, idx, b);
            let mut macros = Vec::new();
            if let KeyAction::Macro { index, .. } = KeyAction::from_bytes(b) {
                let m = &self.state.macros[index as usize];
                if !m.events.is_empty() {
                    if let Some(buf) = p::encode_macro(m) {
                        macros.push((index, buf));
                    }
                }
            }
            let data = if fn_layer { self.state.fn_matrix.clone() } else { self.state.matrix.clone() };
            self.write(Job::KeyMatrix { fn_layer, profile: self.profile, data, macros }, now);
        }
    }

    fn editor_body(&mut self, ui: &mut egui::Ui) {
        let e = &mut self.editor;
        match e.cat {
            Cat::Key => {
                ui.horizontal(|ui| {
                    ui.label("Modificador");
                    key_combo(ui, "mod", &mut e.modifier, keys::MODIFIERS);
                    ui.label("+ tecla");
                    hid_combo(ui, "k1", &mut e.key);
                    ui.label("+ tecla extra");
                    hid_combo(ui, "k2", &mut e.key2);
                });
                ui.horizontal(|ui| {
                    let label = if e.capturing { "Pressione uma tecla…" } else { "⌨ Capturar tecla pressionada" };
                    if ui.selectable_label(e.capturing, label).clicked() {
                        e.capturing = !e.capturing;
                    }
                    theme::hint(ui, "Dica: escolha só a tecla para trocar uma tecla por outra.");
                });
                if e.capturing {
                    let pressed = ui.input(|i| {
                        i.events.iter().find_map(|ev| match ev {
                            egui::Event::Key { key, physical_key, pressed: true, repeat: false, .. } => {
                                keys::egui_key_to_hid(physical_key.unwrap_or(*key))
                            }
                            _ => None,
                        })
                    });
                    if let Some(h) = pressed {
                        e.key = h;
                        e.capturing = false;
                    }
                }
            }
            Cat::Media => {
                ui.horizontal_wrapped(|ui| {
                    for (c, n) in keys::MEDIA {
                        if ui.selectable_label(e.media == *c, *n).clicked() {
                            e.media = *c;
                        }
                    }
                });
            }
            Cat::Mouse => {
                ui.horizontal_wrapped(|ui| {
                    for (i, (_, _, n)) in keys::MOUSE.iter().enumerate() {
                        if ui.selectable_label(e.mouse == i, *n).clicked() {
                            e.mouse = i;
                        }
                    }
                });
            }
            Cat::Macro => {
                ui.horizontal(|ui| {
                    ui.label("Macro");
                    let names: Vec<String> = self.state.macros.iter().enumerate().map(|(i, m)| format!("{}. {}", i + 1, m.name)).collect();
                    egui::ComboBox::from_id_salt("macro_pick")
                        .width(220.0)
                        .selected_text(names[e.macro_idx as usize].clone())
                        .show_ui(ui, |ui| {
                            for (i, n) in names.iter().enumerate() {
                                ui.selectable_value(&mut e.macro_idx, i as u8, n);
                            }
                        });
                });
                ui.horizontal(|ui| {
                    for m in [MacroMode::RepeatTimes, MacroMode::Toggle, MacroMode::WhileHeld] {
                        ui.radio_value(&mut e.macro_mode, m, m.label());
                    }
                });
                if self.state.macros[e.macro_idx as usize].events.is_empty() {
                    theme::hint(ui, "Esta macro ainda está vazia: crie-a na aba Macros.");
                }
            }
            Cat::Shortcut => {
                ui.horizontal_wrapped(|ui| {
                    for (i, (_, n)) in keys::SHORTCUTS.iter().enumerate() {
                        if ui.selectable_label(e.shortcut == i, *n).clicked() {
                            e.shortcut = i;
                        }
                    }
                });
            }
            Cat::Special => {
                ui.horizontal_wrapped(|ui| {
                    for (i, (_, n)) in keys::SPECIALS.iter().enumerate() {
                        if ui.selectable_label(e.special == i, *n).clicked() {
                            e.special = i;
                        }
                    }
                });
            }
            Cat::System => {
                ui.horizontal(|ui| {
                    for (c, n) in keys::SYSTEM {
                        if ui.selectable_label(e.system == *c, *n).clicked() {
                            e.system = *c;
                        }
                    }
                });
            }
            Cat::Disable => {
                ui.label("A tecla deixa de fazer qualquer coisa.");
            }
        }
    }

    fn tab_macros(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        ui.horizontal_top(|ui| {
            theme::card().show(ui, |ui| ui.vertical(|ui| {
                ui.set_width(230.0);
                ui.set_min_height((ui.available_height() - 20.0).max(300.0));
                theme::section_title(ui, "Macros");
                egui::ScrollArea::vertical().id_salt("macro_list").show(ui, |ui| {
                    for i in 0..p::MAX_MACROS {
                        let m = &self.state.macros[i];
                        let n = m.events.len();
                        let text = if n == 0 {
                            RichText::new(format!("{:>2}. {}", i + 1, m.name)).color(theme::TEXT_SOFT)
                        } else {
                            RichText::new(format!("{:>2}. {}  ({n})", i + 1, m.name)).strong()
                        };
                        if ui.selectable_label(self.sel_macro == i, text).clicked() {
                            self.sel_macro = i;
                            self.recorder = None;
                        }
                    }
                });
            }));
            theme::card().show(ui, |ui| ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                self.macro_editor(ui, now);
            }));
        });
    }

    fn macro_editor(&mut self, ui: &mut egui::Ui, now: f64) {
        let i = self.sel_macro;
        ui.horizontal(|ui| {
            ui.label("Nome");
            if ui.add(egui::TextEdit::singleline(&mut self.state.macros[i].name).desired_width(220.0)).lost_focus() {
                model::save_macro_names(&self.state);
            }
            ui.add_space(16.0);
            ui.label("Repetir");
            ui.add(egui::DragValue::new(&mut self.state.macros[i].repeat).range(1..=65535).suffix(" vez(es)"));
        });
        let size = p::macro_size(&self.state.macros[i]);
        ui.horizontal(|ui| {
            ui.add(
                egui::ProgressBar::new(size as f32 / p::MACRO_LEN as f32)
                    .desired_width(220.0)
                    .fill(if size > p::MACRO_LEN { theme::DANGER } else { theme::ACCENT }),
            );
            ui.label(format!("{size} de {} bytes usados", p::MACRO_LEN));
        });
        ui.horizontal(|ui| {
            if self.recorder.is_some() {
                if ui.add(theme::danger_button("■ Parar gravação")).clicked() {
                    self.recorder = None;
                }
                ui.label(RichText::new("Gravando… pressione as teclas no teclado").color(theme::DANGER));
            } else if ui.add(theme::accent_button("● Gravar ações")).clicked() {
                self.recorder = Some(Recorder { last: now, mods: ui.input(|i| i.modifiers) });
                ui.memory_mut(|m| m.surrender_focus(ui.scope_id()));
            }
            if ui.button("Limpar").clicked() {
                self.state.macros[i].events.clear();
            }
        });
        if self.recorder.is_some() {
            self.record(ui, now);
        }
        ui.separator();
        let mut remove = None;
        let mut swap = None;
        egui::ScrollArea::vertical().id_salt("macro_events").max_height((ui.available_height() - 110.0).max(120.0)).show(ui, |ui| {
            egui::Grid::new("events").num_columns(5).striped(true).spacing([14.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new("#").color(theme::TEXT_SOFT));
                ui.label(RichText::new("Ação").color(theme::TEXT_SOFT));
                ui.label(RichText::new("Tecla / botão").color(theme::TEXT_SOFT));
                ui.label(RichText::new("Espera depois (ms)").color(theme::TEXT_SOFT));
                ui.label("");
                ui.end_row();
                let n = self.state.macros[i].events.len();
                for (j, ev) in self.state.macros[i].events.iter_mut().enumerate() {
                    ui.label(format!("{}", j + 1));
                    match ev {
                        MacroEvent::Key { hid, down, .. } => {
                            down_combo(ui, j, down);
                            hid_combo(ui, &format!("ev{j}"), hid);
                        }
                        MacroEvent::Mouse { button, down, .. } => {
                            down_combo(ui, j, down);
                            egui::ComboBox::from_id_salt(format!("mb{j}"))
                                .selected_text(keys::MOUSE[(*button as usize).min(4)].2)
                                .show_ui(ui, |ui| {
                                    for b in 0..5u8 {
                                        ui.selectable_value(button, b, keys::MOUSE[b as usize].2);
                                    }
                                });
                        }
                        MacroEvent::Move { dx, dy, .. } => {
                            ui.label("Mover mouse");
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(dx).prefix("x "));
                                ui.add(egui::DragValue::new(dy).prefix("y "));
                            });
                        }
                    }
                    let mut d = ev.delay();
                    if ui.add(egui::DragValue::new(&mut d).range(1..=65535)).changed() {
                        ev.set_delay(d);
                    }
                    ui.horizontal(|ui| {
                        if ui.add_enabled(j > 0, egui::Button::new("↑").small()).clicked() {
                            swap = Some((j, j - 1));
                        }
                        if ui.add_enabled(j + 1 < n, egui::Button::new("↓").small()).clicked() {
                            swap = Some((j, j + 1));
                        }
                        if ui.add(egui::Button::new("✕").small()).clicked() {
                            remove = Some(j);
                        }
                    });
                    ui.end_row();
                }
            });
            if self.state.macros[i].events.is_empty() {
                theme::hint(ui, "Sem ações ainda. Grave pelo teclado ou adicione abaixo.");
            }
        });
        if let Some(j) = remove {
            self.state.macros[i].events.remove(j);
        }
        if let Some((a, b)) = swap {
            self.state.macros[i].events.swap(a, b);
        }
        ui.separator();
        ui.horizontal(|ui| {
            hid_combo(ui, "addkey", &mut self.add_key);
            if ui.button("+ Tecla").clicked() {
                let k = self.add_key;
                let ev = &mut self.state.macros[i].events;
                ev.push(MacroEvent::Key { hid: k, down: true, delay: 20 });
                ev.push(MacroEvent::Key { hid: k, down: false, delay: 20 });
            }
            if ui.button("+ Clique do mouse").clicked() {
                let ev = &mut self.state.macros[i].events;
                ev.push(MacroEvent::Mouse { button: 0, down: true, delay: 20 });
                ev.push(MacroEvent::Mouse { button: 0, down: false, delay: 20 });
            }
            if ui.button("+ Movimento do mouse").clicked() {
                self.state.macros[i].events.push(MacroEvent::Move { dx: 10, dy: 0, delay: 20 });
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let ok = size <= p::MACRO_LEN;
            if ui.add_enabled(ok, theme::accent_button("Gravar macro no teclado")).clicked() {
                model::save_macro_names(&self.state);
                if let Some(buf) = p::encode_macro(&self.state.macros[i]) {
                    self.write(Job::Macro(i as u8, buf), now);
                }
            }
            if !ok {
                ui.colored_label(theme::DANGER, "A macro passou do limite de 256 bytes.");
            }
            theme::hint(ui, "Para usar a macro, vá em Teclas, escolha uma tecla e a categoria Macro.");
        });
    }

    fn record(&mut self, ui: &mut egui::Ui, now: f64) {
        let (events, mods) = ui.input(|i| (i.events.clone(), i.modifiers));
        let i = self.sel_macro;
        let mut pushes: Vec<(u8, bool)> = Vec::new();
        if let Some(r) = &mut self.recorder {
            for (hid, before, after) in [(224u8, r.mods.ctrl, mods.ctrl), (225, r.mods.shift, mods.shift), (226, r.mods.alt, mods.alt)] {
                if before != after {
                    pushes.push((hid, after));
                }
            }
            r.mods = mods;
        }
        for ev in events {
            if let egui::Event::Key { key, physical_key, pressed, repeat: false, .. } = ev {
                if let Some(h) = keys::egui_key_to_hid(physical_key.unwrap_or(key)) {
                    pushes.push((h, pressed));
                }
            }
        }
        if pushes.is_empty() {
            ui.ctx().request_repaint();
            return;
        }
        let Some(r) = &mut self.recorder else { return };
        let m = &mut self.state.macros[i];
        for (hid, down) in pushes {
            let wait = ((now - r.last) * 1000.0).round().clamp(1.0, 65535.0) as u16;
            if let Some(last) = m.events.last_mut() {
                last.set_delay(wait);
            }
            m.events.push(MacroEvent::Key { hid, down, delay: 10 });
            r.last = now;
        }
        if p::macro_size(m) > p::MACRO_LEN {
            self.recorder = None;
        }
    }

    fn tab_lighting(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        let mut changed = false;
        let l = &mut self.state.light;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Efeito de luz");
            ui.horizontal_wrapped(|ui| {
                for e in p::EFFECTS {
                    let sel = l.effect == e.id;
                    let b = egui::Button::new(RichText::new(e.name).color(if sel { Color32::WHITE } else { theme::TEXT }))
                        .fill(if sel { theme::ACCENT } else { Color32::from_rgb(244, 247, 248) })
                        .min_size(egui::vec2(132.0, 34.0))
                        .corner_radius(egui::CornerRadius::same(10));
                    if ui.add(b).clicked() && !sel {
                        l.effect = e.id;
                        l.option = 0;
                        changed = true;
                    }
                }
            });
            if p::effect_by_id(l.effect).is_none() {
                theme::hint(ui, &format!("Efeito atual no teclado: {}", p::effect_name(l.effect)));
            }
        });
        ui.add_space(12.0);
        let eff = p::effect_by_id(self.state.light.effect).copied();
        let l = &mut self.state.light;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Ajustes do efeito");
            egui::Grid::new("light").num_columns(2).spacing([24.0, 12.0]).show(ui, |ui| {
                ui.label("Brilho");
                changed |= ui.add(egui::Slider::new(&mut l.brightness, 0..=p::MAX_BRIGHT).text("")).changed();
                ui.end_row();
                if eff.map(|e| e.speed).unwrap_or(true) {
                    ui.label("Velocidade");
                    changed |= ui.add(egui::Slider::new(&mut l.speed, 0..=p::MAX_SPEED).text("")).changed();
                    ui.end_row();
                }
                if let Some(e) = eff {
                    if !e.options.is_empty() {
                        ui.label(if e.id == p::EFFECT_CUSTOM { "Padrão" } else { "Direção" });
                        ui.horizontal(|ui| {
                            for (i, o) in e.options.iter().enumerate() {
                                if ui.selectable_label(l.option == i as u8, *o).clicked() {
                                    l.option = i as u8;
                                    changed = true;
                                }
                            }
                        });
                        ui.end_row();
                    }
                }
                if eff.map(|e| e.color).unwrap_or(true) {
                    ui.label("Cor");
                    ui.vertical(|ui| {
                        changed |= ui.checkbox(&mut l.colorful, "Colorido (várias cores)").changed();
                        if !l.colorful {
                            ui.horizontal(|ui| {
                                for c in p::PRESET_COLORS.iter().chain(std::iter::once(&p::WHITE)) {
                                    if swatch(ui, *c, l.rgb == *c) {
                                        l.rgb = *c;
                                        changed = true;
                                    }
                                }
                                let mut rgb = [(l.rgb >> 16) as u8, (l.rgb >> 8) as u8, l.rgb as u8];
                                if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                                    l.rgb = (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32;
                                    changed = true;
                                }
                                ui.label("outra cor");
                            });
                        }
                    });
                    ui.end_row();
                }
            });
        });
        if changed {
            self.led_pending = Some(now);
        }
        if let Some(mode) = live::mode_for_effect(self.state.light.effect) {
            ui.add_space(12.0);
            self.live_card(ui, mode, now);
        }
        if self.state.light.effect == p::EFFECT_CUSTOM {
            ui.add_space(12.0);
            self.custom_colors(ui, now);
        }
    }

    /// Envio ao vivo: o som do computador (barras) ou a cor média da tela, mandados ao teclado
    /// sem parar enquanto o efeito estiver escolhido. Só começa quando a pessoa pede.
    fn live_card(&mut self, ui: &mut egui::Ui, mode: LiveMode, now: f64) {
        let on = self.live_mode == Some(mode);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (title, what) = match mode {
                LiveMode::Music => (
                    "Som do computador",
                    if cfg!(target_os = "windows") {
                        "O teclado acende conforme o som que está tocando no computador (32 barras, atualizadas a cada 20 ms)."
                    } else {
                        "O teclado acende conforme o som da entrada de áudio padrão do sistema (32 barras, atualizadas a cada 20 ms). \
                         Para seguir a música que está tocando, escolha o “monitor” da saída de som como entrada nas configurações de som."
                    },
                ),
                LiveMode::Screen => (
                    "Cor da tela",
                    "O teclado acende com a cor média do centro da tela do computador (atualizada a cada 30 ms).",
                ),
            };
            theme::section_title(ui, title);
            theme::hint(ui, what);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if on {
                    if ui.add(theme::danger_button("Parar o envio")).clicked() {
                        self.send(Job::Live(None));
                    }
                    ui.label(RichText::new("● Enviando ao teclado").color(theme::ACCENT));
                } else {
                    let enabled = self.can_write() && self.led_pending.is_none();
                    let b = ui.add_enabled(enabled, theme::accent_button("Começar a enviar ao teclado"));
                    if b.clicked() {
                        self.send(Job::Live(Some(mode)));
                    }
                    if self.demo {
                        ui.label("Modo demonstração: nada é enviado.");
                    } else if !self.connected() {
                        ui.label("Conecte o teclado para usar.");
                    } else if !self.can_write() {
                        ui.label("Este modelo está em modo leitura.");
                    }
                }
            });
            if mode == LiveMode::Screen && cfg!(target_os = "linux") {
                theme::hint(ui, "No Linux a tela é lida pelo X11; em sessões só Wayland a leitura não funciona nesta versão.");
            }
        });
        let _ = now;
    }

    fn custom_colors(&mut self, ui: &mut egui::Ui, now: f64) {
        let tex = self.screen_tex.first().cloned();
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Cores por tecla — clique ou arraste para pintar");
            ui.horizontal(|ui| {
                ui.label("Pincel");
                egui::color_picker::color_edit_button_srgb(ui, &mut self.brush);
                for c in p::PRESET_COLORS.iter().chain([p::WHITE, 0].iter()) {
                    if swatch(ui, *c, rgb_u32(self.brush) == *c) {
                        self.brush = [(*c >> 16) as u8, (*c >> 8) as u8, *c as u8];
                    }
                }
                if ui.button("Pintar todas").clicked() {
                    for k in crate::layout_data::LAYOUT {
                        self.state.set_key_color(k.index, self.brush);
                    }
                }
                if ui.button("Apagar todas").clicked() {
                    self.state.userpic.iter_mut().for_each(|b| *b = 0);
                }
            });
            let r = ui.vertical_centered(|ui| kbview::keyboard(ui, &self.state, Mode::Colors, None, tex.as_ref())).inner;
            if let Some(i) = r.painting.or(r.clicked) {
                self.state.set_key_color(i, self.brush);
            }
            if ui.add(theme::accent_button("Gravar cores no teclado")).clicked() {
                let c = self.state.userpic.clone();
                self.write(Job::UserPic(c), now);
            }
        });
    }

    fn tab_screen(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        ui.horizontal_top(|ui| {
            theme::card().show(ui, |ui| ui.vertical(|ui| {
                ui.set_width(500.0);
                theme::section_title(ui, "Prévia da tela (240 × 135)");
                let size = egui::vec2(480.0, 270.0);
                let (rect, _) = ui.allocate_exact_size(size + egui::vec2(16.0, 16.0), egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, egui::CornerRadius::same(10), Color32::from_rgb(40, 44, 52));
                let inner = egui::Rect::from_center_size(rect.center(), size);
                painter.rect_filled(inner, egui::CornerRadius::same(2), Color32::BLACK);
                if !self.screen_tex.is_empty() {
                    let n = self.screen_tex.len();
                    let idx = if n > 1 {
                        // A prévia usa o tempo do próprio arquivo GIF (o teclado usa o valor escolhido ao lado).
                        let delays: Vec<f64> = self
                            .screen
                            .as_ref()
                            .map(|s| s.delays_ms.iter().map(|d| (*d).max(20) as f64 / 1000.0).collect())
                            .unwrap_or_default();
                        let total: f64 = delays.iter().sum::<f64>().max(0.02);
                        let mut t = now % total;
                        let mut k = 0;
                        while k + 1 < delays.len() && t >= delays[k] {
                            t -= delays[k];
                            k += 1;
                        }
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
                        k % n
                    } else {
                        0
                    };
                    painter.image(self.screen_tex[idx].id(), inner, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                } else {
                    painter.text(inner.center(), egui::Align2::CENTER_CENTER, "Nenhuma imagem escolhida", egui::FontId::proportional(15.0), theme::TEXT_SOFT);
                }
                if let Some(s) = &self.screen {
                    ui.label(format!(
                        "{} — {}",
                        self.screen_name,
                        if s.animated { format!("animação com {} quadros", s.frames.len()) } else { "imagem parada".into() }
                    ));
                    if s.truncated {
                        ui.colored_label(theme::DANGER, format!("O GIF foi cortado em {} quadros.", p::GIF_MAX_FRAMES));
                    }
                }
            }));
            theme::card().show(ui, |ui| ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                theme::section_title(ui, "Imagem da tela");
                if ui.button("🖼 Escolher imagem ou GIF…").clicked() {
                    if let Some(path) = rfd::FileDialog::new().add_filter("Imagens", &["png", "jpg", "jpeg", "gif", "bmp"]).pick_file() {
                        match screen::load(&path) {
                            Ok(l) => {
                                self.screen_tex = l
                                    .frames
                                    .iter()
                                    .enumerate()
                                    .map(|(i, c)| ui.ctx().load_texture(format!("tela{i}"), screen::to_color_image(c), egui::TextureOptions::LINEAR))
                                    .collect();
                                // Como no original: o tempo entre quadros começa em 50 e a pessoa ajusta (0..255).
                                self.gif_delay = p::GIF_DEFAULT_DELAY;
                                self.screen_name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                self.screen = Some(l);
                            }
                            Err(e) => self.toast(format!("Não foi possível abrir a imagem: {e}"), true, now),
                        }
                    }
                }
                theme::hint(ui, "A imagem é ajustada à tela mantendo a proporção; as bordas pretas não são enviadas.");
                ui.add_space(8.0);
                let animated = self.screen.as_ref().map(|s| s.animated).unwrap_or(false);
                if animated {
                    ui.horizontal(|ui| {
                        ui.label("Tempo entre quadros");
                        ui.add(egui::Slider::new(&mut self.gif_delay, 0..=255).text("(padrão 50)"));
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.label("Posição da imagem");
                        for l in 0..p::SCREEN_LAYERS {
                            if ui.selectable_label(self.screen_layer == l, format!("{}", l + 1)).clicked() {
                                self.screen_layer = l;
                            }
                        }
                    });
                    theme::hint(ui, "O teclado guarda até 5 imagens paradas; escolha em qual posição esta fica.");
                }
                ui.add_space(8.0);
                let has = self.screen.is_some() && !self.demo;
                if ui.add_enabled(has, theme::accent_button("Enviar para a tela")).clicked() {
                    if let Some(s) = &self.screen {
                        let frames = if s.animated { screen::gif_frames(&s.frames) } else { vec![screen::still_frame(&s.frames[0])] };
                        let job = Job::Screen { frames, layer: self.screen_layer, delay: self.gif_delay, animated: s.animated };
                        self.write(job, now);
                    }
                }
                theme::hint(ui, "Funciona pelo cabo USB ou pelo Bluetooth (pelo Bluetooth a imagem demora mais para chegar). Pelo receptor 2.4G não funciona nesta versão.");
                ui.separator();
                theme::section_title(ui, "Relógio");
                if ui.button("🕑 Sincronizar data e hora com o computador").clicked() {
                    self.write(Job::Clock, now);
                }
                ui.separator();
                theme::section_title(ui, "Memória da tela");
                if ui.add(theme::danger_button("Apagar todas as imagens da tela")).clicked() {
                    self.confirm = Some(Confirm::Erase);
                }
                theme::hint(ui, "Leva cerca de um minuto. Não desconecte o teclado enquanto isso.");
            }));
        });
    }

    fn tab_settings(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Tempo de resposta das teclas (debounce)");
            theme::hint(ui, "Valores menores respondem mais rápido; aumente se uma tecla registrar dois toques sozinha.");
            ui.horizontal(|ui| {
                ui.add(egui::Slider::new(&mut self.state.debounce, p::DEBOUNCE_RANGE.0..=p::DEBOUNCE_RANGE.1).suffix(" ms"));
                if ui.add(theme::accent_button("Gravar")).clicked() {
                    let v = self.state.debounce;
                    self.write(Job::Debounce(v), now);
                }
            });
        });
        ui.add_space(12.0);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Suspensão (modo sem fio)");
            theme::hint(ui, "Depois desse tempo parado, o teclado apaga a luz; depois do tempo profundo, desliga para poupar bateria.");
            let s = &mut self.state.sleep;
            egui::Grid::new("sleep").num_columns(2).spacing([24.0, 10.0]).show(ui, |ui| {
                ui.label("Bluetooth — suspensão");
                minutes_slider(ui, &mut s.sleep_bt, p::SLEEP_RANGE);
                ui.end_row();
                ui.label("2.4G — suspensão");
                minutes_slider(ui, &mut s.sleep_24, p::SLEEP_RANGE);
                ui.end_row();
                ui.label("Bluetooth — suspensão profunda");
                minutes_slider(ui, &mut s.deep_bt, p::DEEP_RANGE);
                ui.end_row();
                ui.label("2.4G — suspensão profunda");
                minutes_slider(ui, &mut s.deep_24, p::DEEP_RANGE);
                ui.end_row();
            });
            if ui.add(theme::accent_button("Gravar tempos")).clicked() {
                let s = self.state.sleep;
                self.write(Job::Sleep(s), now);
            }
        });
        ui.add_space(12.0);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section_title(ui, "Restaurar padrão de fábrica");
            theme::hint(ui, "Apaga teclas, macros, cores e ajustes de todos os perfis e volta ao que veio de fábrica.");
            if ui.add(theme::danger_button("Restaurar padrão de fábrica")).clicked() {
                self.confirm = Some(Confirm::Reset);
            }
        });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = self.confirm else { return };
        let now = ctx.input(|i| i.time);
        let (title, body, ok) = match c {
            Confirm::Reset => ("Restaurar padrão de fábrica?", "Todas as configurações do teclado serão apagadas. Isso não pode ser desfeito.", "Restaurar"),
            Confirm::Erase => ("Apagar a memória da tela?", "Todas as imagens e animações guardadas na tela serão apagadas.", "Apagar"),
            Confirm::RestoreAll { fn_layer: false } => ("Restaurar todas as teclas?", "Todas as teclas do perfil atual voltam ao padrão.", "Restaurar"),
            Confirm::RestoreAll { fn_layer: true } => ("Restaurar a camada Fn?", "Todas as funções com Fn do perfil atual voltam ao padrão.", "Restaurar"),
        };
        let mut close = false;
        let mut go = false;
        egui::Modal::new(egui::Id::NULL.with("confirm")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new(title).size(18.0).strong());
            ui.add_space(6.0);
            ui.label(body);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.add(theme::danger_button(ok)).clicked() {
                    go = true;
                }
                if ui.button("Cancelar").clicked() {
                    close = true;
                }
            });
        });
        if go {
            match c {
                Confirm::Reset => self.write(Job::Reset, now),
                Confirm::Erase => self.write(Job::Erase, now),
                Confirm::RestoreAll { fn_layer } => {
                    let data = if fn_layer { DEFAULT_FN_MATRIX.to_vec() } else { DEFAULT_MATRIX.to_vec() };
                    if fn_layer {
                        self.state.fn_matrix = data.clone();
                    } else {
                        self.state.matrix = data.clone();
                    }
                    self.write(Job::KeyMatrix { fn_layer, profile: self.profile, data, macros: vec![] }, now);
                }
            }
        }
        if go || close {
            self.confirm = None;
        }
    }
}

impl eframe::App for K86App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.screenshot_logic(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        theme::paint_background(ui.painter(), ui.max_rect());
        egui::Panel::top("top")
            .exact_size(66.0)
            .frame(egui::Frame::new().fill(Color32::from_rgba_premultiplied(255, 255, 255, 150)).inner_margin(egui::Margin::symmetric(10, 4)))
            .show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status")
            .exact_size(34.0)
            .frame(egui::Frame::new().fill(Color32::from_rgba_premultiplied(255, 255, 255, 120)).inner_margin(egui::Margin::symmetric(10, 2)))
            .show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("nav")
            .exact_size(196.0)
            .resizable(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 6)))
            .show(ui, |ui| self.nav(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(egui::Margin { left: 6, right: 18, top: 16, bottom: 12 }))
            .show(ui, |ui| {
                // Foto do fim de uma tela comprida (documentação): --screenshot ... --scroll-end.
                let to_end = self.shot.is_some() && std::env::args().any(|a| a == "--scroll-end");
                egui::ScrollArea::vertical().id_salt("main").auto_shrink([false, false]).show(ui, |ui| {
                    match self.tab {
                        Tab::Device => self.tab_device(ui),
                        Tab::Keys => self.tab_keys(ui, false),
                        Tab::FnLayer => self.tab_keys(ui, true),
                        Tab::Macros => self.tab_macros(ui),
                        Tab::Lighting => self.tab_lighting(ui),
                        Tab::Screen => self.tab_screen(ui),
                        Tab::Settings => self.tab_settings(ui),
                    }
                    if to_end {
                        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    }
                });
            });
        let ctx = ui.ctx().clone();
        self.confirm_dialog(&ctx);
    }
}

/// Autor e endereços mostrados no cartão "Sobre".
const AUTHOR: &str = "Felipe Osmar de Aviz";
const AUTHOR_GITHUB: &str = "https://github.com/felipeosmar";
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub const UDEV_RULE: &str = include_str!("../assets/70-k86-keyboard.rules");

fn rgb_u32(c: [u8; 3]) -> u32 {
    (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}

fn swatch(ui: &mut egui::Ui, c: u32, selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    let col = Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
    ui.painter().circle_filled(rect.center(), 11.0, col);
    let stroke = if selected {
        egui::Stroke::new(2.5, theme::ACCENT_DARK)
    } else {
        egui::Stroke::new(1.0, Color32::from_gray(200))
    };
    ui.painter().circle_stroke(rect.center(), 11.0, stroke);
    resp.clicked()
}

fn hid_combo(ui: &mut egui::Ui, id: &str, v: &mut u8) {
    let text = if *v == 0 { "(nenhuma)".to_string() } else { keys::hid_name(*v) };
    egui::ComboBox::from_id_salt(id).width(130.0).selected_text(text).show_ui(ui, |ui| {
        ui.selectable_value(v, 0, "(nenhuma)");
        for (c, n) in keys::HID_KEYS {
            ui.selectable_value(v, *c, *n);
        }
    });
}

fn key_combo(ui: &mut egui::Ui, id: &str, v: &mut u8, list: &[(u8, &str)]) {
    let text = list.iter().find(|(c, _)| c == v).map(|(_, n)| n.to_string()).unwrap_or_else(|| keys::hid_name(*v));
    egui::ComboBox::from_id_salt(id).width(110.0).selected_text(text).show_ui(ui, |ui| {
        for (c, n) in list {
            ui.selectable_value(v, *c, *n);
        }
    });
}

fn down_combo(ui: &mut egui::Ui, j: usize, down: &mut bool) {
    egui::ComboBox::from_id_salt(format!("dn{j}"))
        .width(100.0)
        .selected_text(if *down { "Pressionar" } else { "Soltar" })
        .show_ui(ui, |ui| {
            ui.selectable_value(down, true, "Pressionar");
            ui.selectable_value(down, false, "Soltar");
        });
}

fn minutes_slider(ui: &mut egui::Ui, secs: &mut u16, range: (u16, u16)) {
    let mut m = (*secs as f32 / 60.0).round() as u16;
    let (lo, hi) = (range.0 / 60, range.1 / 60);
    m = m.clamp(lo, hi);
    if ui.add(egui::Slider::new(&mut m, lo..=hi).suffix(" min")).changed() {
        *secs = m * 60;
    }
}
