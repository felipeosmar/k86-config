//! Servidor MCP (Model Context Protocol) por entrada/saída padrão: `k86-config --mcp`.
//!
//! Deixa qualquer agente de IA que fale MCP usar as funções do app: ler a configuração, trocar
//! perfil, luz, teclas, camada Fn, macros, cores por tecla, ajustes, tela (imagem/GIF, relógio,
//! apagar), envio ao vivo (som/cor da tela), arquivos de configuração e restauração de fábrica.
//! Usa o mesmo trabalhador da janela (`device::Worker`), então os pacotes e as pausas são os mesmos.
//!
//! Formato: JSON-RPC 2.0, uma mensagem por linha (especificação MCP, transporte "stdio").
//! Só respostas vão para a saída padrão; avisos vão para a saída de erro.

use crate::device::{DevInfo, Event, Job, Worker};
use crate::keys;
use crate::layout_data::{DEFAULT_FN_MATRIX, DEFAULT_MATRIX, LAYOUT};
use crate::live::{self, LiveMode};
use crate::model::{self, KbState};
use crate::protocol::{self as p, KeyAction, LightSetting, MacroEvent, MacroMode};
use crate::screen;
use serde_json::{json, Map, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Versões do protocolo MCP que este servidor entende (a primeira é a preferida).
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
/// Uma leitura do teclado mais velha que isto é refeita antes de gravar uma camada inteira.
const CACHE_MAX_AGE: Duration = Duration::from_secs(30);
const T_CONNECT: Duration = Duration::from_secs(15);
const T_READ: Duration = Duration::from_secs(120);
const T_WRITE: Duration = Duration::from_secs(90);
const T_SCREEN: Duration = Duration::from_secs(900);

const INSTRUCTIONS: &str = "Configura o teclado K86 (89 teclas, tela e botão giratório) ligado pelo cabo USB ou pelo Bluetooth. \
Comece com keyboard_status e read_config. Teclas e cores por tecla são identificadas pelo rótulo (\"Esc\", \"Q\", \"1!\", \"Vol+\") \
ou pelo código (\"KeyQ\"; obrigatório para Ctrl, Shift e Alt, que existem dos dois lados); list_keys e list_key_actions mostram os nomes aceitos. Cada ferramenta de gravação muda o teclado na hora. \
factory_reset, screen_erase e restore_default_keys só rodam com confirm: true. O envio ao vivo (live_start) para quando este servidor fecha.";

pub fn serve() {
    let mut srv = Server::default();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(resp) = srv.handle_line(&line) {
            if writeln!(out, "{resp}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
    srv.shutdown();
}

#[derive(Default)]
pub struct Server {
    worker: Option<Worker>,
    info: Option<DevInfo>,
    cache: Option<(KbState, u8, Instant)>,
    live: Option<LiveMode>,
    /// Avisos que chegaram fora de hora (por exemplo, o envio ao vivo parou sozinho).
    notes: Vec<String>,
    /// Trabalhos cuja espera acabou antes do fim: o "pronto" ou a falha deles chega depois e não
    /// pode virar a resposta do pedido seguinte.
    late: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum Want {
    Connect,
    Done,
    Live,
}

type R = Result<Value, String>;

impl Server {
    /// Trata uma linha JSON-RPC; devolve a resposta (nada para notificações).
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return Some(rpc_error(Value::Null, -32700, &format!("JSON inválido: {e}")).to_string()),
        };
        if msg.is_array() {
            return Some(rpc_error(Value::Null, -32600, "lotes (arrays) não são aceitos").to_string());
        }
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let id = id?; // notificação (ou resposta do cliente): não responde
        if method.is_empty() {
            return Some(rpc_error(id, -32600, "falta o campo method").to_string());
        }
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                let args = match params.get("arguments") {
                    None | Some(Value::Null) => json!({}),
                    Some(a) => a.clone(),
                };
                Ok(self.call_tool(&name, &args))
            }
            _ => Err((-32601, format!("método desconhecido: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }).to_string(),
            Err((code, m)) => rpc_error(id, code, &m).to_string(),
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
        let version = PROTOCOL_VERSIONS.iter().find(|v| **v == asked).copied().unwrap_or(PROTOCOL_VERSIONS[0]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "k86-config", "title": "Configurador K86", "version": env!("CARGO_PKG_VERSION") },
            "instructions": INSTRUCTIONS,
        })
    }

    fn call_tool(&mut self, name: &str, args: &Value) -> Value {
        if !args.is_object() {
            return tool_result(Err("os argumentos têm de ser um objeto JSON".into()));
        }
        let r = match name {
            "keyboard_status" => self.keyboard_status(),
            "read_config" => self.read_config(args),
            "set_profile" => self.set_profile(args),
            "list_lighting_effects" => Ok(list_effects()),
            "set_lighting" => self.set_lighting(args),
            "list_keys" => self.list_keys(args),
            "list_key_actions" => Ok(list_key_actions()),
            "set_key" => self.set_key(args),
            "restore_default_keys" => self.restore_default_keys(args),
            "set_macro" => self.set_macro(args),
            "set_key_colors" => self.set_key_colors(args),
            "set_debounce" => self.set_debounce(args),
            "set_sleep_times" => self.set_sleep_times(args),
            "screen_upload" => self.screen_upload(args),
            "screen_sync_clock" => self.simple_job(Job::Clock, T_WRITE),
            "screen_erase" => self.confirmed(args, "apaga todas as imagens guardadas na tela")
                .and_then(|_| self.simple_job(Job::Erase, T_READ)),
            "live_start" => self.live_start(args),
            "live_stop" => self.live_stop(),
            "save_config_file" => self.save_config_file(args),
            "load_config_file" => self.load_config_file(args),
            "factory_reset" => self.factory_reset(args),
            _ => Err(format!("ferramenta desconhecida: {name}")),
        };
        let mut r = r;
        if !self.notes.is_empty() {
            let notes = std::mem::take(&mut self.notes);
            r = r.map(|mut v| {
                if let Value::Object(o) = &mut v {
                    o.insert("avisos".into(), json!(notes));
                }
                v
            });
        }
        tool_result(r)
    }

    /// Para o envio ao vivo e fecha o trabalhador (o teclado não fica com pacotes pela metade).
    pub fn shutdown(&mut self) {
        if self.live.is_some() {
            if let Some(w) = &self.worker {
                w.send(Job::Live(None));
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        self.worker = None;
    }

    // ------------------------------------------------------------ conversa com o trabalhador

    fn worker(&mut self) -> &Worker {
        self.worker.get_or_insert_with(|| Worker::start(egui::Context::default()))
    }

    /// Trata um aviso do trabalhador; devolve a resposta quando é o que se espera.
    fn on_event(&mut self, e: Event, want: Option<Want>) -> Option<Result<String, String>> {
        match e {
            Event::Connected(i) => {
                self.info = Some(i);
                if want == Some(Want::Connect) {
                    return Some(Ok("conectado".into()));
                }
            }
            Event::NotFound(m) => {
                self.info = None;
                if want == Some(Want::Connect) {
                    return Some(Err(m));
                }
            }
            Event::Disconnected(m) => {
                self.info = None;
                self.cache = None;
                self.live = None;
                self.notes.push(m);
            }
            Event::State(s, profile) => {
                let mut s = *s;
                model::apply_macro_names(&mut s, &model::load_macro_names());
                self.cache = Some((s, profile, Instant::now()));
            }
            Event::Progress(..) => {}
            Event::Done(m) if self.late > 0 => {
                self.late -= 1;
                self.notes.push(format!("Um pedido anterior terminou depois: {m}"));
            }
            Event::Error(m) if self.late > 0 => {
                self.late -= 1;
                self.notes.push(format!("Um pedido anterior falhou depois: {m}"));
            }
            Event::Done(m) => {
                if want == Some(Want::Done) {
                    return Some(Ok(m));
                }
            }
            Event::Error(m) => {
                if want == Some(Want::Done) {
                    return Some(Err(m));
                }
                self.notes.push(m);
            }
            Event::Live(mode, m, failed) => {
                self.live = mode;
                if want == Some(Want::Live) {
                    return Some(if failed { Err(m) } else { Ok(m) });
                }
                if failed {
                    self.notes.push(m);
                }
            }
        }
        None
    }

    fn drain(&mut self) {
        let Some(w) = &self.worker else { return };
        let pending: Vec<Event> = w.rx.try_iter().collect();
        for e in pending {
            self.on_event(e, None);
        }
    }

    fn wait(&mut self, want: Want, timeout: Duration) -> Result<String, String> {
        let end = Instant::now() + timeout;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let e = match self.worker().rx.recv_timeout(left) {
                Ok(e) if !left.is_zero() => e,
                _ => {
                    if want == Want::Done {
                        self.late += 1;
                    }
                    return Err("O teclado demorou demais para responder (o pedido pode terminar sozinho depois).".into());
                }
            };
            if let Some(r) = self.on_event(e, Some(want)) {
                return r;
            }
        }
    }

    fn ensure_connected(&mut self) -> Result<DevInfo, String> {
        self.drain();
        if self.info.is_none() {
            self.worker().send(Job::Connect);
            self.wait(Want::Connect, T_CONNECT)?;
        }
        self.info.clone().ok_or_else(|| "O teclado não está conectado.".to_string())
    }

    fn ensure_writable(&mut self) -> Result<DevInfo, String> {
        let i = self.ensure_connected()?;
        if !i.supported {
            return Err("Este modelo ainda não tem gravação liberada neste app (só leitura).".into());
        }
        Ok(i)
    }

    /// Envia um trabalho e espera "pronto"; numa falha que derrubou a conexão, tenta conectar de novo.
    fn run_job(&mut self, job: Job, timeout: Duration) -> Result<String, String> {
        self.worker().send(job);
        let r = self.wait(Want::Done, timeout);
        if r.is_err() {
            std::thread::sleep(Duration::from_millis(50));
            self.drain();
        }
        r
    }

    fn simple_job(&mut self, job: Job, timeout: Duration) -> R {
        self.ensure_writable()?;
        let m = self.run_job(job, timeout)?;
        Ok(json!({ "ok": true, "mensagem": m }))
    }

    /// Configuração atual: a lida há pouco, ou uma leitura nova.
    fn state(&mut self, max_age: Duration) -> Result<(KbState, u8), String> {
        self.ensure_connected()?;
        if let Some((s, pf, t)) = &self.cache {
            if t.elapsed() <= max_age {
                return Ok((s.clone(), *pf));
            }
        }
        self.run_job(Job::ReadAll, T_READ)?;
        self.cache.as_ref().map(|(s, pf, _)| (s.clone(), *pf)).ok_or_else(|| "A leitura não trouxe a configuração.".into())
    }

    /// Guarda o resultado de uma gravação sem renovar a hora da leitura: mudanças feitas no próprio
    /// teclado (teclas Fn) só aparecem numa leitura nova.
    fn remember(&mut self, s: KbState, profile: u8) {
        let t = self.cache.as_ref().map(|c| c.2).unwrap_or_else(Instant::now);
        self.cache = Some((s, profile, t));
    }

    fn confirmed(&self, args: &Value, what: &str) -> Result<(), String> {
        if args.get("confirm").and_then(Value::as_bool) == Some(true) {
            Ok(())
        } else {
            Err(format!("Esta ação {what} e não pode ser desfeita. Peça a confirmação da pessoa e chame de novo com confirm: true."))
        }
    }

    // ------------------------------------------------------------ ferramentas

    fn keyboard_status(&mut self) -> R {
        // Já conectado: confere se continua lá (o trabalhador só avisa quando mudou algo).
        self.drain();
        if self.info.is_some() {
            self.worker().send(Job::Connect);
            let end = Instant::now() + Duration::from_millis(1500);
            while let Ok(e) = self.worker().rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                if matches!(e, Event::Connected(_) | Event::NotFound(_)) {
                    self.on_event(e, None);
                    break;
                }
                self.on_event(e, None);
            }
        }
        let i = match self.ensure_connected() {
            Ok(i) => i,
            Err(m) => return Ok(json!({ "conectado": false, "mensagem": m })),
        };
        let mut v = json!({
            "conectado": true,
            "conexao": if i.bluetooth { "Bluetooth" } else { "cabo USB" },
            "modelo": i.product,
            "identificacao": i.device_id,
            "vid_pid": format!("{:04X}:{:04X}", p::VID, i.pid),
            "firmware_teclado": i.firmware.map(p::version_text),
            "firmware_tela": i.screen_version.map(p::version_text),
            "gravacao_liberada": i.supported,
            "envio_ao_vivo": live_name(self.live),
        });
        if let Some((_, pf, _)) = &self.cache {
            v["perfil_ativo"] = json!(pf + 1);
        }
        Ok(v)
    }

    fn read_config(&mut self, args: &Value) -> R {
        let (s, pf) = self.state(Duration::ZERO)?;
        let keys = args.get("include_keys").and_then(Value::as_bool).unwrap_or(true);
        let mut v = describe_state(&s, pf, keys);
        if !crate::hid::key_page_ok(&s.matrix) || !crate::hid::key_page_ok(&s.fn_matrix) {
            v["aviso"] = json!(format!(
                "As teclas do perfil {} estão estragadas (dados de outros comandos no lugar delas). \
                 Pergunte à pessoa e use restore_default_keys na camada afetada.",
                pf + 1
            ));
        } else if s.matrix.iter().all(|b| *b == 0) {
            v["aviso"] = json!(format!(
                "Todas as teclas do perfil {} estão desativadas: o teclado não digita nada nele. \
                 Pergunte à pessoa antes de usar restore_default_keys.",
                pf + 1
            ));
        }
        Ok(v)
    }

    fn set_profile(&mut self, args: &Value) -> R {
        let n = int_arg(args, "profile", 1, p::PROFILES as i64)? as u8;
        self.ensure_writable()?;
        let m = self.run_job(Job::SetProfile(n - 1), T_READ)?;
        Ok(json!({ "ok": true, "mensagem": m, "perfil_ativo": n }))
    }

    fn set_lighting(&mut self, args: &Value) -> R {
        self.ensure_writable()?;
        let (mut s, pf) = self.state(CACHE_MAX_AGE)?;
        let mut l: LightSetting = s.light;
        if let Some(e) = args.get("effect") {
            let eff = find_effect(e)?;
            if eff.id != l.effect {
                l.option = 0;
            }
            l.effect = eff.id;
        }
        let eff = p::effect_by_id(l.effect);
        if let Some(o) = args.get("option") {
            let opts = eff.map(|e| e.options).unwrap_or(&[]);
            l.option = match o {
                Value::Number(_) => {
                    let i = o.as_i64().unwrap_or(-1);
                    if i < 1 || i as usize > opts.len() {
                        return Err(format!("option vai de 1 a {} para este efeito (opções: {}).", opts.len(), opts.join(", ")));
                    }
                    (i - 1) as u8
                }
                Value::String(t) => match t.trim().parse::<usize>() {
                    Ok(i) if (1..=opts.len()).contains(&i) => (i - 1) as u8,
                    Ok(_) => return Err(format!("option vai de 1 a {} para este efeito (opções: {}).", opts.len(), opts.join(", "))),
                    Err(_) => pick(opts.iter().map(|n| (*n, ())), t, "opção")?.0 as u8,
                },
                _ => return Err("option deve ser um número ou o nome da opção.".into()),
            };
        }
        if args.get("brightness").is_some() {
            l.brightness = int_arg(args, "brightness", 0, p::MAX_BRIGHT as i64)? as u8;
        }
        if args.get("speed").is_some() {
            l.speed = int_arg(args, "speed", 0, p::MAX_SPEED as i64)? as u8;
        }
        if let Some(c) = args.get("color") {
            l.rgb = parse_color(c)?;
            if args.get("colorful").is_none() {
                l.colorful = false;
            }
        }
        if let Some(b) = args.get("colorful") {
            l.colorful = b.as_bool().ok_or("colorful deve ser true ou false.")?;
        }
        // Como a janela: trocar para um efeito que não é do envio ao vivo em andamento para o envio.
        if self.live.is_some() && live::mode_for_effect(l.effect) != self.live {
            self.worker().send(Job::Live(None));
            let _ = self.wait(Want::Live, T_CONNECT);
        }
        let m = self.run_job(Job::Led(l), T_WRITE)?;
        s.light = l;
        self.remember(s, pf);
        let mut v = json!({ "ok": true, "mensagem": m, "iluminacao": describe_light(&l) });
        if let Some(mode) = live::mode_for_effect(l.effect) {
            if self.live != Some(mode) {
                v["observacao"] = json!(format!(
                    "Este efeito só acende com o envio ao vivo: chame live_start com mode \"{}\".",
                    if mode == LiveMode::Music { "music" } else { "screen" }
                ));
            }
        }
        Ok(v)
    }

    fn list_keys(&mut self, args: &Value) -> R {
        let fn_layer = layer_arg(args)?;
        let (s, _) = self.state(CACHE_MAX_AGE)?;
        let keys: Vec<Value> = LAYOUT
            .iter()
            .map(|k| json!({ "tecla": k.label, "codigo": k.code, "acao": keys::describe(s.key(fn_layer, k.index)) }))
            .collect();
        Ok(json!({ "camada": if fn_layer { "fn" } else { "main" }, "teclas": keys }))
    }

    fn set_key(&mut self, args: &Value) -> R {
        let fn_layer = layer_arg(args)?;
        let key = find_key(args.get("key").and_then(Value::as_str).ok_or("Falta key (o rótulo da tecla, ex.: \"Q\").")?)?;
        let action = args.get("action").ok_or("Falta action (veja list_key_actions).")?;
        self.ensure_writable()?;
        let (mut s, pf) = self.state(CACHE_MAX_AGE)?;
        let bytes = parse_action(action, fn_layer, key.index)?;
        s.set_key(fn_layer, key.index, bytes);
        let mut macros = Vec::new();
        if let KeyAction::Macro { index, .. } = KeyAction::from_bytes(bytes) {
            let m = &s.macros[index as usize];
            if !m.events.is_empty() {
                if let Some(buf) = p::encode_macro(m) {
                    macros.push((index, buf));
                }
            }
        }
        let data = if fn_layer { s.fn_matrix.clone() } else { s.matrix.clone() };
        let m = self.run_job(Job::KeyMatrix { fn_layer, profile: pf, data, macros }, T_WRITE)?;
        self.remember(s, pf);
        Ok(json!({ "ok": true, "mensagem": m, "tecla": key_name(key), "perfil": pf + 1, "nova_acao": keys::describe(bytes) }))
    }

    fn restore_default_keys(&mut self, args: &Value) -> R {
        let fn_layer = layer_arg(args)?;
        self.confirmed(args, "volta todas as teclas desta camada ao padrão de fábrica")?;
        self.ensure_writable()?;
        let (mut s, pf) = self.state(CACHE_MAX_AGE)?;
        let data = if fn_layer { DEFAULT_FN_MATRIX.to_vec() } else { DEFAULT_MATRIX.to_vec() };
        if fn_layer {
            s.fn_matrix = data.clone();
        } else {
            s.matrix = data.clone();
        }
        let m = self.run_job(Job::KeyMatrix { fn_layer, profile: pf, data, macros: vec![] }, T_WRITE)?;
        self.remember(s, pf);
        Ok(json!({ "ok": true, "mensagem": m }))
    }

    fn set_macro(&mut self, args: &Value) -> R {
        let n = int_arg(args, "macro", 1, p::MAX_MACROS as i64)? as usize;
        self.ensure_writable()?;
        let (mut s, pf) = self.state(CACHE_MAX_AGE)?;
        let mut mac = s.macros[n - 1].clone();
        if let Some(name) = args.get("name").and_then(Value::as_str) {
            mac.name = if name.trim().is_empty() { model::default_macro_name(n - 1) } else { name.to_string() };
        }
        if args.get("repeat").is_some() {
            mac.repeat = int_arg(args, "repeat", 1, u16::MAX as i64)? as u16;
        }
        if let Some(t) = args.get("text").and_then(Value::as_str) {
            let delay = args.get("delay_ms").and_then(Value::as_u64).unwrap_or(20).clamp(1, 65535) as u16;
            mac.events = text_events(t, delay)?;
        } else if let Some(evs) = args.get("events") {
            mac.events = parse_events(evs)?;
        }
        let buf = p::encode_macro(&mac).ok_or_else(|| {
            format!("A macro ficou grande demais: usa {} bytes e o teclado guarda {}.", p::macro_size(&mac), p::MACRO_LEN)
        })?;
        s.macros[n - 1] = mac.clone();
        model::save_macro_names(&s);
        let m = self.run_job(Job::Macro((n - 1) as u8, buf), T_WRITE)?;
        self.remember(s, pf);
        Ok(json!({
            "ok": true,
            "mensagem": m,
            "macro": describe_macro(n - 1, &mac),
            "observacao": "Para usar a macro, ligue-a a uma tecla com set_key e action {\"type\":\"macro\",\"macro\":N}.",
        }))
    }

    fn set_key_colors(&mut self, args: &Value) -> R {
        self.ensure_writable()?;
        let (mut s, pf) = self.state(CACHE_MAX_AGE)?;
        let mut touched = 0;
        if args.get("clear").and_then(Value::as_bool) == Some(true) {
            s.userpic.iter_mut().for_each(|b| *b = 0);
            touched += 1;
        }
        if let Some(c) = args.get("all") {
            let c = rgb_bytes(parse_color(c)?);
            for k in LAYOUT {
                s.set_key_color(k.index, c);
            }
            touched += 1;
        }
        if let Some(map) = args.get("colors") {
            let map = map.as_object().ok_or("colors deve ser um objeto {\"rótulo da tecla\": \"#RRGGBB\"}.")?;
            for (k, c) in map {
                let key = find_key(k)?;
                s.set_key_color(key.index, rgb_bytes(parse_color(c)?));
                touched += 1;
            }
        }
        if touched == 0 {
            return Err("Diga as cores: colors, all ou clear.".into());
        }
        let m = self.run_job(Job::UserPic(s.userpic.clone()), T_WRITE)?;
        let custom = s.light.effect == p::EFFECT_CUSTOM;
        self.remember(s, pf);
        let mut v = json!({ "ok": true, "mensagem": m });
        if !custom {
            v["observacao"] = json!("As cores por tecla aparecem com o efeito \"Personalizado\" (set_lighting effect 13).");
        }
        Ok(v)
    }

    fn set_debounce(&mut self, args: &Value) -> R {
        let v = int_arg(args, "ms", p::DEBOUNCE_RANGE.0 as i64, p::DEBOUNCE_RANGE.1 as i64)? as u8;
        self.ensure_writable()?;
        let m = self.run_job(Job::Debounce(v), T_WRITE)?;
        if let Some((s, pf, _)) = self.cache.take() {
            let mut s = s;
            s.debounce = v;
            self.remember(s, pf);
        }
        Ok(json!({ "ok": true, "mensagem": m, "debounce_ms": v }))
    }

    fn set_sleep_times(&mut self, args: &Value) -> R {
        self.ensure_writable()?;
        let (mut s, pf) = self.state(CACHE_MAX_AGE)?;
        let mut t = s.sleep;
        let mut any = false;
        for (name, slot, range) in [
            ("sleep_bt", &mut t.sleep_bt, p::SLEEP_RANGE),
            ("sleep_24", &mut t.sleep_24, p::SLEEP_RANGE),
            ("deep_bt", &mut t.deep_bt, p::DEEP_RANGE),
            ("deep_24", &mut t.deep_24, p::DEEP_RANGE),
        ] {
            if args.get(name).is_some() {
                *slot = int_arg(args, name, range.0 as i64, range.1 as i64)? as u16;
                any = true;
            }
        }
        if !any {
            return Err("Diga ao menos um tempo: sleep_bt, sleep_24, deep_bt ou deep_24 (em segundos).".into());
        }
        let m = self.run_job(Job::Sleep(t), T_WRITE)?;
        s.sleep = t;
        self.remember(s, pf);
        Ok(json!({ "ok": true, "mensagem": m, "suspensao_s": t }))
    }

    fn screen_upload(&mut self, args: &Value) -> R {
        let path = PathBuf::from(args.get("path").and_then(Value::as_str).ok_or("Falta path (caminho completo da imagem ou GIF).")?);
        let loaded = screen::load(&path).map_err(|e| format!("Não foi possível abrir a imagem: {e}"))?;
        let layer = if args.get("position").is_some() {
            int_arg(args, "position", 1, p::SCREEN_LAYERS as i64)? as u8 - 1
        } else {
            0
        };
        let delay = if args.get("frame_delay").is_some() {
            int_arg(args, "frame_delay", 0, 255)? as u8
        } else {
            p::GIF_DEFAULT_DELAY
        };
        self.ensure_writable()?;
        let frames = if loaded.animated {
            screen::gif_frames(&loaded.frames)
        } else {
            vec![screen::still_frame(&loaded.frames[0])]
        };
        let n = frames.len();
        let m = self.run_job(Job::Screen { frames, layer, delay, animated: loaded.animated }, T_SCREEN)?;
        let mut v = json!({ "ok": true, "mensagem": m, "quadros": n });
        if !loaded.animated {
            v["posicao"] = json!(layer + 1);
        }
        if loaded.truncated {
            v["observacao"] = json!(format!("O GIF foi cortado nos primeiros {} quadros.", p::GIF_MAX_FRAMES));
        }
        Ok(v)
    }

    fn live_start(&mut self, args: &Value) -> R {
        let mode = match args.get("mode").and_then(Value::as_str) {
            Some("music") => LiveMode::Music,
            Some("screen") => LiveMode::Screen,
            _ => return Err("mode deve ser \"music\" (som do computador) ou \"screen\" (cor da tela).".into()),
        };
        self.ensure_writable()?;
        let (mut s, pf) = self.state(CACHE_MAX_AGE)?;
        let mut note = None;
        if live::mode_for_effect(s.light.effect) != Some(mode) {
            // O teclado só mostra o envio com o efeito certo: liga-o primeiro, como a pessoa faria.
            let mut l = s.light;
            l.effect = if mode == LiveMode::Music { p::EFFECT_MUSIC } else { p::EFFECT_SCREEN };
            l.option = 0;
            self.run_job(Job::Led(l), T_WRITE)?;
            s.light = l;
            self.remember(s, pf);
            note = Some(format!("Efeito de luz trocado para \"{}\".", p::effect_name(l.effect)));
        }
        self.worker().send(Job::Live(Some(mode)));
        let m = self.wait(Want::Live, T_CONNECT)?;
        let mut v = json!({ "ok": true, "mensagem": m, "observacao_envio": "O envio continua enquanto este servidor MCP estiver aberto." });
        if let Some(n) = note {
            v["observacao"] = json!(n);
        }
        Ok(v)
    }

    fn live_stop(&mut self) -> R {
        self.drain();
        if self.live.is_none() {
            return Ok(json!({ "ok": true, "mensagem": "Nenhum envio ao vivo estava ligado." }));
        }
        self.worker().send(Job::Live(None));
        let m = self.wait(Want::Live, T_CONNECT)?;
        Ok(json!({ "ok": true, "mensagem": m }))
    }

    fn save_config_file(&mut self, args: &Value) -> R {
        let path = PathBuf::from(args.get("path").and_then(Value::as_str).ok_or("Falta path (caminho completo do arquivo .json).")?);
        if path.exists() && args.get("overwrite").and_then(Value::as_bool) != Some(true) {
            return Err("O arquivo já existe. Chame de novo com overwrite: true para substituí-lo.".into());
        }
        let (s, pf) = self.state(Duration::ZERO)?;
        model::save_file(&path, &s)?;
        Ok(json!({ "ok": true, "mensagem": format!("Configuração do perfil {} salva em {}.", pf + 1, path.display()) }))
    }

    fn load_config_file(&mut self, args: &Value) -> R {
        let path = PathBuf::from(args.get("path").and_then(Value::as_str).ok_or("Falta path (caminho completo do arquivo .json).")?);
        let s = model::load_file(&path)?;
        self.ensure_writable()?;
        let (_, pf) = self.state(CACHE_MAX_AGE)?;
        let m = self.run_job(Job::WriteAll(Box::new(s.clone()), pf), T_SCREEN)?;
        model::save_macro_names(&s);
        self.remember(s, pf);
        Ok(json!({ "ok": true, "mensagem": m, "perfil": pf + 1 }))
    }

    fn factory_reset(&mut self, args: &Value) -> R {
        self.confirmed(args, "volta o teclado inteiro (teclas, luz, macros e ajustes) ao padrão de fábrica")?;
        self.ensure_writable()?;
        let m = self.run_job(Job::Reset, T_READ)?;
        Ok(json!({ "ok": true, "mensagem": m }))
    }
}

// ---------------------------------------------------------------- respostas

fn rpc_error(id: Value, code: i64, msg: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } })
}

