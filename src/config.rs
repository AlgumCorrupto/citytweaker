use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// %APPDATA%\CityTweaker\config.json on Windows, ~/.config/CityTweaker/config.json on Linux.
#[derive(Resource, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub game_path: Option<PathBuf>,
    /// PCSX2 textures/SLUS-21355/replacements.
    pub pcsx2_path: Option<PathBuf>,
    pub show_textures: bool,
    pub show_vertex_colors: bool,
    pub show_garage: bool,
    /// Apply the city's global_lighting.gt.
    pub light_props: bool,
    pub light_city: bool,
    pub show_roads: bool,
    pub show_trains: bool,
    pub show_peds: bool,
    /// Draw the AI lines on top of the buildings.
    pub lines_on_top: bool,
    pub show_filter: bool,
    pub show_glows: bool,
    pub show_sun: bool,
    pub show_cones: bool,
    pub show_streaks: bool,
    pub show_reflections: bool,
    pub wetness: f32,
    pub move_speed: f32,
    pub mouse_sensitivity: f32,
}

impl Default for Config {
    fn default() -> Self {
        Self { game_path: None, pcsx2_path: None, show_textures: true, show_vertex_colors: true, show_garage: true, light_props: false, light_city: false, show_roads: true, show_trains: true, show_peds: true, lines_on_top: false, show_filter: true, show_glows: true, show_sun: true, show_cones: true, show_streaks: true, show_reflections: false, wetness: 0.85, move_speed: 40.0, mouse_sensitivity: 0.003 }
    }
}

impl Config {
    fn path() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("CityTweaker").join("config.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = Self::path().ok_or_else(|| std::io::Error::other("no config directory"))?;
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(p, serde_json::to_string_pretty(self)?)
    }
}
