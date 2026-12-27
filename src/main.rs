//! Configurador K86 — app multiplataforma para configurar o teclado K86 (89 teclas, tela e botão giratório).

#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod app;
mod device;
mod hid;
mod kbview;
mod keys;
mod layout_data;
mod live;
mod mcp;
mod model;
mod protocol;
mod screen;
mod theme;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let arg_after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();

    if args.iter().any(|a| a == "--mcp") {
        // Servidor MCP para agentes de IA: conversa pela entrada/saída padrão, sem janela.
        mcp::serve();
        return Ok(());
    }

    if args.iter().any(|a| a == "--probe") {
        probe();
        return Ok(());
    }

    let shot = arg_after("--screenshot").map(PathBuf::from);
    let live = args.iter().any(|a| a == "--live");
    let tab = arg_after("--tab").and_then(|t| app::Tab::from_name(&t.to_lowercase()));

    // Tamanho da janela (para fotos de telas compridas): --size 1360x1500.
    let size = arg_after("--size")
        .and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?])))
        .unwrap_or([1360.0, 860.0]);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Configurador K86")
        // Mesmo nome do k86-config.desktop: no Linux (Wayland/X11) o painel acha o ícone por ele.
        .with_app_id("k86-config")
        .with_icon(app_icon())
        .with_inner_size(size)
        .with_min_inner_size([1100.0, 680.0]);
    let mut options = eframe::NativeOptions::default();
    if shot.is_some() {
        // Foto de tela: a janela abre sem roubar o foco e continua desenhando em segundo plano.
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
        #[cfg(target_os = "macos")]
        {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::macos::EventLoopBuilderExtMacOS;
                b.with_activate_ignoring_other_apps(false);
            }));
        }
        options.run_and_return = true;
        // Sem esperar o monitor: com a tela do computador apagada ou coberta, o desenho continua.
        options.wgpu_options.surface.present_mode = eframe::egui_wgpu::wgpu::PresentMode::AutoNoVsync;
        // No Linux com Wayland, uma janela que não aparece na tela não recebe pedidos de desenho;
        // pelo X11 (XWayland) o app desenha sozinho, então a foto sai mesmo assim.
        #[cfg(target_os = "linux")]
        if std::env::var_os("DISPLAY").is_some() {
            std::env::remove_var("WAYLAND_DISPLAY");
        }
    }
    options.viewport = viewport;

    eframe::run_native(
        "Configurador K86",
        options,
        Box::new(move |cc| Ok(Box::new(app::K86App::new(cc, shot, tab, live)))),
    )
}

/// Ícone da janela (barra de título e de tarefas). No Windows o eframe reduz esta imagem para
/// 16 e 32 px vezes a escala da tela: o desenho simplificado em 64 px reduz sem borrar.
/// Nos outros sistemas vai o desenho completo; o ícone do .exe vem do build.rs.
fn app_icon() -> egui::IconData {
    #[cfg(target_os = "windows")]
    let png: &[u8] = include_bytes!("../assets/icon/k86-config-window.png");
    #[cfg(not(target_os = "windows"))]
    let png: &[u8] = include_bytes!("../assets/icon/png/256.png");
    eframe::icon_data::from_png_bytes(png).expect("ícone embutido inválido")
}

/// Teste só de leitura no teclado real (nada é gravado): mostra o que o app leria.
fn probe() {
    use protocol as p;
    let api = match hidapi::HidApi::new() {
        Ok(a) => a,
        Err(e) => return eprintln!("hidapi: {e}"),
    };
    let Some(f) = hid::find(&api) else { return eprintln!("teclado não encontrado") };
    let k = match hid::Keyboard::open(&api, &f) {
        Ok(k) => k,
        Err(e) => return eprintln!("não abriu: {e}"),
    };
    let _lock = hid::DeviceLock::acquire();
    let q = |c: &[u8]| k.query(&p::simple(c)).map(|r| r.to_vec()).unwrap_or_default();
    let id = p::parse_device_id(&q(&[p::CMD_GET_DEVICE_ID]));
    println!("pid {:04X} id {:?}", f.pid, id);
    println!("firmware {}", p::version_text(p::parse_version(&q(&[p::CMD_GET_REV]))));
    println!("tela {}", p::version_text(p::parse_version(&q(&[p::CMD_GET_SCREEN_VERSION]))));
    let pr = q(&[p::CMD_GET_PROFILE]);
    println!("perfil {}", pr.get(1).copied().unwrap_or(0) + 1);
    println!("luz {:?}", p::parse_led(&q(&[p::CMD_GET_LED])).map(|l| (p::effect_name(l.effect), l)));
    println!("debounce {}", q(&[p::CMD_GET_DEBOUNCE]).get(2).copied().unwrap_or(0));
    println!("suspensão {:?}", p::parse_sleep(&q(&[p::CMD_GET_SLEEP])));
    let profile = pr.get(1).copied().unwrap_or(0);
    let m = k.read_pages(p::CMD_GET_KEYMATRIX, profile, 8).unwrap_or_default();
    let diffs = (0..128).filter(|i| m.get(i * 4..i * 4 + 4) != layout_data::DEFAULT_MATRIX.get(i * 4..i * 4 + 4)).count();
    println!("matriz: {} bytes, {} posições diferentes do padrão", m.len(), diffs);
    for kp in layout_data::LAYOUT.iter().take(6) {
        let i = kp.index * 4;
        let Some(c) = m.get(i..i + 4) else { break };
        println!("  {} -> {}", kp.label, keys::describe([c[0], c[1], c[2], c[3]]));
    }
    let fnm = k.read_pages(p::CMD_GET_FN, profile, 8).unwrap_or_default();
    let fdiffs = (0..128).filter(|i| fnm.get(i * 4..i * 4 + 4) != layout_data::DEFAULT_FN_MATRIX.get(i * 4..i * 4 + 4)).count();
    println!("camada Fn: {} bytes, {} posições diferentes do padrão", fnm.len(), fdiffs);
    let mut macros = 0;
    for i in 0..p::MAX_MACROS as u8 {
        let r = q(&[p::CMD_GET_MACRO, i, 0]);
        if r.len() > 6 && r[2..6].iter().any(|b| *b != 0) {
            macros += 1;
        }
    }
    println!("macros não vazias: {macros}");
}

#[cfg(test)]
mod tests {
    #[test]
    fn icones_embutidos_abrem() {
        let win = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/k86-config-window.png")).unwrap();
        assert_eq!((win.width, win.height), (64, 64));
        let full = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/png/256.png")).unwrap();
        assert_eq!((full.width, full.height), (256, 256));
        let icon = super::app_icon();
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }
}