fn tool_result(r: R) -> Value {
    match r {
        Ok(v) => {
            let text = if let Value::String(s) = &v { s.clone() } else { serde_json::to_string_pretty(&v).unwrap_or_default() };
            json!({ "content": [{ "type": "text", "text": text }], "isError": false })
        }
        Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
    }
}

// ---------------------------------------------------------------- lista de ferramentas

fn tool(name: &str, title: &str, desc: &str, props: Value, required: &[&str], read_only: bool, destructive: bool) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": desc,
        "inputSchema": { "type": "object", "properties": props, "required": required },
        "annotations": { "readOnlyHint": read_only, "destructiveHint": destructive, "openWorldHint": false },
    })
}

fn layer_prop() -> Value {
    json!({ "type": "string", "enum": ["main", "fn"], "description": "Camada: main (normal) ou fn (com a tecla Fn segurada). Padrão: main." })
}

fn color_prop(what: &str) -> Value {
    json!({ "type": "string", "description": format!("{what} em #RRGGBB (ex.: \"#FF8000\").") })
}

pub fn tools() -> Vec<Value> {
    let confirm = json!({ "type": "boolean", "description": "Tem de ser true (peça à pessoa antes)." });
    vec![
        tool("keyboard_status", "Estado do teclado",
            "Conecta ao teclado K86 (cabo USB ou Bluetooth) e mostra modelo, conexão, firmware e se o envio ao vivo está ligado.",
            json!({}), &[], true, false),
        tool("read_config", "Ler a configuração",
            "Lê tudo do teclado: perfil ativo, iluminação, tempo de resposta, suspensão, macros e (opcional) a ação de cada tecla nas duas camadas.",
            json!({ "include_keys": { "type": "boolean", "description": "Incluir a lista de teclas (padrão true)." } }), &[], true, false),
        tool("set_profile", "Trocar perfil", "Ativa um dos 3 perfis do teclado (cada um tem suas teclas e camada Fn).",
            json!({ "profile": { "type": "integer", "minimum": 1, "maximum": p::PROFILES } }), &["profile"], false, false),
        tool("list_lighting_effects", "Efeitos de luz", "Lista os efeitos de luz com id, opções e se aceitam cor e velocidade.",
            json!({}), &[], true, false),
        tool("set_lighting", "Mudar a iluminação",
            "Muda a luz. Só os campos enviados mudam (ex.: só brightness). effect aceita id ou nome (list_lighting_effects).",
            json!({
                "effect": { "type": "string", "description": "Id (ex.: \"2\") ou nome do efeito (ex.: \"Respiração\")." },
                "option": { "type": "string", "description": "Opção do efeito: número 1..N ou nome (ex.: direção da onda)." },
                "brightness": { "type": "integer", "minimum": 0, "maximum": p::MAX_BRIGHT },
                "speed": { "type": "integer", "minimum": 0, "maximum": p::MAX_SPEED },
                "color": color_prop("Cor única"),
                "colorful": { "type": "boolean", "description": "true = várias cores; uma color sem colorful desliga isso." },
            }), &[], false, false),
        tool("list_keys", "Listar teclas", "Mostra cada tecla (rótulo e código) com a ação atual na camada pedida, no perfil ativo.",
            json!({ "layer": layer_prop() }), &[], true, false),
        tool("list_key_actions", "Ações possíveis",
            "Catálogo de nomes aceitos em set_key: teclas, modificadores, mídia, sistema, mouse, atalhos prontos, funções especiais e modos de macro.",
            json!({}), &[], true, false),
        tool("set_key", "Mudar uma tecla",
            "Muda o que uma tecla faz no perfil ativo. action.type: key (key, modifier, key2), disabled, default (padrão de fábrica), \
media, system, mouse, shortcut, special (name) ou macro (macro 1..50, mode repeat|toggle|hold). Ex.: {\"type\":\"key\",\"modifier\":\"Ctrl\",\"key\":\"C\"}.",
            json!({
                "layer": layer_prop(),
                "key": { "type": "string", "description": "Rótulo (\"Q\", \"Esc\", \"1!\", \"Vol+\") ou código (\"KeyQ\"). Ctrl, Shift e Alt existem dos dois lados: use o código (\"ShiftLeft\")." },
                "action": { "type": "object", "description": "A nova ação (veja a descrição)." },
            }), &["key", "action"], false, false),
        tool("restore_default_keys", "Restaurar teclas", "Volta todas as teclas de uma camada do perfil ativo ao padrão de fábrica.",
            json!({ "layer": layer_prop(), "confirm": confirm.clone() }), &["confirm"], false, true),
        tool("set_macro", "Gravar macro",
            "Grava a macro N (1..50). Dê text (digita o texto, teclado americano) ou events: lista de {type:key,key,action:press|down|up,delay_ms}, \
{type:mouse,button:left|right|middle|back|forward,action,delay_ms} ou {type:move,dx,dy,delay_ms}. delay_ms é a espera depois do evento.",
            json!({
                "macro": { "type": "integer", "minimum": 1, "maximum": p::MAX_MACROS },
                "name": { "type": "string" },
                "repeat": { "type": "integer", "minimum": 1, "description": "Vezes que repete no modo repeat." },
                "text": { "type": "string" },
                "delay_ms": { "type": "integer", "minimum": 1, "description": "Espera entre as teclas do text (padrão 20)." },
                "events": { "type": "array", "items": { "type": "object" } },
            }), &["macro"], false, false),
        tool("set_key_colors", "Cores por tecla",
            "Pinta teclas para o efeito Personalizado: colors {\"rótulo\": \"#RRGGBB\"}, all \"#RRGGBB\" (todas) e/ou clear true (apaga antes).",
            json!({ "colors": { "type": "object" }, "all": color_prop("Cor de todas"), "clear": { "type": "boolean" } }), &[], false, false),
        tool("set_debounce", "Tempo de resposta", "Muda o tempo de resposta (debounce) das teclas, em ms.",
            json!({ "ms": { "type": "integer", "minimum": p::DEBOUNCE_RANGE.0, "maximum": p::DEBOUNCE_RANGE.1 } }), &["ms"], false, false),
        tool("set_sleep_times", "Tempos de suspensão",
            "Segundos até a luz apagar (sleep_*) e até o sono profundo (deep_*), pelo Bluetooth (_bt) e pelo 2.4G (_24). Só os enviados mudam.",
            json!({
                "sleep_bt": { "type": "integer", "minimum": p::SLEEP_RANGE.0, "maximum": p::SLEEP_RANGE.1 },
                "sleep_24": { "type": "integer", "minimum": p::SLEEP_RANGE.0, "maximum": p::SLEEP_RANGE.1 },
                "deep_bt": { "type": "integer", "minimum": p::DEEP_RANGE.0, "maximum": p::DEEP_RANGE.1 },
                "deep_24": { "type": "integer", "minimum": p::DEEP_RANGE.0, "maximum": p::DEEP_RANGE.1 },
            }), &[], false, false),
        tool("screen_upload", "Enviar imagem para a tela",
            "Envia uma imagem (PNG, JPG, BMP) ou GIF animado para a tela do teclado (240×135). Imagem parada: substitui a da position 1..5. \
GIF: substitui a animação guardada. Leva de segundos a vários minutos (mais pelo Bluetooth).",
            json!({
                "path": { "type": "string", "description": "Caminho completo do arquivo." },
                "position": { "type": "integer", "minimum": 1, "maximum": p::SCREEN_LAYERS, "description": "Posição da imagem parada (padrão 1)." },
                "frame_delay": { "type": "integer", "minimum": 0, "maximum": 255, "description": "Tempo entre quadros do GIF (padrão 50)." },
            }), &["path"], false, true),
        tool("screen_sync_clock", "Acertar o relógio", "Envia a data e hora do computador para o relógio da tela.",
            json!({}), &[], false, false),
        tool("screen_erase", "Apagar a tela", "Apaga todas as imagens e animações guardadas na tela. Leva cerca de 1 minuto para responder.",
            json!({ "confirm": confirm.clone() }), &["confirm"], false, true),
        tool("live_start", "Ligar envio ao vivo",
            "Faz a luz seguir o som do computador (music) ou a cor média da tela (screen). Troca o efeito de luz se preciso. \
Continua enquanto este servidor estiver aberto.",
            json!({ "mode": { "type": "string", "enum": ["music", "screen"] } }), &["mode"], false, false),
        tool("live_stop", "Desligar envio ao vivo", "Para o envio ao vivo.", json!({}), &[], false, false),
        tool("save_config_file", "Salvar em arquivo", "Lê o teclado e salva a configuração do perfil ativo num arquivo .json (o mesmo formato da janela).",
            json!({ "path": { "type": "string" }, "overwrite": { "type": "boolean" } }), &["path"], false, false),
        tool("load_config_file", "Gravar arquivo no teclado",
            "Abre um arquivo .json salvo pelo app e grava tudo dele (teclas, camada Fn, macros, cores, luz, ajustes) no perfil ativo. Leva até 1 minuto (mais pelo Bluetooth).",
            json!({ "path": { "type": "string" } }), &["path"], false, true),
        tool("factory_reset", "Restaurar padrão de fábrica",
            "Volta o teclado inteiro ao padrão de fábrica (teclas, luz, macros e ajustes).",
            json!({ "confirm": confirm }), &["confirm"], false, true),
    ]
}

