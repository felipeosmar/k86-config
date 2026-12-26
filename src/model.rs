//! Configuração do teclado guardada na memória do app e em arquivo (.json).

use crate::layout_data::{DEFAULT_FN_MATRIX, DEFAULT_MATRIX};
use crate::protocol::{LightSetting, Macro, SleepTimes, MATRIX_LEN, MAX_MACROS, USERPIC_LEN};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KbState {
    pub matrix: Vec<u8>,
    pub fn_matrix: Vec<u8>,
    pub light: LightSetting,
    pub userpic: Vec<u8>,
    pub macros: Vec<Macro>,
    pub debounce: u8,
    pub sleep: SleepTimes,
}

impl Default for KbState {
    fn default() -> Self {
        Self {
            matrix: DEFAULT_MATRIX.to_vec(),
            fn_matrix: DEFAULT_FN_MATRIX.to_vec(),
            light: LightSetting::default(),
            userpic: vec![0; USERPIC_LEN],
            macros: (0..MAX_MACROS).map(|i| Macro { name: default_macro_name(i), ..Default::default() }).collect(),
            debounce: 3,
            sleep: SleepTimes::default(),
        }
    }
}

pub fn default_macro_name(i: usize) -> String {
    format!("Macro {}", i + 1)
}

impl KbState {
    /// Corrige tamanhos depois de abrir um arquivo editado à mão.
    pub fn normalize(&mut self) {
        self.matrix.resize(MATRIX_LEN, 0);
        self.fn_matrix.resize(MATRIX_LEN, 0);
        self.userpic.resize(USERPIC_LEN, 0);
        self.macros.resize_with(MAX_MACROS, Macro::default);
        for (i, m) in self.macros.iter_mut().enumerate() {
            if m.name.trim().is_empty() {
                m.name = default_macro_name(i);
            }
        }
    }

    pub fn key(&self, fn_layer: bool, index: usize) -> [u8; 4] {
        let m = if fn_layer { &self.fn_matrix } else { &self.matrix };
        let i = index * 4;
        if i + 4 > m.len() {
            return [0; 4];
        }
        [m[i], m[i + 1], m[i + 2], m[i + 3]]
    }

    pub fn set_key(&mut self, fn_layer: bool, index: usize, b: [u8; 4]) {
        let m = if fn_layer { &mut self.fn_matrix } else { &mut self.matrix };
        let i = index * 4;
        if i + 4 <= m.len() {
            m[i..i + 4].copy_from_slice(&b);
        }
    }

    pub fn key_color(&self, index: usize) -> [u8; 3] {
        let i = index * 3;
        if i + 3 > self.userpic.len() {
            return [0; 3];
        }
        [self.userpic[i], self.userpic[i + 1], self.userpic[i + 2]]
    }

    pub fn set_key_color(&mut self, index: usize, c: [u8; 3]) {
        let i = index * 3;
        if i + 3 <= self.userpic.len() {
            self.userpic[i..i + 3].copy_from_slice(&c);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct FileFormat {
    app: String,
    version: u32,
    config: KbState,
}

pub fn save_file(path: &Path, s: &KbState) -> Result<(), String> {
    let f = FileFormat { app: "k86-config".into(), version: 1, config: s.clone() };
    let text = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

pub fn load_file(path: &Path) -> Result<KbState, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let f: FileFormat = serde_json::from_str(&text).map_err(|e| format!("arquivo inválido: {e}"))?;
    let mut s = f.config;
    s.normalize();
    Ok(s)
}

/// Pasta de dados do app (os nomes das macros ficam no computador, como no original).
pub fn data_dir() -> Option<PathBuf> {
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }?;
    Some(base.join("k86-config"))
}

pub fn load_macro_names() -> Vec<String> {
    data_dir()
        .and_then(|d| std::fs::read_to_string(d.join("macro_names.json")).ok())
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
}

pub fn save_macro_names(s: &KbState) {
    if let Some(d) = data_dir() {
        let _ = std::fs::create_dir_all(&d);
        let names: Vec<&str> = s.macros.iter().map(|m| m.name.as_str()).collect();
        if let Ok(t) = serde_json::to_string(&names) {
            let _ = std::fs::write(d.join("macro_names.json"), t);
        }
    }
}

pub fn apply_macro_names(s: &mut KbState, names: &[String]) {
    for (m, n) in s.macros.iter_mut().zip(names) {
        if !n.trim().is_empty() {
            m.name = n.clone();
        }
    }
}
