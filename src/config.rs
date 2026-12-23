use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditorialBorder {
    White,
    Black,
    None,
}

impl Default for EditorialBorder {
    fn default() -> Self {
        Self::White
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiTheme {
    EmeraldRock,
    WarmEditorial,
    CyberNeon,
    CrimsonVelvet,
    RoyalAmethyst,
    SolarGold,
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::EmeraldRock
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CanvasBg {
    Ambient,
    Dark,
    Black,
    Gray,
    Checker,
}

impl CanvasBg {
    pub fn next(self) -> Self {
        match self {
            Self::Ambient => Self::Dark,
            Self::Dark => Self::Black,
            Self::Black => Self::Gray,
            Self::Gray => Self::Checker,
            Self::Checker => Self::Ambient,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ambient => "Cristal",
            Self::Dark => "Oscuro",
            Self::Black => "Negro",
            Self::Gray => "Gris",
            Self::Checker => "Transp.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WheelMode {
    Zoom,
    Navigate,
}

impl WheelMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Zoom => Self::Navigate,
            Self::Navigate => Self::Zoom,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Zoom => "Rueda: Zoom",
            Self::Navigate => "Rueda: Foto",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub window_width: f32,
    pub window_height: f32,
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    pub show_info: bool,
    pub show_hud: bool,
    pub show_filmstrip: bool,
    pub canvas_bg: CanvasBg,
    pub wheel_mode: WheelMode,
    pub lock_zoom_across_images: bool,
    pub confirm_delete: bool,
    pub slideshow_secs: u64,
    pub ui_theme: UiTheme,
    pub editorial_border: EditorialBorder,
    pub show_metadata: bool,
    pub show_minimap: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            window_width: 1200.0,
            window_height: 780.0,
            window_x: None,
            window_y: None,
            show_info: false,
            show_hud: true,
            show_filmstrip: false,
            canvas_bg: CanvasBg::Ambient,
            wheel_mode: WheelMode::Zoom,
            lock_zoom_across_images: false,
            confirm_delete: true,
            slideshow_secs: 3,
            ui_theme: UiTheme::EmeraldRock,
            editorial_border: EditorialBorder::White,
            show_metadata: true,
            show_minimap: true,
        }
    }
}

fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(base.join("RocaVisor").join("config.json"))
}

impl AppConfig {
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}
