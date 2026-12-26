//! Transporte HID com o teclado.
//!
//! - Cabo USB: relatórios de *feature* de 64 bytes na interface de configuração (hid_normal.rs do original).
//! - Bluetooth: relatório de saída id 6 com `[0x55, pacote]` e resposta num relatório de entrada
//!   (hid_ble.rs / ble_hid.rs do original). Os pacotes em si são os mesmos nos dois casos.

use crate::protocol::{self, REPORT_LEN};
use hidapi::{HidApi, HidDevice};
use std::thread::sleep;
use std::time::Duration;

pub const PAUSE_IO: Duration = Duration::from_millis(10);
pub const PAUSE_WRITE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug)]
pub struct Found {
    pub pid: u16,
    pub path: std::ffi::CString,
    pub product: String,
    pub bluetooth: bool,
}

pub struct Keyboard {
    dev: HidDevice,
    pub pid: u16,
    pub product: String,
    pub bluetooth: bool,
    pub path: std::ffi::CString,
    /// Respostas recentes a pedidos que repetem o comando no 1º byte (ver `ECHO_CMDS`): uma cópia
    /// atrasada de uma delas nunca é aceita como resposta de outro pedido.
    recent: std::cell::RefCell<std::collections::VecDeque<[u8; REPORT_LEN]>>,
}

/// Pedidos cuja resposta começa pelo próprio comando (conferido no teclado real pelo cabo):
/// versão 0x80, perfil 0x85, luz 0x87, identificação 0x8F, debounce 0x91, suspensão 0x92, tela 0xAD.
/// As páginas de teclas, cores e macros (0x89, 0x90, 0x8C, 0x8B) devolvem os dados sem eco.
pub const ECHO_CMDS: &[u8] = &[0x80, 0x85, 0x87, 0x8F, 0x91, 0x92, 0xAD];

/// A resposta não pertence a este pedido? Pelo Bluetooth uma resposta pode chegar atrasada (o
/// teclado responde duas vezes a um pedido repetido): visto no teclado real, as respostas de luz,
/// debounce e suspensão entraram no lugar das 3 primeiras páginas de teclas, e a camada estragada
/// foi gravada de volta.
fn is_stale(req: &[u8], reply: &[u8], recent: &std::collections::VecDeque<[u8; REPORT_LEN]>) -> bool {
    let (Some(&want), Some(&got)) = (req.first(), reply.first()) else { return false };
    if ECHO_CMDS.contains(&want) {
        return got != want;
    }
    ECHO_CMDS.contains(&got) && recent.iter().any(|r| r[..] == reply[..])
}

/// Uma página de teclas é plausível? O 1º byte de cada ação é o tipo (0..=19 no K86); 0x80 ou
/// mais é a resposta de outro comando.
pub fn key_page_ok(page: &[u8]) -> bool {
    page.chunks(4).all(|e| e[0] < 0x20)
}

/// Procura a interface de configuração de um K86, pelo cabo USB ou pelo Bluetooth.
///
/// O original (sub_5ae910, src/dj_hid_device/dj_hid/mod.rs) só aceita a interface cujo
/// vid, pid, usage (2), usage page (0xFFFF) e interface_number (2) batem todos com a tabela de
/// aparelhos (0x8d996c). Essa é a 1ª escolha aqui; as outras duas são folgas para sistemas que
/// não informam tudo (o macOS dá interface −1; o hidraw do Linux às vezes dá usage page 0).
/// Pelo Bluetooth vale a lista `ble` do original: vid, pid, usage 0x202 e usage page, sem interface.
/// Com os dois ligados, o cabo tem preferência.
pub fn find(api: &HidApi) -> Option<Found> {
    let mut best: Option<(u8, Found)> = None;
    for d in api.device_list() {
        if d.vendor_id() != protocol::VID {
            continue;
        }
        let pid = d.product_id();
        let usb = pid == protocol::PID_YC3121 || pid == protocol::PID_YC3123;
        let usage_ok = d.usage_page() == protocol::USAGE_PAGE && d.usage() == protocol::USAGE;
        let rank = if usb && usage_ok && d.interface_number() == protocol::CONFIG_INTERFACE {
            4
        } else if usb && usage_ok {
            3
        } else if usb && d.usage_page() == 0 && d.interface_number() == protocol::CONFIG_INTERFACE {
            2
        } else if d.usage() == protocol::BLE_USAGE
            && protocol::BLE_IDS.iter().any(|(p, page)| *p == pid && *page == d.usage_page())
        {
            1
        } else {
            continue;
        };
        if best.as_ref().map(|(r, _)| rank > *r).unwrap_or(true) {
            let f = Found {
                pid,
                path: d.path().to_owned(),
                product: d.product_string().unwrap_or("Teclado K86").to_string(),
                bluetooth: rank == 1,
            };
            best = Some((rank, f));
        }
    }
    best.map(|(_, f)| f)
}

