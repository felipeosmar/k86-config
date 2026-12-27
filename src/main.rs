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
        Box::new(move |cc| {
            #[cfg(target_os = "windows")]
            icone_do_exe(cc);
            Ok(Box::new(app::K86App::new(cc, shot, tab, live)))
        }),
    )
}

/// Ícone da janela para o eframe: o desenho completo (no Linux o painel usa o .desktop).
/// No Windows vai vazio quando o .exe tem o ícone embutido: assim o eframe não mexe no ícone
/// (ele reduziria uma imagem só e borraria o desenho de 16 a 24 px) e quem põe o ícone na janela
/// é `icone_do_exe`. Num .exe sem o recurso (compilado sem windres) o eframe usa o PNG.
fn app_icon() -> egui::IconData {
    #[cfg(target_os = "windows")]
    if exe_tem_icone() {
        return egui::IconData::default();
    }
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/png/256.png")).expect("ícone embutido inválido")
}

/// O .exe tem o grupo de ícone 1 que o build.rs embute?
#[cfg(target_os = "windows")]
fn exe_tem_icone() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{FindResourceW, GetModuleHandleW};
    use windows_sys::Win32::UI::WindowsAndMessaging::RT_GROUP_ICON;
    // SAFETY: só consulta os recursos do módulo do próprio .exe.
    unsafe { !FindResourceW(GetModuleHandleW(std::ptr::null()), 1 as windows_sys::core::PCWSTR, RT_GROUP_ICON).is_null() }
}

/// Põe na janela o ícone 1 do .exe (embutido pelo build.rs) no tamanho exato da escala da tela:
/// de 16 a 40 px na barra de título e de 32 a 80 px no Alt+Tab e na barra de tarefas (escalas de
/// 100% a 250%), cada um com o seu quadro desenhado para aquele tamanho.
/// Sem o recurso o LoadImageW falha e fica o PNG do eframe.
#[cfg(target_os = "windows")]
fn icone_do_exe(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON, WM_SETICON,
    };

    let Ok(handle) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(win) = handle.as_raw() else { return };
    let hwnd = win.hwnd.get() as HWND;
    // SAFETY: a janela é do próprio app e está viva; LoadImageW recebe o id 1 (MAKEINTRESOURCE)
    // do módulo do .exe. Os ícones carregados ficam em uso pela janela até o app fechar.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let exe = GetModuleHandleW(std::ptr::null());
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            let icon = LoadImageW(exe, 1 as windows_sys::core::PCWSTR, IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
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
    fn icone_da_janela() {
        let icon = super::app_icon();
        #[cfg(target_os = "windows")]
        if super::exe_tem_icone() {
            // Vazio: o eframe não mexe no ícone e a janela usa os quadros do .exe.
            assert_eq!(icon, egui::IconData::default());
            return;
        }
        assert_eq!((icon.width, icon.height), (256, 256));
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
