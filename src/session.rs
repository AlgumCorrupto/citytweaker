use crate::pcsx2;
use crate::city::{self, City};
use crate::edit::Fit;
use bevy::prelude::*;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

pub enum DialogResult {
    GameDir(PathBuf),
    Pcsx2Dir(PathBuf),
    Export { path: PathBuf, geom: usize },
    ExportTexture { path: PathBuf, texture: usize },
    ImportTexture { texture: usize, image: image::RgbaImage },
    ImportModel { path: PathBuf, name: String },
    Error(String),
}

/// Camera of the model popup.
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self { yaw: 0.6, pitch: -0.35, zoom: 1.0 }
    }
}

/// An image waiting for the user to pick how it fits the texture.
pub struct FitDialog {
    pub texture: usize,
    pub source: image::RgbaImage,
    pub mode: Fit,
    pub preview: Option<bevy_egui::egui::TextureHandle>,
}

#[derive(Resource, Default)]
pub struct Session {
    pub fit: Option<FitDialog>,
    /// Model shown in the popup, index into `city.geoms`.
    pub model_view: Option<usize>,
    pub orbit: Orbit,
    /// Bumped every time the city is (re)spawned.
    pub generation: u32,
    /// Move the camera to the city on the next spawn (not after an edit).
    pub reframe: bool,
    pub city: Option<City>,
    pub loading: Option<Mutex<Receiver<Result<City, String>>>>,
    pub dialog: Option<Mutex<Receiver<Option<DialogResult>>>>,
    pub cities: Vec<PathBuf>,
    /// Set when a new city arrived and still has to be spawned.
    pub spawn_pending: bool,
    /// Index into `city.objects`.
    pub selected: Option<usize>,
    pub menu_at: Option<Vec2>,
    pub show_welcome: bool,
    pub show_settings: bool,
    pub show_textures: bool,
    pub show_sky: bool,
    pub show_browser: bool,
    /// Object the camera should fly to.
    pub go_to: Option<usize>,
    pub ui_has_pointer: bool,
    pub ui_has_keyboard: bool,
    pub status: String,
}

impl Session {
    pub fn load(&mut self, path: PathBuf, replacements: Option<PathBuf>) {
        if self.loading.is_some() {
            return;
        }
        let (tx, rx) = channel();
        self.status = format!("Loading {}...", path.display());
        std::thread::spawn(move || {
            let city = city::load(&path).map(|mut city| {
                if let Some(dir) = replacements.filter(|d| d.is_dir()) {
                    let note = pcsx2::apply(&dir, &mut city.textures);
                    city.warnings.push(note);
                }
                city
            });
            tx.send(city)
        });
        self.loading = Some(Mutex::new(rx));
    }

    /// Runs a file dialog on its own thread so rendering keeps going.
    pub fn open_dialog(&mut self, dialog: impl FnOnce() -> Option<DialogResult> + Send + 'static) {
        if self.dialog.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(dialog()));
        self.dialog = Some(Mutex::new(rx));
    }
}