impl Keyboard {
    pub fn open(api: &HidApi, f: &Found) -> Result<Self, String> {
        let dev = api.open_path(&f.path).map_err(|e| e.to_string())?;
        Ok(Self {
            dev,
            pid: f.pid,
            product: f.product.clone(),
            bluetooth: f.bluetooth,
            path: f.path.clone(),
            recent: Default::default(),
        })
    }

    pub fn send(&self, pkt: &[u8; REPORT_LEN]) -> Result<(), String> {
        sleep(PAUSE_IO);
        self.send_fast(pkt)
    }

    /// Envio sem a pausa de 10 ms (o original usa 1 ms entre os blocos da tela).
    pub fn send_fast(&self, pkt: &[u8; REPORT_LEN]) -> Result<(), String> {
        if self.bluetooth {
            // Joga fora respostas antigas, para a próxima leitura pegar a deste pedido.
            let mut junk = [0u8; REPORT_LEN + 2];
            for _ in 0..64 {
                if !matches!(self.dev.read_timeout(&mut junk, 0), Ok(n) if n > 0) {
                    break;
                }
            }
            let mut buf = [0u8; REPORT_LEN + 2];
            buf[0] = protocol::BLE_REPORT_ID;
            buf[1] = protocol::BLE_PREFIX;
            buf[2..].copy_from_slice(pkt);
            return self.dev.write(&buf).map(|_| ()).map_err(|e| format!("falha ao enviar pelo Bluetooth: {e}"));
        }
        let mut buf = [0u8; REPORT_LEN + 1];
        buf[1..].copy_from_slice(pkt);
        self.dev.send_feature_report(&buf).map_err(|e| format!("falha ao enviar: {e}"))
    }

    /// Resposta pelo Bluetooth: o relatório de entrada `[6, 0x55, resposta]`, esperado a cada
    /// 10 ms por até 50 vezes (≈ 0,5 s), como o original.
    fn read_ble_once(&self, req: Option<&[u8; REPORT_LEN]>) -> Result<BleReply, String> {
        let mut buf = [0u8; REPORT_LEN + 2];
        // Conta tempo, não quadros: avisos do teclado ('f') podem chegar em rajada antes da resposta.
        let deadline = std::time::Instant::now() + PAUSE_IO * protocol::BLE_READ_TRIES;
        while std::time::Instant::now() < deadline {
            let n = self
                .dev
                .read_timeout(&mut buf, PAUSE_IO.as_millis() as i32)
                .map_err(|e| format!("falha ao ler pelo Bluetooth: {e}"))?;
            match ble_reply(&buf[..n]) {
                Some(BleFrame::Data(body)) => {
                    let mut out = [0u8; REPORT_LEN];
                    let k = body.len().min(REPORT_LEN);
                    out[..k].copy_from_slice(&body[..k]);
                    if let Some(req) = req {
                        if is_stale(req, &out, &self.recent.borrow()) {
                            continue; // resposta atrasada de outro pedido: espera a certa
                        }
                    }
                    return Ok(BleReply::Data(out));
                }
                Some(BleFrame::Sleeping) => return Ok(BleReply::Sleeping),
                None => {}
            }
        }
        Ok(BleReply::Nothing)
    }