// ---------------------------------------------------------------- leitura de argumentos

fn int_arg(args: &Value, name: &str, min: i64, max: i64) -> Result<i64, String> {
    let v = args.get(name).ok_or_else(|| format!("Falta {name}."))?;
    let n = v.as_i64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).ok_or_else(|| format!("{name} deve ser um número inteiro."))?;
    if n < min || n > max {
        return Err(format!("{name} vai de {min} a {max}."));
    }
    Ok(n)
}

fn layer_arg(args: &Value) -> Result<bool, String> {
    match args.get("layer").and_then(Value::as_str) {
        None | Some("main") => Ok(false),
        Some("fn") => Ok(true),
        Some(o) => Err(format!("layer \"{o}\" não existe: use main ou fn.")),
    }
}

fn parse_color(v: &Value) -> Result<u32, String> {
    let s = v.as_str().ok_or("A cor deve ser texto #RRGGBB.")?;
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return Err(format!("Cor \"{s}\" inválida: use #RRGGBB."));
    }
    u32::from_str_radix(h, 16).map_err(|_| format!("Cor \"{s}\" inválida: use #RRGGBB."))
}

fn rgb_bytes(c: u32) -> [u8; 3] {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Acha um nome numa lista: igual (sem maiúsculas), senão um único que contenha o texto.
fn pick<'a, T: Copy>(items: impl Iterator<Item = (&'a str, T)>, want: &str, what: &str) -> Result<(usize, T), String> {
    let items: Vec<(usize, &str, T)> = items.enumerate().map(|(i, (n, t))| (i, n, t)).collect();
    let w = norm(want);
    if let Some((i, _, t)) = items.iter().find(|(_, n, _)| norm(n) == w) {
        return Ok((*i, *t));
    }
    let close: Vec<_> = items.iter().filter(|(_, n, _)| norm(n).contains(&w)).collect();
    match close.as_slice() {
        [(i, _, t)] => Ok((*i, *t)),
        [] => Err(format!("{what} \"{want}\" não encontrado(a).")),
        many => Err(format!(
            "{what} \"{want}\" é ambíguo(a): {}.",
            many.iter().map(|(_, n, _)| *n).collect::<Vec<_>>().join(", ")
        )),
    }
}

