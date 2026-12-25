mod ai;
mod browser;
mod city;
mod config;
mod data;
mod edit;
mod effects;
mod export;
mod pcsx2;
mod preview;
mod reflect;
mod render;
mod session;
mod streaks;
mod texture;
mod ui;
mod viewer;

use bevy::prelude::*;
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window { title: "CityTweaker".into(), ..default() }),
            ..default()
        }))
        .add_plugins((EguiPlugin::default(), render::CityRenderPlugin))
        .insert_resource(config::Config::load())
        .init_resource::<session::Session>()
        .init_resource::<viewer::GeomAssets>()
        .add_systems(Startup, (viewer::setup, preview::setup, ui::startup, reflect::setup))
        .add_systems(Update, (ui::poll, viewer::spawn_city, viewer::apply_toggles, viewer::animate, viewer::spin, effects::face_camera, effects::toggle, viewer::line_depth, viewer::draw_ai, preview::update, viewer::fly, viewer::pick).chain())
        .add_systems(Update, (effects::turn_cards, reflect::update).after(viewer::fly))
        .add_systems(EguiPrimaryContextPass, ui::ui)
        .run();
}