    fn read_ble(&self) -> Result<[u8; REPORT_LEN], String> {
        match self.read_ble_once(None)? {
            BleReply::Data(d) => Ok(d),
            BleReply::Sleeping => Err(BLE_ASLEEP.into()),
            BleReply::Nothing => Err("O teclado não respondeu pelo Bluetooth. Aperte uma tecla para acordá-lo e tente de novo.".into()),
        }
    }

    /// Pedido com resposta pelo Bluetooth. Se o teclado responder que está dormindo (0x88), repete
    /// o pedido até 15 vezes a cada 100 ms, como o original espera ele acordar.
    fn query_ble(&self, pkt: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        let mut silent = false;
        for i in 0..protocol::BLE_WAKE_TRIES {
            if i > 0 {
                sleep(Duration::from_millis(100));
            }
            self.send(pkt)?;
            match self.read_ble_once(Some(pkt))? {
                BleReply::Data(d) => return Ok(self.remember(pkt, d)),
                BleReply::Sleeping => {}
                // Logo depois de uma gravação o teclado fica ocupado e ignora o pedido: tenta de novo.
                BleReply::Nothing if i < BLE_SILENT_TRIES => silent = true,
                BleReply::Nothing => return Err(BLE_SILENT.into()),
            }
        }
        Err(if silent { BLE_SILENT } else { BLE_ASLEEP }.into())
    }

    pub fn read(&self) -> Result<[u8; REPORT_LEN], String> {
        if self.bluetooth {
            return self.read_ble();
        }
        sleep(PAUSE_IO);
        let mut buf = [0u8; REPORT_LEN + 1];
        let _n = self.dev.get_feature_report(&mut buf).map_err(|e| format!("falha ao ler: {e}"))?;
        // O 1º byte é o id do relatório (0); os 64 seguintes são a resposta.
        let mut out = [0u8; REPORT_LEN];
        out.copy_from_slice(&buf[1..]);
        Ok(out)
    }

    /// Envia um pedido de leitura e devolve a resposta.
    pub fn query(&self, pkt: &[u8; REPORT_LEN]) -> Result<[u8; REPORT_LEN], String> {
        if self.bluetooth {
            return self.query_ble(pkt);
        }
        self.send(pkt)?;
        let r = self.read()?;
        if is_stale(pkt, &r, &self.recent.borrow()) {
            return Err("O teclado devolveu a resposta de outro pedido. Feche outros programas que usem o teclado e tente de novo.".into());
        }
        Ok(self.remember(pkt, r))
    }

    fn remember(&self, req: &[u8; REPORT_LEN], r: [u8; REPORT_LEN]) -> [u8; REPORT_LEN] {
        if ECHO_CMDS.contains(&req[0]) {
            let mut q = self.recent.borrow_mut();
            q.push_back(r);
            if q.len() > 16 {
                q.pop_front();
            }
        }
        r
    }

    /// Grava e espera o teclado salvar.
    pub fn write(&self, pkt: &[u8; REPORT_LEN]) -> Result<(), String> {
        self.send(pkt)?;
        self.settle();
        Ok(())
    }

    /// Espera a gravação terminar. Pelo cabo, uma pausa fixa; pelo Bluetooth o teclado avisa
    /// `[6, 'f', 0x0F, 1]` (gravando) e depois `[6, 'f', 0x0F, 0]` (pronto), ≈ 1 s depois.
    fn settle(&self) {
        if !self.bluetooth {
            return sleep(PAUSE_WRITE);
        }
        let start = std::time::Instant::now();
        let mut busy = false;
        let mut buf = [0u8; REPORT_LEN + 2];
        loop {
            let limit = if busy { protocol::BLE_BUSY_MAX } else { protocol::BLE_BUSY_START };
            if start.elapsed() >= limit {
                return;
            }
            let Ok(n) = self.dev.read_timeout(&mut buf, PAUSE_IO.as_millis() as i32) else { return };
            match ble_notice(&buf[..n]) {
                Some(BleNotice::Saving) => busy = true,
                Some(BleNotice::Saved) if busy => return,
                _ => {}
            }
        }
    }