fn find_effect(v: &Value) -> Result<&'static p::Effect, String> {
    if let Some(id) = v.as_i64() {
        return p::effect_by_id(id as u8).ok_or_else(|| format!("Não há efeito com id {id} (veja list_lighting_effects)."));
    }
    let s = v.as_str().ok_or("effect deve ser o id ou o nome.")?;
    if let Ok(id) = s.trim().parse::<u8>() {
        return p::effect_by_id(id).ok_or_else(|| format!("Não há efeito com id {id}."));
    }
    let (_, e) = pick(p::EFFECTS.iter().map(|e| (e.name, e)), s, "Efeito")?;
    Ok(e)
}

/// Tecla pelo código (único, ex.: "ShiftRight") ou pelo rótulo; Ctrl, Shift e Alt existem dos dois
/// lados, então o rótulo sozinho é recusado e o código é pedido. Aceita também "Shift (ShiftRight)".
fn find_key(name: &str) -> Result<&'static crate::layout_data::KeyPos, String> {
    let w = norm(name);
    if let Some(k) = LAYOUT.iter().find(|k| norm(k.code) == w || norm(&key_name(k)) == w) {
        return Ok(k);
    }
    let same: Vec<_> = LAYOUT.iter().filter(|k| norm(k.label) == w).collect();
    match same.as_slice() {
        [k] => Ok(k),
        [] => Err(format!("Tecla \"{name}\" não encontrada; use o rótulo ou o código de list_keys (ex.: \"Q\", \"Esc\", \"KeyQ\").")),
        many => Err(format!(
            "Há {} teclas \"{name}\": use o código ({}).",
            many.len(),
            many.iter().map(|k| k.code).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// Nome único de uma tecla nas respostas: o rótulo, ou "rótulo (código)" quando ele se repete.
fn key_name(k: &crate::layout_data::KeyPos) -> String {
    if LAYOUT.iter().filter(|o| o.label == k.label).count() > 1 {
        format!("{} ({})", k.label, k.code)
    } else {
        k.label.to_string()
    }
}

fn hid_code(v: &Value) -> Result<u8, String> {
    if let Some(n) = v.as_u64() {
        return u8::try_from(n).map_err(|_| "código de tecla fora de 0..255".to_string());
    }
    let s = v.as_str().ok_or("A tecla deve ser o nome (ex.: \"A\", \"F5\", \"Enter\").")?;
    let alias = match norm(s).as_str() {
        "space" | "espaco" => Some(44),
        "escape" => Some(41),
        "ctrl" | "control" => Some(224),
        "shift" => Some(225),
        "alt" => Some(226),
        "win" | "cmd" | "command" | "super" | "meta" => Some(227),
        "right" | "arrowright" => Some(79),
        "left" | "arrowleft" => Some(80),
        "down" | "arrowdown" => Some(81),
        "up" | "arrowup" => Some(82),
        _ => None,
    };
    if let Some(c) = alias {
        return Ok(c);
    }
    let w = norm(s);
    keys::HID_KEYS
        .iter()
        .find(|(_, n)| norm(n) == w)
        .or_else(|| keys::MODIFIERS.iter().find(|(c, n)| *c != 0 && norm(n) == w))
        .map(|(c, _)| *c)
        .ok_or_else(|| format!("Tecla \"{s}\" não encontrada (veja list_key_actions)."))
}

fn name_arg(a: &Value) -> Result<&str, String> {
    a.get("name").and_then(Value::as_str).ok_or_else(|| "Falta name (veja list_key_actions).".to_string())
}

fn parse_action(a: &Value, fn_layer: bool, index: usize) -> Result<[u8; 4], String> {
    let kind = a.get("type").and_then(Value::as_str).ok_or("action precisa de type (veja list_key_actions).")?;
    Ok(match kind {
        "disabled" => [0, 0, 0, 0],
        "default" => {
            let d = if fn_layer { &DEFAULT_FN_MATRIX } else { &DEFAULT_MATRIX };
            [d[index * 4], d[index * 4 + 1], d[index * 4 + 2], d[index * 4 + 3]]
        }
        "key" => {
            let key = hid_code(a.get("key").ok_or("Falta key.")?)?;
            let modifier = match a.get("modifier") {
                None | Some(Value::Null) => 0,
                Some(m) => {
                    let c = hid_code(m)?;
                    if !(224..=231).contains(&c) {
                        return Err("modifier deve ser Ctrl, Shift, Alt ou Win (ou a versão dir.).".into());
                    }
                    c
                }
            };
            let key2 = match a.get("key2") {
                None | Some(Value::Null) => 0,
                Some(k) => hid_code(k)?,
            };
            KeyAction::Combo { modifier, key, key2 }.to_bytes()
        }
        "media" => KeyAction::Media(pick(keys::MEDIA.iter().map(|(c, n)| (*n, *c)), name_arg(a)?, "Função de mídia")?.1).to_bytes(),
        "system" => KeyAction::System(pick(keys::SYSTEM.iter().map(|(c, n)| (*n, *c)), name_arg(a)?, "Função de sistema")?.1).to_bytes(),
        "mouse" => {
            let (c, x) = pick(keys::MOUSE.iter().map(|(c, x, n)| (*n, (*c, *x))), name_arg(a)?, "Botão do mouse")?.1;
            KeyAction::Mouse { code: c, extra: x }.to_bytes()
        }
        "shortcut" => pick(keys::SHORTCUTS.iter().map(|(b, n)| (*n, *b)), name_arg(a)?, "Atalho")?.1,
        "special" => pick(keys::SPECIALS.iter().map(|(b, n)| (*n, *b)), name_arg(a)?, "Função especial")?.1,
        "macro" => {
            let n = int_arg(a, "macro", 1, p::MAX_MACROS as i64)? as u8;
            let mode = match a.get("mode").and_then(Value::as_str).unwrap_or("repeat") {
                "repeat" => MacroMode::RepeatTimes,
                "toggle" => MacroMode::Toggle,
                "hold" => MacroMode::WhileHeld,
                o => return Err(format!("mode \"{o}\" não existe: use repeat, toggle ou hold.")),
            };
            KeyAction::Macro { mode, index: n - 1 }.to_bytes()
        }
        o => return Err(format!("type \"{o}\" não existe (veja list_key_actions).")),
    })
}

fn mouse_button(v: Option<&Value>) -> Result<u8, String> {
    Ok(match v.and_then(Value::as_str).unwrap_or("left") {
        "left" => 0,
        "right" => 1,
        "middle" => 2,
        "back" => 3,
        "forward" => 4,
        o => return Err(format!("button \"{o}\" não existe: use left, right, middle, back ou forward.")),
    })
}

fn parse_events(v: &Value) -> Result<Vec<MacroEvent>, String> {
    let list = v.as_array().ok_or("events deve ser uma lista.")?;
    let mut out = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let delay = e.get("delay_ms").and_then(Value::as_u64).unwrap_or(20).clamp(1, 65535) as u16;
        let action = e.get("action").and_then(Value::as_str).unwrap_or("press");
        let (down, up) = match action {
            "press" => (true, true),
            "down" => (true, false),
            "up" => (false, true),
            o => return Err(format!("evento {}: action \"{o}\" não existe (press, down, up).", i + 1)),
        };
        match e.get("type").and_then(Value::as_str) {
            Some("key") => {
                let hid = hid_code(e.get("key").ok_or_else(|| format!("evento {}: falta key.", i + 1))?)?;
                if down {
                    out.push(MacroEvent::Key { hid, down: true, delay });
                }
                if up {
                    out.push(MacroEvent::Key { hid, down: false, delay });
                }
            }
            Some("mouse") => {
                let button = mouse_button(e.get("button"))?;
                if down {
                    out.push(MacroEvent::Mouse { button, down: true, delay });
                }
                if up {
                    out.push(MacroEvent::Mouse { button, down: false, delay });
                }
            }
            Some("move") => {
                let d = |k: &str| e.get(k).and_then(Value::as_i64).unwrap_or(0).clamp(-127, 127) as i8;
                out.push(MacroEvent::Move { dx: d("dx"), dy: d("dy"), delay });
            }
            _ => return Err(format!("evento {}: type deve ser key, mouse ou move.", i + 1)),
        }
    }
    Ok(out)
}

/// Texto → teclas (teclado americano, como o firmware manda os códigos HID).
fn text_events(t: &str, delay: u16) -> Result<Vec<MacroEvent>, String> {
    const SHIFTED: &[(char, char)] = &[
        ('!', '1'), ('@', '2'), ('#', '3'), ('$', '4'), ('%', '5'), ('^', '6'), ('&', '7'), ('*', '8'), ('(', '9'), (')', '0'),
        ('_', '-'), ('+', '='), ('{', '['), ('}', ']'), ('|', '\\'), (':', ';'), ('"', '\''), ('~', '`'), ('<', ','), ('>', '.'),
        ('?', '/'),
    ];
    let code_of = |c: char| -> Option<u8> {
        match c {
            'a'..='z' => Some(4 + (c as u8 - b'a')),
            '1'..='9' => Some(30 + (c as u8 - b'1')),
            '0' => Some(39),
            ' ' => Some(44),
            '\n' => Some(40),
            '\t' => Some(43),
            _ => keys::HID_KEYS.iter().find(|(_, n)| n.len() == 1 && n.starts_with(c)).map(|(k, _)| *k),
        }
    };
    let mut out = Vec::new();
    for c in t.chars() {
        let (shift, base) = if c.is_ascii_uppercase() {
            (true, c.to_ascii_lowercase())
        } else if let Some((_, b)) = SHIFTED.iter().find(|(s, _)| *s == c) {
            (true, *b)
        } else {
            (false, c)
        };
        let hid = code_of(base).ok_or_else(|| format!("O caractere \"{c}\" não pode ser digitado por macro (use letras sem acento, números e símbolos do teclado americano)."))?;
        if shift {
            out.push(MacroEvent::Key { hid: 225, down: true, delay: 1 });
        }
        out.push(MacroEvent::Key { hid, down: true, delay });
        out.push(MacroEvent::Key { hid, down: false, delay });
        if shift {
            out.push(MacroEvent::Key { hid: 225, down: false, delay: 1 });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- descrições

fn live_name(m: Option<LiveMode>) -> &'static str {
    match m {
        None => "desligado",
        Some(LiveMode::Music) => "som (music)",
        Some(LiveMode::Screen) => "cor da tela (screen)",
    }
}

fn describe_light(l: &LightSetting) -> Value {
    let e = p::effect_by_id(l.effect);
    json!({
        "efeito": p::effect_name(l.effect),
        "id": l.effect,
        "opcao": e.and_then(|e| e.options.get(l.option as usize)).copied(),
        "brilho": l.brightness,
        "velocidade": l.speed,
        "cor": format!("#{:06X}", l.rgb),
        "colorido": l.colorful,
    })
}

fn describe_macro(i: usize, m: &p::Macro) -> Value {
    let evs: Vec<String> = m
        .events
        .iter()
        .map(|e| match *e {
            MacroEvent::Key { hid, down, delay } => format!("{} {} ({} ms)", keys::hid_name(hid), if down { "↓" } else { "↑" }, delay),
            MacroEvent::Mouse { button, down, delay } => {
                format!("mouse {} {} ({} ms)", ["esquerdo", "direito", "meio", "voltar", "avançar"][button.min(4) as usize], if down { "↓" } else { "↑" }, delay)
            }
            MacroEvent::Move { dx, dy, delay } => format!("mover {dx},{dy} ({delay} ms)"),
        })
        .collect();
    json!({ "macro": i + 1, "nome": m.name, "repeticoes": m.repeat, "eventos": evs })
}

fn describe_state(s: &KbState, profile: u8, with_keys: bool) -> Value {
    let macros: Vec<Value> = s.macros.iter().enumerate().filter(|(_, m)| !m.events.is_empty()).map(|(i, m)| describe_macro(i, m)).collect();
    let mut v = json!({
        "perfil_ativo": profile + 1,
        "iluminacao": describe_light(&s.light),
        "debounce_ms": s.debounce,
        "suspensao_s": s.sleep,
        "macros": macros,
    });
    if with_keys {
        let layer = |fn_layer: bool| -> Map<String, Value> {
            LAYOUT.iter().map(|k| (key_name(k), json!(keys::describe(s.key(fn_layer, k.index))))).collect()
        };
        v["teclas"] = Value::Object(layer(false));
        v["teclas_fn"] = Value::Object(layer(true));
        let colors: Map<String, Value> = LAYOUT
            .iter()
            .filter(|k| s.key_color(k.index) != [0, 0, 0])
            .map(|k| {
                let c = s.key_color(k.index);
                (key_name(k), json!(format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])))
            })
            .collect();
        v["cores_por_tecla"] = Value::Object(colors);
    }
    v
}

fn list_effects() -> Value {
    let effects: Vec<Value> = p::EFFECTS
        .iter()
        .map(|e| {
            let mut v = json!({ "id": e.id, "nome": e.name, "aceita_cor": e.color, "aceita_velocidade": e.speed });
            if !e.options.is_empty() {
                v["opcoes"] = json!(e.options);
            }
            if let Some(m) = live::mode_for_effect(e.id) {
                v["precisa_envio_ao_vivo"] = json!(if m == LiveMode::Music { "music" } else { "screen" });
            }
            if e.id == p::EFFECT_CUSTOM {
                v["usa"] = json!("cores por tecla (set_key_colors)");
            }
            v
        })
        .collect();
    json!({ "efeitos": effects, "brilho_max": p::MAX_BRIGHT, "velocidade_max": p::MAX_SPEED })
}

fn list_key_actions() -> Value {
    json!({
        "key": {
            "descricao": "Tecla comum com modificador opcional: {\"type\":\"key\",\"key\":\"C\",\"modifier\":\"Ctrl\",\"key2\":null}",
            "teclas": keys::HID_KEYS.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
            "modificadores": keys::MODIFIERS.iter().skip(1).map(|(_, n)| *n).collect::<Vec<_>>(),
        },
        "media": keys::MEDIA.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        "system": keys::SYSTEM.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        "mouse": keys::MOUSE.iter().map(|(_, _, n)| *n).collect::<Vec<_>>(),
        "shortcut": keys::SHORTCUTS.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        "special": keys::SPECIALS.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        "macro": { "descricao": "{\"type\":\"macro\",\"macro\":1,\"mode\":\"repeat|toggle|hold\"}", "modos": {
            "repeat": MacroMode::RepeatTimes.label(), "toggle": MacroMode::Toggle.label(), "hold": MacroMode::WhileHeld.label() } },
        "disabled": "Desativa a tecla: {\"type\":\"disabled\"}",
        "default": "Volta a tecla ao padrão de fábrica: {\"type\":\"default\"}",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(s: &mut Server, line: &str) -> Value {
        serde_json::from_str(&s.handle_line(line).expect("resposta")).unwrap()
    }

    #[test]
    fn initialize_echoes_known_version_and_falls_back() {
        let mut s = Server::default();
        let r = call(&mut s, r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{}}}"#);
        assert_eq!(r["result"]["protocolVersion"], "2024-11-05");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        let r = call(&mut s, r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#);
        assert_eq!(r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn notifications_get_no_reply_and_errors_are_rpc_errors() {
        let mut s = Server::default();
        assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert_eq!(call(&mut s, "{nada")["error"]["code"], -32700);
        assert_eq!(call(&mut s, r#"{"jsonrpc":"2.0","id":3,"method":"xyz"}"#)["error"]["code"], -32601);
        assert_eq!(call(&mut s, r#"{"jsonrpc":"2.0","id":4,"method":"ping"}"#)["result"], json!({}));
    }

    #[test]
    fn every_tool_has_an_object_schema_and_unknown_tool_is_tool_error() {
        let mut s = Server::default();
        let r = call(&mut s, r#"{"jsonrpc":"2.0","id":5,"method":"tools/list"}"#);
        let tools = r["result"]["tools"].as_array().unwrap();
        assert!(tools.len() >= 20);
        for t in tools {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
            assert!(t["description"].as_str().unwrap().len() > 10);
        }
        let r = call(&mut s, r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"nao_existe"}}"#);
        assert_eq!(r["result"]["isError"], true);
        // Sem o teclado nada é tocado: ações perigosas sem confirm param antes de conectar.
        let r = call(&mut s, r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"factory_reset","arguments":{}}}"#);
        assert_eq!(r["result"]["isError"], true);
        assert!(s.worker.is_none());
    }

    #[test]
    fn actions_and_text_macros_encode_like_the_window() {
        let ctrl_c = parse_action(&json!({"type":"key","modifier":"Ctrl","key":"C"}), false, 0).unwrap();
        assert_eq!(ctrl_c, [0, 224, 6, 0]);
        assert_eq!(parse_action(&json!({"type":"media","name":"Mudo"}), false, 0).unwrap(), [3, 0, 226, 0]);
        assert_eq!(parse_action(&json!({"type":"macro","macro":2,"mode":"toggle"}), false, 0).unwrap(), [9, 1, 1, 0]);
        let esc = find_key("esc").unwrap();
        assert_eq!(parse_action(&json!({"type":"default"}), false, esc.index).unwrap()[2], 41);
        let ev = text_events("Oi!", 20).unwrap();
        // O (shift) i ! (shift 1)
        assert_eq!(ev.len(), 4 + 2 + 4);
        assert_eq!(ev[1], MacroEvent::Key { hid: 18, down: true, delay: 20 });
        assert!(text_events("ação", 20).is_err());
        assert_eq!(find_effect(&json!("respiração")).unwrap().id, 2);
        assert_eq!(find_effect(&json!("2")).unwrap().id, 2);
        // Ctrl/Shift/Alt existem dos dois lados: o rótulo sozinho é recusado, o código resolve.
        assert!(find_key("Shift").err().unwrap().contains("ShiftLeft"));
        let right = find_key("ShiftRight").unwrap();
        assert_eq!(find_key(&key_name(right)).unwrap().index, right.index);
        assert_ne!(find_key("ShiftLeft").unwrap().index, right.index);
        assert_eq!(parse_color(&json!("#ff8000")).unwrap(), 0xFF8000);
    }
}
