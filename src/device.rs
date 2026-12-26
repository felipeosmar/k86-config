//! Trabalhador em segundo plano: toda a conversa com o teclado acontece aqui, fora da janela.

use crate::hid::{self, Keyboard};
use crate::live::{self, LiveMode};
use crate::model::KbState;
use crate::protocol::{self as p, LightSetting, ScreenFrame, SleepTimes, MACRO_LEN};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
pub struct DevInfo {
    pub product: String,
    pub pid: u16,
    pub device_id: Option<u32>,
    pub firmware: Option<u16>,
    pub screen_version: Option<u16>,
    /// Ligado pelo Bluetooth (true) ou pelo cabo USB (false).
    pub bluetooth: bool,
    /// Só a variante yc3121 (id 1168) tem o protocolo conferido; outras ficam em modo leitura.
    pub supported: bool,
}

pub enum Job {
    Connect,
    ReadAll,
    SetProfile(u8),
    Led(LightSetting),
    KeyMatrix { fn_layer: bool, profile: u8, data: Vec<u8>, macros: Vec<(u8, [u8; MACRO_LEN])> },
    UserPic(Vec<u8>),
    Macro(u8, [u8; MACRO_LEN]),
    Debounce(u8),
    Sleep(SleepTimes),
    Reset,
    Screen { frames: Vec<ScreenFrame>, layer: u8, delay: u8, animated: bool },
    Clock,
    Erase,
    /// Grava uma configuração inteira (aberta de um arquivo) no perfil atual.
    WriteAll(Box<KbState>, u8),
    /// Liga (Some) ou desliga (None) o envio contínuo do som ou da cor da tela.
    Live(Option<LiveMode>),
}

pub enum Event {
    Connected(DevInfo),
    NotFound(String),
    Disconnected(String),
    State(Box<KbState>, u8),
    Progress(String, f32),
    Done(String),
    Error(String),
    /// O envio ao vivo mudou: o modo ativo agora (None = parado), uma explicação e se foi falha.
    Live(Option<LiveMode>, String, bool),
}

pub struct Worker {
    pub tx: Sender<Job>,
    pub rx: Receiver<Event>,
}

impl Worker {
    pub fn start(ctx: egui::Context) -> Self {
        let (jtx, jrx) = channel::<Job>();
        let (etx, erx) = channel::<Event>();
        thread::spawn(move || run(jrx, etx, ctx));
        Worker { tx: jtx, rx: erx }
    }
    pub fn send(&self, j: Job) {
        let _ = self.tx.send(j);
    }
}

struct Ctx {
    out: Sender<Event>,
    ui: egui::Context,
}

impl Ctx {
    fn emit(&self, e: Event) {
        let _ = self.out.send(e);
        self.ui.request_repaint();
    }
    fn progress(&self, what: &str, f: f32) {
        self.emit(Event::Progress(what.to_string(), f));
    }
}