    /// Grava vários blocos seguidos (cada um é lido de volta como o original faz) e espera no fim.
    pub fn write_chunks(&self, pkts: &[[u8; REPORT_LEN]]) -> Result<(), String> {
        for p in pkts {
            self.send(p)?;
            if self.bluetooth {
                self.settle();
            }
        }
        if !self.bluetooth {
            sleep(PAUSE_WRITE);
        }
        Ok(())
    }

    /// Lê `pages` páginas de 64 bytes com o pedido `[cmd, a, página]`.
    pub fn read_pages(&self, cmd: u8, a: u8, pages: u8) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(pages as usize * REPORT_LEN);
        let keys = cmd == protocol::CMD_GET_KEYMATRIX || cmd == protocol::CMD_GET_FN;
        for p in 0..pages {
            let mut r = self.query(&protocol::simple(&[cmd, a, p]))?;
            // Página de teclas com a resposta de outro comando: lê de novo (até 2 vezes). Se
            // continuar igual, é o que está gravado no teclado e o app mostra como está.
            for _ in 0..2 {
                if !keys || key_page_ok(&r) {
                    break;
                }
                sleep(Duration::from_millis(100));
                r = self.query(&protocol::simple(&[cmd, a, p]))?;
            }
            out.extend_from_slice(&r);
        }
        Ok(out)
    }
}

