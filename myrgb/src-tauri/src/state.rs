//! Configuracao do usuario: luz global e de cada grupo, salva em ~/.config/myrgb/state.json.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const GROUPS: [&str; 4] = ["ram", "gabinete", "gpu", "teclado"];

fn def_effect() -> String {
    "static".into()
}
fn def_speed() -> u8 {
    50
}

/// Uma "luz": cor, brilho e efeito. Usada no global e em cada grupo.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Light {
    pub color: String,
    pub brightness: u8,
    #[serde(default = "def_effect")]
    pub effect: String,
    #[serde(default = "def_speed")]
    pub speed: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Group {
    #[serde(flatten)]
    pub light: Light,
    pub follow_global: bool,
}

impl Default for Group {
    fn default() -> Self {
        Group { light: Light::default(), follow_global: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct State {
    pub global: Light,
    pub ram: Group,
    pub gabinete: Group,
    pub gpu: Group,
    #[serde(default)] // configuracoes salvas antes do teclado existir
    pub teclado: Group,
}

impl Default for Light {
    fn default() -> Self {
        Light { color: "FFFFFF".into(), brightness: 100, effect: def_effect(), speed: def_speed() }
    }
}

impl Default for State {
    fn default() -> Self {
        let g = Group::default;
        State { global: Light::default(), ram: g(), gabinete: g(), gpu: g(), teclado: g() }
    }
}

fn path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config"));
    base.join("myrgb").join("state.json")
}

impl State {
    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path();
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&p, json).map_err(|e| e.to_string())
    }

    /// A luz que vale para o grupo: a dele ou a global.
    pub fn light(&self, name: &str) -> &Light {
        let g = match name {
            "ram" => &self.ram,
            "gpu" => &self.gpu,
            "teclado" => &self.teclado,
            _ => &self.gabinete,
        };
        if g.follow_global {
            &self.global
        } else {
            &g.light
        }
    }

    pub fn animated(&self) -> bool {
        GROUPS.iter().any(|g| self.light(g).effect != "static")
    }
}