fn run(jobs: Receiver<Job>, out: Sender<Event>, ui: egui::Context) {
    let c = Ctx { out, ui };
    let mut api = match hidapi::HidApi::new() {
        Ok(a) => Some(a),
        Err(e) => {
            c.emit(Event::NotFound(format!("Não foi possível iniciar o acesso USB: {e}")));
            None
        }
    };
    let mut kb: Option<Keyboard> = None;
    let mut info = DevInfo::default();
    let mut live: Option<LiveState> = None;
    let mut next_tick = Instant::now();

    loop {
        // Com um modo ao vivo ligado, o trabalhador acorda a cada 20 ms (música) ou 30 ms (tela)
        // para mandar o pacote seguinte; sem ele, só espera pedidos da janela.
        let job = if let Some(l) = live.as_mut() {
            match jobs.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
                Ok(j) => j,
                Err(RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    let wait = match kb.as_ref() {
                        Some(k) => {
                            let _lock = hid::DeviceLock::acquire();
                            l.tick(k)
                        }
                        None => Err("O teclado não está conectado.".to_string()),
                    };
                    match wait {
                        Ok(d) => next_tick = (next_tick + d).max(now),
                        Err(e) => {
                            live = None;
                            c.emit(Event::Live(None, e, true));
                        }
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match jobs.recv() {
                Ok(j) => j,
                Err(_) => break,
            }
        };

        if let Job::Live(mode) = job {
            live = None;
            let Some(mode) = mode else {
                c.emit(Event::Live(None, "Envio ao vivo desligado.".into(), false));
                continue;
            };
            if kb.is_none() {
                c.emit(Event::Live(None, "O teclado não está conectado.".into(), true));
                continue;
            }
            if !info.supported {
                c.emit(Event::Live(None, "Este modelo ainda não tem gravação liberada neste app.".into(), true));
                continue;
            }
            match LiveState::start(mode) {
                Ok(l) => {
                    live = Some(l);
                    next_tick = Instant::now();
                    let msg = match mode {
                        LiveMode::Music => "Enviando o som do computador ao teclado.",
                        LiveMode::Screen => "Enviando a cor da tela ao teclado.",
                    };
                    c.emit(Event::Live(Some(mode), msg.into(), false));
                }
                Err(e) => c.emit(Event::Live(None, e, true)),
            }
            continue;
        }

        if let Job::Connect = job {
            let Some(a) = api.as_mut() else { continue };
            if a.refresh_devices().is_err() {
                continue;
            }
            // Conectar e conferir também conversam com o teclado: um programa por vez.
            let _lock = hid::DeviceLock::acquire();
            if kb.is_some() {
                // Já conectado: confere se continua respondendo.
                let alive = kb.as_ref().map(|k| still_there(Some(&mut *a), k)).unwrap_or(false);
                if alive {
                    continue;
                }
                kb = None;
                if live.take().is_some() {
                    c.emit(Event::Live(None, "Envio ao vivo parado: o teclado saiu.".into(), true));
                }
                c.emit(Event::Disconnected("O teclado foi desconectado.".into()));
            }
            match hid::find(a) {
                None => c.emit(Event::NotFound("Teclado K86 não encontrado. Ligue-o pelo cabo USB ou pelo Bluetooth (pelo receptor 2.4G esta versão ainda não configura o teclado).".into())),
                Some(f) => match Keyboard::open(a, &f) {
                    Err(e) => c.emit(Event::NotFound(permission_hint(&e))),
                    Ok(k) => {
                        info = identify(&k);
                        kb = Some(k);
                        c.emit(Event::Connected(info.clone()));
                    }
                },
            }
            continue;
        }

        let Some(k) = kb.as_ref() else {
            c.emit(Event::Error("O teclado não está conectado.".into()));
            continue;
        };
        if !info.supported && !matches!(job, Job::ReadAll) {
            c.emit(Event::Error("Este modelo ainda não tem gravação liberada neste app.".into()));
            continue;
        }
        // Outro programa (a janela e o servidor MCP, por exemplo) espera este trabalho acabar.
        let _lock = hid::DeviceLock::acquire();
        let result = handle(k, &c, job);
        match result {
            Ok(Some(msg)) => c.emit(Event::Done(msg)),
            Ok(None) => {}
            Err(e) => {
                c.emit(Event::Error(e));
                // Uma falha de comunicação normalmente quer dizer que o teclado saiu.
                if !still_there(api.as_mut(), k) {
                    kb = None;
                    if live.take().is_some() {
                        c.emit(Event::Live(None, "Envio ao vivo parado: o teclado saiu.".into(), true));
                    }
                    c.emit(Event::Disconnected("O teclado foi desconectado.".into()));
                }
            }
        }
    }
}

/// O teclado continua ligado? Pelo cabo, ele tem de responder; pelo Bluetooth ele dorme depois de
/// alguns minutos e responde "dormindo" (0x88) ou nada, então basta continuar pareado e listado.
fn still_there(api: Option<&mut hidapi::HidApi>, k: &Keyboard) -> bool {
    if !k.bluetooth {
        return k.query(&p::simple(&[p::CMD_GET_PROFILE])).is_ok();
    }
    match api {
        Some(a) => {
            let _ = a.refresh_devices();
            a.device_list().any(|d| d.path() == k.path.as_c_str())
        }
        None => true,
    }
}

fn permission_hint(e: &str) -> String {
    if cfg!(target_os = "linux") {
        format!(
            "O teclado foi encontrado, mas o sistema não deu permissão para abri-lo ({e}). \
             Instale a regra de acesso (veja a aba Dispositivo) e reconecte o teclado."
        )
    } else {
        format!("O teclado foi encontrado, mas não foi possível abri-lo: {e}")
    }
}

fn identify(k: &Keyboard) -> DevInfo {
    let device_id = k.query(&p::simple(&[p::CMD_GET_DEVICE_ID])).ok().and_then(|r| p::parse_device_id(&r));
    let firmware = k
        .query(&p::simple(&[p::CMD_GET_REV]))
        .ok()
        .filter(|r| r[0] == p::CMD_GET_REV)
        .map(|r| p::parse_version(&r));
    let screen_version = k
        .query(&p::simple(&[p::CMD_GET_SCREEN_VERSION]))
        .ok()
        .filter(|r| r[0] == p::CMD_GET_SCREEN_VERSION)
        .map(|r| p::parse_version(&r));
    let supported = device_id == Some(p::ID_K86_YC3121) || (device_id.is_none() && k.pid == p::PID_YC3121);
    DevInfo { product: k.product.clone(), pid: k.pid, device_id, firmware, screen_version, bluetooth: k.bluetooth, supported }
}

fn read_all(k: &Keyboard, c: &Ctx) -> Result<(KbState, u8), String> {
    let mut s = KbState::default();
    let steps = 7.0 + p::MAX_MACROS as f32;
    let mut step = 0.0;
    let mut tick = |c: &Ctx, what: &str| {
        step += 1.0;
        c.progress(what, step / steps);
    };
    let r = k.query(&p::simple(&[p::CMD_GET_PROFILE]))?;
    let profile = if r[0] == p::CMD_GET_PROFILE { r[1].min(p::PROFILES - 1) } else { 0 };
    tick(c, "Lendo perfil");
    let r = k.query(&p::simple(&[p::CMD_GET_LED]))?;
    if r[0] == p::CMD_GET_LED {
        if let Some(l) = p::parse_led(&r) {
            s.light = l;
        }
    }
    tick(c, "Lendo iluminação");
    let r = k.query(&p::simple(&[p::CMD_GET_DEBOUNCE]))?;
    if r[0] == p::CMD_GET_DEBOUNCE {
        s.debounce = r[2].clamp(p::DEBOUNCE_RANGE.0, p::DEBOUNCE_RANGE.1);
    }
    let r = k.query(&p::simple(&[p::CMD_GET_SLEEP]))?;
    if r[0] == p::CMD_GET_SLEEP {
        s.sleep = p::parse_sleep(&r);
    }
    tick(c, "Lendo ajustes");
    s.matrix = k.read_pages(p::CMD_GET_KEYMATRIX, profile, 8)?;
    tick(c, "Lendo teclas");
    s.fn_matrix = k.read_pages(p::CMD_GET_FN, profile, 8)?;
    tick(c, "Lendo camada Fn");
    let mut pic = Vec::with_capacity(384);
    for page in 0..6u8 {
        pic.extend_from_slice(&k.query(&p::simple(&[p::CMD_GET_USERPIC, 0, page]))?);
    }
    pic.truncate(p::USERPIC_LEN);
    s.userpic = pic;
    tick(c, "Lendo cores por tecla");
    for i in 0..p::MAX_MACROS {
        let first = k.query(&p::simple(&[p::CMD_GET_MACRO, i as u8, 0]))?;
        // Macro vazia: nenhum evento depois dos 2 bytes de repetição.
        if first[2..6].iter().all(|b| *b == 0) {
            s.macros[i].events.clear();
            s.macros[i].repeat = u16::from_le_bytes([first[0], first[1]]).max(1);
        } else {
            let mut buf = first.to_vec();
            for page in 1..4u8 {
                buf.extend_from_slice(&k.query(&p::simple(&[p::CMD_GET_MACRO, i as u8, page]))?);
            }
            let name = std::mem::take(&mut s.macros[i].name);
            s.macros[i] = p::decode_macro(&buf);
            s.macros[i].name = name;
        }
        tick(c, "Lendo macros");
    }
    Ok((s, profile))
}

fn write_matrix(k: &Keyboard, fn_layer: bool, profile: u8, data: &[u8]) -> Result<(), String> {
    // Nunca grava de volta uma camada com respostas de outros comandos no lugar das teclas.
    if !hid::key_page_ok(data) {
        return Err("As teclas deste perfil estão estragadas (há respostas de outros comandos no lugar delas). \
                    Use “Restaurar todas as teclas” para voltar este perfil ao padrão de fábrica."
            .into());
    }
    let cmd = if fn_layer { p::CMD_SET_FN } else { p::CMD_SET_KEYMATRIX };
    k.write_chunks(&p::matrix_write_packets(cmd, profile, data))
}

fn handle(k: &Keyboard, c: &Ctx, job: Job) -> Result<Option<String>, String> {
    match job {
        Job::Connect | Job::Live(_) => Ok(None),
        Job::ReadAll => {
            let (s, profile) = read_all(k, c)?;
            c.emit(Event::State(Box::new(s), profile));
            Ok(Some("Configuração lida do teclado.".into()))
        }
        Job::SetProfile(pf) => {
            k.write(&p::simple(&[p::CMD_SET_PROFILE, pf]))?;
            let (s, profile) = read_all(k, c)?;
            c.emit(Event::State(Box::new(s), profile));
            Ok(Some(format!("Perfil {} ativado.", pf + 1)))
        }
        Job::Led(l) => {
            k.write(&p::led_packet(&l))?;
            Ok(Some("Iluminação gravada.".into()))
        }
        Job::KeyMatrix { fn_layer, profile, data, macros } => {
            for (idx, m) in macros {
                k.write_chunks(&p::macro_write_packets(idx, &m))?;
            }
            write_matrix(k, fn_layer, profile, &data)?;
            Ok(Some(if fn_layer { "Camada Fn gravada." } else { "Teclas gravadas." }.into()))
        }
        Job::UserPic(colors) => {
            k.write_chunks(&p::userpic_write_packets(&colors))?;
            Ok(Some("Cores por tecla gravadas.".into()))
        }
        Job::Macro(idx, data) => {
            k.write_chunks(&p::macro_write_packets(idx, &data))?;
            Ok(Some(format!("Macro {} gravada.", idx as usize + 1)))
        }
        Job::Debounce(v) => {
            k.write(&p::simple(&[p::CMD_SET_DEBOUNCE, 0, v]))?;
            Ok(Some("Tempo de resposta gravado.".into()))
        }
        Job::Sleep(s) => {
            k.write(&p::sleep_packet(&s))?;
            Ok(Some("Tempos de suspensão gravados.".into()))
        }
        Job::Reset => {
            k.send(&p::simple(&[p::CMD_RESET]))?;
            thread::sleep(Duration::from_secs(4));
            let (s, profile) = read_all(k, c)?;
            c.emit(Event::State(Box::new(s), profile));
            Ok(Some("Teclado restaurado ao padrão de fábrica.".into()))
        }
        Job::Screen { frames, layer, delay, animated } => upload_screen(k, c, frames, layer, delay, animated),
        Job::Clock => {
            let now = chrono::Local::now();
            use chrono::{Datelike, Timelike};
            k.write(&p::clock_packet(
                now.year() as u16,
                now.month() as u8,
                now.day() as u8,
                now.hour() as u8,
                now.minute() as u8,
                now.second() as u8,
            ))?;
            Ok(Some("Data e hora enviadas para a tela.".into()))
        }
        Job::Erase => {
            // Como no original: o teclado confirma na hora e a limpeza continua por ~55 s.
            let r = k.query(&p::simple(&[p::CMD_SCREEN_ERASE]))?;
            if !p::erase_ok(&r) {
                return Err("O teclado não aceitou apagar a memória da tela.".into());
            }
            for i in 0..100 {
                c.progress("Apagando a memória da tela (cerca de 1 minuto)…", i as f32 / 100.0);
                thread::sleep(Duration::from_millis(550));
            }
            Ok(Some("Memória da tela apagada.".into()))
        }
        Job::WriteAll(s, profile) => {
            let total = 5.0 + s.macros.len() as f32;
            let mut n = 0.0;
            let mut tick = |what: &str| {
                n += 1.0;
                c.progress(what, n / total);
            };
            for (i, m) in s.macros.iter().enumerate() {
                if let Some(buf) = p::encode_macro(m) {
                    k.write_chunks(&p::macro_write_packets(i as u8, &buf))?;
                }
                tick("Gravando macros");
            }
            write_matrix(k, false, profile, &s.matrix)?;
            tick("Gravando teclas");
            write_matrix(k, true, profile, &s.fn_matrix)?;
            tick("Gravando camada Fn");
            k.write_chunks(&p::userpic_write_packets(&s.userpic))?;
            tick("Gravando cores por tecla");
            k.write(&p::led_packet(&s.light))?;
            k.write(&p::simple(&[p::CMD_SET_DEBOUNCE, 0, s.debounce]))?;
            k.write(&p::sleep_packet(&s.sleep))?;
            tick("Gravando ajustes");
            Ok(Some("Configuração do arquivo gravada no teclado.".into()))
        }
    }
}

fn upload_screen(
    k: &Keyboard,
    c: &Ctx,
    frames: Vec<ScreenFrame>,
    layer: u8,
    delay: u8,
    animated: bool,
) -> Result<Option<String>, String> {
    if frames.is_empty() {
        return Err("Nenhuma imagem para enviar.".into());
    }
    let n = frames.len() as u8;
    let (first_current, frame_num, frame_delay) = if animated { (0u8, n, delay) } else { (layer, 1u8, 0u8) };
    c.progress("Preparando a tela…", 0.0);
    let prep = p::screen_prepare_packet(first_current, frame_num, frame_delay, &frames[0]);
    let mut ok = false;
    for _ in 0..11 {
        k.send(&prep)?;
        thread::sleep(Duration::from_millis(100));
        let r = k.read()?;
        if r[0] == p::CMD_SCREEN_PREPARE && r[1] == 1 {
            ok = true;
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    thread::sleep(Duration::from_millis(100));
    if !ok {
        return Err("A tela não aceitou a imagem. Tente de novo; se continuar, ligue o teclado pelo cabo USB e envie outra vez.".into());
    }
    let total: usize = frames.iter().map(|f| f.data.len().div_ceil(56)).sum();
    let mut sent = 0usize;
    for (i, f) in frames.iter().enumerate() {
        let current = if animated { i as u8 } else { layer };
        for pkt in p::screen_data_packets(current, frame_num, frame_delay, &f.data) {
            thread::sleep(Duration::from_millis(1));
            k.send_fast(&pkt)?;
            sent += 1;
            if sent % 32 == 0 {
                c.progress("Enviando imagem para a tela…", sent as f32 / total as f32);
            }
        }
    }
    c.progress("Enviando imagem para a tela…", 1.0);
    Ok(Some(if animated { "Animação enviada para a tela." } else { "Imagem enviada para a tela." }.into()))
}

/// Estado do envio ao vivo (o que o original faz nas linhas de execução sub_4f5330 e sub_4f5170).
enum LiveState {
    Music { tap: live::AudioTap, bands: live::MusicBands },
    Screen { failures: u32 },
}

impl LiveState {
    fn start(mode: LiveMode) -> Result<Self, String> {
        match mode {
            LiveMode::Music => {
                let tap = live::AudioTap::start().map_err(|e| format!("Não foi possível escutar o som do computador: {e}"))?;
                Ok(LiveState::Music { tap, bands: live::MusicBands::default() })
            }
            LiveMode::Screen => {
                // Confere já de início se a tela pode ser lida, para avisar na hora.
                live::grab_screen().map_err(|e| format!("Não foi possível ler a tela: {e}"))?;
                Ok(LiveState::Screen { failures: 0 })
            }
        }
    }

    /// Manda um pacote e diz quanto esperar até o próximo.
    fn tick(&mut self, k: &Keyboard) -> Result<Duration, String> {
        match self {
            LiveState::Music { tap, bands } => {
                let levels = bands.update(&tap.last_samples());
                k.send_fast(&live::audio_packet(&levels)).map_err(|e| format!("Envio ao vivo parado: {e}"))?;
                Ok(live::MUSIC_INTERVAL)
            }
            LiveState::Screen { failures } => match live::grab_screen() {
                Ok((px, w, h)) => {
                    *failures = 0;
                    if let Some(rgb) = live::screen_color(&px, w, h) {
                        k.send_fast(&live::screen_packet(rgb)).map_err(|e| format!("Envio ao vivo parado: {e}"))?;
                    }
                    Ok(live::SCREEN_INTERVAL)
                }
                Err(e) => {
                    // O original tenta de novo depois de 300 ms (sub_5af170); aqui desiste após 10 falhas seguidas.
                    *failures += 1;
                    if *failures >= 10 {
                        return Err(format!("Envio ao vivo parado: não foi possível ler a tela ({e})."));
                    }
                    Ok(live::SCREEN_RETRY)
                }
            },
        }
    }
}