/// Trava entre programas: só um programa por vez conversa com o teclado. Pelo Bluetooth cada
/// programa aberto recebe também as respostas pedidas pelo outro, e pelo cabo a resposta do
/// teclado fica num lugar só; sem a trava, a janela e o servidor MCP (ou duas janelas) trocariam
/// as respostas. É um arquivo na pasta temporária, travado enquanto dura um trabalho; o sistema
/// solta a trava sozinho se o programa fechar.
pub struct DeviceLock(#[allow(dead_code)] Option<std::fs::File>);

impl DeviceLock {
    pub fn acquire() -> Self {
        let path = std::env::temp_dir().join("k86-config.lock");
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .or_else(|_| std::fs::File::open(&path))
            .ok();
        // Sem conseguir travar (pasta sem permissão), segue sem a trava em vez de parar o app.
        let f = f.filter(|f| f.lock().is_ok());
        DeviceLock(f)
    }
}

const BLE_SILENT: &str = "O teclado não respondeu pelo Bluetooth. Aperte uma tecla para acordá-lo e tente de novo.";
/// Pedidos sem resposta reenviados antes de desistir (estimado: medido no teclado real, que
/// fica ≈ 0,5–1 s sem responder logo depois de gravar uma configuração pelo Bluetooth).
const BLE_SILENT_TRIES: u32 = 4;
const BLE_ASLEEP: &str = "O teclado está dormindo (Bluetooth). Aperte uma tecla para acordá-lo e tente de novo.";

#[derive(Debug, PartialEq)]
enum BleNotice {
    Saving,
    Saved,
}

/// Aviso de gravação do teclado pelo Bluetooth: `[6, 'f', 0x0F, 1|0, 0]` (original: 0x5a0e59,
/// alvo do byte 0x0F na tabela de saltos em 0x5a1cec; 1 → estado 3, 0 → estado 4).
fn ble_notice(r: &[u8]) -> Option<BleNotice> {
    match r {
        [protocol::BLE_REPORT_ID, protocol::BLE_NOTICE, protocol::BLE_NOTICE_SAVE, 1, 0, ..] => Some(BleNotice::Saving),
        [protocol::BLE_REPORT_ID, protocol::BLE_NOTICE, protocol::BLE_NOTICE_SAVE, 0, 0, ..] => Some(BleNotice::Saved),
        _ => None,
    }
}

enum BleReply {
    Data([u8; REPORT_LEN]),
    Sleeping,
    Nothing,
}

#[derive(Debug, PartialEq)]
enum BleFrame<'a> {
    Data(&'a [u8]),
    Sleeping,
}

/// Separa a resposta de um relatório de entrada do Bluetooth. O original lê `[id 6, 0x55, dados]`
/// (sub_5a0760 confere o byte 1 = 'U') e trata `[6, 0x88, …]` como "ble is sleeping!"
/// (sub_55ec90). Alguns sistemas entregam sem o id, então aceita `[0x55, dados]` também.
fn ble_reply(r: &[u8]) -> Option<BleFrame<'_>> {
    if r.len() >= 3 && r[0] == protocol::BLE_REPORT_ID && r[1] == protocol::BLE_PREFIX {
        Some(BleFrame::Data(&r[2..]))
    } else if r.len() >= 2 && r[0] == protocol::BLE_REPORT_ID && r[1] == protocol::BLE_SLEEPING {
        Some(BleFrame::Sleeping)
    } else if r.len() >= 2 && r.len() <= REPORT_LEN + 1 && r[0] == protocol::BLE_PREFIX {
        Some(BleFrame::Data(&r[1..]))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{ble_notice, ble_reply, BleFrame, BleNotice};

    #[test]
    fn ble_reply_strips_report_id_and_marker() {
        let mut r = vec![6u8, 0x55, 0x87, 1, 2];
        r.resize(66, 0);
        assert_eq!(ble_reply(&r), Some(BleFrame::Data(&r[2..])));
        let mut r2 = vec![0x55u8, 0x8F, 0x90, 0x04];
        r2.resize(65, 0);
        assert_eq!(ble_reply(&r2), Some(BleFrame::Data(&r2[1..])));
        // Resposta real do teclado dormindo: [6, 0x88, eco do pedido 0x8F … checksum 0x70].
        let mut z = vec![6u8, 0x88, 0x8F, 0, 0, 0, 0, 0, 0, 0x70];
        z.resize(66, 0);
        assert_eq!(ble_reply(&z), Some(BleFrame::Sleeping));
        // Teclas e outros avisos ('f') não são respostas.
        assert!(ble_reply(&[6, b'f', 1, 2]).is_none());
        assert!(ble_reply(&[1, 0, 4, 0]).is_none());
    }

    #[test]
    fn device_lock_makes_the_second_user_wait() {
        let held = super::DeviceLock::acquire();
        assert!(held.0.is_some(), "a trava não abriu");
        let t = std::thread::spawn(|| {
            let start = std::time::Instant::now();
            let _l = super::DeviceLock::acquire();
            start.elapsed()
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
        assert!(t.join().unwrap() >= std::time::Duration::from_millis(250));
    }

    #[test]
    fn stale_replies_are_rejected() {
        use super::{is_stale, key_page_ok};
        let mut recent = std::collections::VecDeque::new();
        let mut led = [0u8; 64];
        led[..8].copy_from_slice(&[0x87, 1, 5, 4, 7, 0xa8, 0, 0xff]);
        recent.push_back(led);
        let get_led = crate::protocol::simple(&[0x87]);
        let page0 = crate::protocol::simple(&[0x89, 1, 0]);
        // Resposta real da página 0 do perfil 2 estragado: a da luz no lugar das teclas.
        assert!(is_stale(&page0, &led, &recent));
        assert!(!is_stale(&get_led, &led, &recent));
        let mut keys = [0u8; 64];
        keys[2] = 41;
        assert!(!is_stale(&page0, &keys, &recent));
        assert!(is_stale(&get_led, &keys, &recent));
        assert!(key_page_ok(&keys));
        assert!(!key_page_ok(&led));
    }

    #[test]
    fn ble_notice_saving_and_saved() {
        // Quadros reais do teclado pelo Bluetooth logo depois de gravar a luz.
        let mut busy = vec![6u8, 0x66, 0x0f, 1, 0];
        busy.resize(66, 0);
        let mut done = vec![6u8, 0x66, 0x0f, 0, 0];
        done.resize(66, 0);
        assert_eq!(ble_notice(&busy), Some(BleNotice::Saving));
        assert_eq!(ble_notice(&done), Some(BleNotice::Saved));
        assert_eq!(ble_notice(&[6, 0x55, 0x87, 2]), None);
    }

    /// Teste no teclado real (só roda quando pedido: `cargo test -- --ignored led_roundtrip`):
    /// baixa o brilho em 1, confere pela leitura e devolve o valor original.
    #[test]
    #[ignore]
    fn led_roundtrip_on_real_keyboard() {
        use crate::protocol as p;
        let api = hidapi::HidApi::new().unwrap();
        let f = super::find(&api).expect("teclado não encontrado");
        let k = super::Keyboard::open(&api, &f).unwrap();
        eprintln!("conexão: {}", if k.bluetooth { "Bluetooth" } else { "USB" });
        let read = || p::parse_led(&k.query(&p::simple(&[p::CMD_GET_LED])).unwrap()).unwrap();
        let orig = read();
        let mut test = orig;
        test.brightness = if orig.brightness > 0 { orig.brightness - 1 } else { 1 };
        k.write(&p::led_packet(&test)).unwrap();
        let got = read();
        k.write(&p::led_packet(&orig)).unwrap();
        let back = read();
        eprintln!("original {orig:?}\nteste    {got:?}\nvolta    {back:?}");
        assert_eq!(got.brightness, test.brightness);
        assert_eq!(back, orig);
    }

    /// Teste no teclado real (só roda quando pedido: `cargo test -- --ignored matrix_rewrite`):
    /// regrava na camada principal exatamente o que o teclado já tem e confere a leitura.
    #[test]
    #[ignore]
    fn matrix_rewrite_on_real_keyboard() {
        use crate::protocol as p;
        let api = hidapi::HidApi::new().unwrap();
        let f = super::find(&api).expect("teclado não encontrado");
        let k = super::Keyboard::open(&api, &f).unwrap();
        eprintln!("conexão: {}", if k.bluetooth { "Bluetooth" } else { "USB" });
        let profile = k.query(&p::simple(&[p::CMD_GET_PROFILE])).unwrap()[1];
        let before = k.read_pages(p::CMD_GET_KEYMATRIX, profile, 8).unwrap();
        let t = std::time::Instant::now();
        k.write_chunks(&p::matrix_write_packets(p::CMD_SET_KEYMATRIX, profile, &before)).unwrap();
        eprintln!("gravação de 9 blocos: {:?}", t.elapsed());
        let after = k.read_pages(p::CMD_GET_KEYMATRIX, profile, 8).unwrap();
        assert_eq!(before, after);
        // Troca por alguns segundos uma posição do 1º bloco e uma do último e confere.
        let mut changed = before.clone();
        for pos in [1usize, 115] {
            let cur = &before[pos * 4..pos * 4 + 4];
            let new = if cur == [0, 0, 0, 0] { [0, 0, 0x29, 0] } else { [0, 0, 0, 0] };
            changed[pos * 4..pos * 4 + 4].copy_from_slice(&new);
        }
        k.write_chunks(&p::matrix_write_packets(p::CMD_SET_KEYMATRIX, profile, &changed)).unwrap();
        let got = k.read_pages(p::CMD_GET_KEYMATRIX, profile, 8).unwrap();
        k.write_chunks(&p::matrix_write_packets(p::CMD_SET_KEYMATRIX, profile, &before)).unwrap();
        let back = k.read_pages(p::CMD_GET_KEYMATRIX, profile, 8).unwrap();
        assert_eq!(back, before, "a matriz original não voltou");
        assert_eq!(got[..504], changed[..504], "a troca não chegou ao teclado");
    }
}
