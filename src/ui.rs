use crate::browser::{self, Action};
use crate::city;
use crate::streaks;
use crate::config::Config;
use crate::edit::{self, Fit};
use crate::export;
use crate::pcsx2;
use crate::preview::{self, PreviewTarget};
use crate::session::{DialogResult, FitDialog, Orbit, Session};
use crate::viewer::CityCamera;
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use std::collections::HashMap;
use std::sync::mpsc::TryRecvError;

/// Side of a thumbnail in the texture browser.
const CELL: f32 = 128.0;

fn save(config: &Config, session: &mut Session) {
    if let Err(e) = config.save() {
        session.status = format!("Could not save config: {e}");
    }
}

pub fn scan(config: &Config, session: &mut Session) {
    session.cities = config.game_path.as_deref().map(city::find_cities).unwrap_or_default();
}

pub fn startup(config: Res<Config>, mut session: ResMut<Session>) {
    session.show_welcome = true;
    scan(&config, &mut session);
}

/// Collects finished background work.
pub fn poll(mut session: ResMut<Session>, mut config: ResMut<Config>) {
    let loaded = session.loading.as_ref().map(|rx| rx.lock().unwrap().try_recv());
    match loaded {
        Some(Ok(Ok(city))) => {
            session.status = format!("{}: {} objects, {} textures. {}", city.name, city.objects.len(), city.textures.len(), city.warnings.join("; "));
            session.city = Some(city);
            session.selected = None;
            session.menu_at = None;
            session.show_textures = false;
            session.spawn_pending = true;
            session.reframe = true;
            session.model_view = None;
            session.fit = None;
            session.loading = None;
        }
        Some(Ok(Err(e))) => {
            session.status = e;
            session.loading = None;
        }
        Some(Err(TryRecvError::Disconnected)) => {
            session.status = "Loading failed, see the terminal.".into();
            session.loading = None;
        }
        _ => {}
    }

    let answer = session.dialog.as_ref().map(|rx| rx.lock().unwrap().try_recv());
    match answer {
        Some(Ok(result)) => {
            session.dialog = None;
            match result {
                Some(DialogResult::GameDir(dir)) => {
                    config.game_path = Some(dir);
                    save(&config, &mut session);
                    scan(&config, &mut session);
                }
                Some(DialogResult::Export { path, geom }) => {
                    let done = session.city.as_ref().and_then(|c| c.geoms.get(geom).map(|g| export::export(&path, g, &c.textures)));
                    session.status = match done {
                        Some(Ok(())) => format!("Exported {}", path.display()),
                        Some(Err(e)) => format!("Export failed: {e}"),
                        None => "Nothing to export".into(),
                    };
                }
                Some(DialogResult::ExportTexture { path, texture }) => {
                    let done = session.city.as_ref().and_then(|c| c.textures.get(texture)).map(|t| {
                        image::save_buffer(&path, &t.rgba, t.w as u32, t.h as u32, image::ExtendedColorType::Rgba8)
                    });
                    session.status = match done {
                        Some(Ok(())) => format!("Exported {}", path.display()),
                        Some(Err(e)) => format!("Export failed: {e}"),
                        None => "Nothing to export".into(),
                    };
                }
                Some(DialogResult::ImportTexture { texture, image }) => {
                    session.fit = Some(FitDialog { texture, source: image, mode: Fit::Fill, preview: None });
                }
                Some(DialogResult::ImportModel { path, name }) => {
                    let done = session.city.as_mut().map(|c| edit::replace_model(c, &name, &path));
                    session.status = match done {
                        Some(Ok(n)) => {
                            session.spawn_pending = true;
                            format!("Replaced {name} ({n} variants). Not written to the game files.")
                        }
                        Some(Err(e)) => format!("Import failed: {e}"),
                        None => "No city loaded".into(),
                    };
                }
                Some(DialogResult::Pcsx2Dir(dir)) => {
                    session.status = format!("PCSX2 replacements folder: {}", dir.display());
                    // A city that is already open picks them up straight away.
                    if let Some(city) = session.city.as_mut() {
                        session.status = pcsx2::apply(&dir, &mut city.textures);
                        session.spawn_pending = true;
                    }
                    config.pcsx2_path = Some(dir);
                    save(&config, &mut session);
                }
                Some(DialogResult::Error(e)) => session.status = e,
                None => {}
            }
        }
        Some(Err(TryRecvError::Disconnected)) => session.dialog = None,
        _ => {}
    }
}

/// Writes into the folder from Options; asks (and opens Options) if there is none.
fn export_pcsx2(config: &Config, session: &mut Session, textures: Vec<usize>) {
    let Some(dir) = config.pcsx2_path.clone() else {
        session.show_settings = true;
        session.status = "Set the PCSX2 replacements folder in Options, then export again.".into();
        return;
    };
    let done = session.city.as_ref().map(|c| -> Result<usize, String> {
        // The folder may not exist yet, or was removed since it was chosen.
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        textures.iter().filter_map(|&i| c.textures.get(i)).try_fold(0, |n, t| pcsx2::export(&dir, t).map(|m| n + m))
    });
    session.status = match done {
        Some(Ok(n)) => format!("Wrote {n} PCSX2 replacement files to {}", dir.display()),
        Some(Err(e)) => format!("PCSX2 export failed: {e}"),
        None => "No city loaded".into(),
    };
}

fn city_list(ui: &mut egui::Ui, session: &mut Session, replacements: Option<std::path::PathBuf>) {
    if session.cities.is_empty() {
        ui.label("No city .pck found. Set the game path in Options.");
        return;
    }
    let mut chosen = None;
    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
        for path in &session.cities {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            if ui.button(name.as_ref()).clicked() {
                chosen = Some(path.clone());
            }
        }
    });
    if let Some(path) = chosen {
        session.show_welcome = false;
        session.load(path, replacements);
    }
}

pub fn ui(
    mut contexts: EguiContexts,
    mut session: ResMut<Session>,
    mut config: ResMut<Config>,
    camera: Single<(&Camera, &GlobalTransform), With<CityCamera>>,
    mut thumbnails: Local<HashMap<usize, egui::TextureHandle>>,
    mut thumbnail_generation: Local<u32>,
    preview_target: Res<PreviewTarget>,
    mut assets: Local<browser::State>,
    mut trails: Local<streaks::State>,
    time: Res<Time>,
    mut exit: MessageWriter<AppExit>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let session = &mut *session;

    // Painted first, so it tints the city and every panel stays above it.
    if let Some([r, g, b, a]) = session.city.as_ref().and_then(|c| c.effects.filter_colour()).filter(|_| config.show_filter) {
        let colour = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
        ctx.layer_painter(egui::LayerId::background()).rect_filled(ctx.content_rect(), 0.0, colour);
    }

    egui::TopBottomPanel::top("menu").show(&ctx, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("View", |ui| {
                // Copies, so the config is only marked changed on a real change.
                let (mut tex, mut cpv) = (config.show_textures, config.show_vertex_colors);
                let mut garage = config.show_garage;
                let a = ui.checkbox(&mut tex, "Textures").changed();
                let b = ui.checkbox(&mut cpv, "Vertex colors").changed();
                let c = ui.checkbox(&mut garage, "Garage props").changed();
                let (mut lp, mut lc) = (config.light_props, config.light_city);
                let d = ui.checkbox(&mut lp, "Game lighting on props").changed();
                let e = ui.checkbox(&mut lc, "Game lighting on city").changed();
                ui.separator();
                let mut lines = [config.show_roads, config.show_trains, config.show_peds, config.lines_on_top];
                let labels = ["Road lanes (cyan)", "Train lines (orange)", "Pedestrian paths (magenta)", "Lines through walls"];
                let mut f = false;
                for (on, label) in lines.iter_mut().zip(labels) {
                    f |= ui.checkbox(on, label).changed();
                }
                if f {
                    [config.show_roads, config.show_trains, config.show_peds, config.lines_on_top] = lines;
                    save(&config, session);
                }
                ui.separator();
                let mut fx = [config.show_filter, config.show_glows, config.show_sun, config.show_cones, config.show_streaks, config.show_reflections];
                let mut g = false;
                let names = ["Color filter", "Lamp glows", "Sun and stars", "Light cones", "Light streaks", "Wet road reflections"];
                for (on, label) in fx.iter_mut().zip(names) {
                    g |= ui.checkbox(on, label).changed();
                }
                let mut wetness = config.wetness;
                if ui.add(egui::Slider::new(&mut wetness, 0.0..=1.0).text("Wetness")).changed() {
                    config.wetness = wetness;
                    g = true;
                }
                if g {
                    [config.show_filter, config.show_glows, config.show_sun, config.show_cones, config.show_streaks, config.show_reflections] = fx;
                    save(&config, session);
                }
                if a || b || c || d || e {
                    config.light_props = lp;
                    config.light_city = lc;
                    config.show_garage = garage;
                    config.show_textures = tex;
                    config.show_vertex_colors = cpv;
                    save(&config, session);
                }
            });
            if ui.button("Options").clicked() {
                session.show_settings = true;
            }
            ui.menu_button("City", |ui| city_list(ui, session, config.pcsx2_path.clone()));
            ui.menu_button("PCSX2", |ui| {
                if ui.button("Export all replaced textures...").clicked() {
                    let textures: Vec<usize> = session.city.as_ref().map_or_else(Vec::new, |c| {
                        (0..c.textures.len()).filter(|&i| c.textures[i].hires.is_some()).collect()
                    });
                    if textures.is_empty() {
                        session.status = "No replaced textures yet.".into();
                    } else {
                        export_pcsx2(&config, session, textures);
                    }
                    ui.close();
                }
            });
            if ui.selectable_label(session.show_sky, "Sky").clicked() {
                if session.city.is_some() {
                    session.show_sky = !session.show_sky;
                    session.show_browser = false;
                } else {
                    session.status = "Load a city first.".into();
                }
            }
            if ui.selectable_label(session.show_browser, "Search").clicked() {
                if session.city.is_some() {
                    session.show_browser = !session.show_browser;
                    session.show_welcome = false;
                    session.menu_at = None;
                } else {
                    session.status = "Load a city first.".into();
                }
            }
            if ui.button("Quit").clicked() {
                exit.write(AppExit::Success);
            }
        });
    });

    egui::TopBottomPanel::bottom("status").show(&ctx, |ui| {
        ui.horizontal(|ui| {
            if session.loading.is_some() {
                ui.spinner();
            }
            ui.label(&session.status);
        });
    });

    if session.show_welcome {
        let mut open = true;
        egui::Window::new("Welcome to CityTweaker").open(&mut open).collapsible(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
            if ui.button("Open options").clicked() {
                session.show_settings = true;
            }
            ui.separator();
            ui.label("Which city do you want to inspect?");
            city_list(ui, session, config.pcsx2_path.clone());
        });
        session.show_welcome &= open;
    }

    if session.show_settings {
        let mut open = true;
        egui::Window::new("Options").open(&mut open).collapsible(false).show(&ctx, |ui| {
            let path = config.game_path.as_ref().map_or("(not set)".into(), |p| p.display().to_string());
            ui.label(format!("Game path: {path}"));
            if ui.button("Browse...").clicked() {
                session.open_dialog(|| rfd::FileDialog::new().set_title("Game folder").pick_folder().map(DialogResult::GameDir));
            }
            ui.separator();
            ui.label("Texture replacement folder (PCSX2):");
            let mut path = config.pcsx2_path.as_ref().map_or_else(String::new, |p| p.display().to_string());
            let field = ui.add(egui::TextEdit::singleline(&mut path).desired_width(360.0).hint_text("Type, paste or browse"));
            if field.changed() {
                config.pcsx2_path = (!path.is_empty()).then(|| path.into());
            }
            if field.lost_focus() {
                save(&config, session);
            }
            ui.weak("Usually <PCSX2 folder>/textures/SLUS-21355/replacements");
            if ui.button("Browse replacement folder...").clicked() {
                session.open_dialog(|| {
                    rfd::FileDialog::new().set_title("Texture replacement folder").pick_folder().map(DialogResult::Pcsx2Dir)
                });
            }
            ui.separator();
            let (mut speed, mut sens) = (config.move_speed, config.mouse_sensitivity);
            let a = ui.add(egui::Slider::new(&mut speed, 2.0..=1000.0).logarithmic(true).text("Move speed"));
            let b = ui.add(egui::Slider::new(&mut sens, 0.0005..=0.01).text("Mouse sensitivity"));
            if a.changed() || b.changed() {
                config.move_speed = speed;
                config.mouse_sensitivity = sens;
            }
            if a.drag_stopped() || b.drag_stopped() {
                save(&config, session);
            }
        });
        session.show_settings = open;
    }

    let Some(city) = &session.city else {
        session.ui_has_pointer = ctx.wants_pointer_input() || ctx.is_pointer_over_area();
        session.ui_has_keyboard = ctx.wants_keyboard_input();
        return Ok(());
    };
    if *thumbnail_generation != session.generation {
        thumbnails.clear();
        *thumbnail_generation = session.generation;
    }

    let mut export_request = None;
    let mut texture_export = None;
    let mut texture_import = None;
    let mut replacement_export = None;
    let mut model_import = None;
    if session.show_browser {
        let generation = session.generation;
        let action = egui::CentralPanel::default()
            .show(&ctx, |ui| browser::show(ui, city, generation, &mut assets, &mut thumbnails))
            .inner;
        match action {
            Some(Action::ViewModel(geom)) => {
                session.model_view = Some(geom);
                session.orbit = Orbit::default();
            }
            Some(Action::GoTo(object)) => {
                session.go_to = Some(object);
                session.selected = Some(object);
                session.show_browser = false;
            }
            Some(Action::ExportModel(geom, name)) => export_request = Some((geom, name)),
            Some(Action::ReplaceModel(name)) => model_import = Some(name),
            Some(Action::ExportTexture(t)) => texture_export = Some(t),
            Some(Action::ReplaceTexture(t)) => texture_import = Some(t),
            Some(Action::Pcsx2(t)) => replacement_export = Some(t),
            None => {}
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            session.show_browser = false;
        }
    }
    // The dome is made of several textures; each can be swapped here.
    if session.show_sky {
        let mut open = true;
        let mut seen = std::collections::HashSet::new();
        let pieces: Vec<(usize, &str)> = city
            .sky
            .iter()
            .filter_map(|p| Some((p.mat.tex?, if p.mat.blend == city::Blend::Opaque { "backdrop" } else { "clouds" })))
            .filter(|(t, _)| seen.insert(*t))
            .collect();
        egui::Window::new("Skydome textures").open(&mut open).default_size([420.0, 480.0]).show(&ctx, |ui| {
            if pieces.is_empty() {
                ui.label("This city has no sky textures.");
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("sky_grid").num_columns(2).spacing([12.0, 12.0]).show(ui, |ui| {
                    for (n, &(id, kind)) in pieces.iter().enumerate() {
                        let t = &city.textures[id];
                        let handle = thumbnails.entry(id).or_insert_with(|| {
                            let image = egui::ColorImage::from_rgba_unmultiplied([t.w, t.h], &t.rgba);
                            ui.ctx().load_texture(format!("tex{id}"), image, egui::TextureOptions::LINEAR)
                        });
                        let k = 160.0 / t.w.max(t.h).max(1) as f32;
                        ui.image((handle.id(), egui::vec2(t.w as f32 * k, t.h as f32 * k)));
                        ui.vertical(|ui| {
                            ui.label(format!("Piece {} ({kind}, {}x{})", n + 1, t.w, t.h));
                            if ui.button("Replace...").clicked() {
                                texture_import = Some(id);
                            }
                            if ui.button("Export PNG").clicked() {
                                texture_export = Some(id);
                            }
                            if ui.button("Export PCSX2 replacement").clicked() {
                                replacement_export = Some(id);
                            }
                        });
                        ui.end_row();
                    }
                });
            });
        });
        session.show_sky = open;
    }
    if config.show_streaks && !session.show_browser {
        // Clipped to what the panels leave free.
        let painter = ctx.layer_painter(egui::LayerId::background()).with_clip_rect(ctx.available_rect());
        let now = time.elapsed_secs_f64();
        streaks::draw(&painter, city, session.generation, camera.0, camera.1, now, &mut trails);
    }
    if let Some(object) = session.selected.filter(|_| !session.show_browser).and_then(|i| city.objects.get(i)) {
        let geom = &city.geoms[object.geom];

        // Outline of the selection: the 12 edges of its bounding box.
        let corner = |i: usize| {
            let pick = |bit: usize, a: f32, b: f32| if i & bit != 0 { b } else { a };
            let local = Vec3::new(pick(1, geom.min.x, geom.max.x), pick(2, geom.min.y, geom.max.y), pick(4, geom.min.z, geom.max.z));
            camera.0.world_to_viewport(camera.1, object.transform.transform_point3(local)).ok().map(|p| egui::pos2(p.x, p.y))
        };
        let painter = ctx.layer_painter(egui::LayerId::background());
        for i in 0..8 {
            for bit in [1, 2, 4] {
                if i & bit == 0 {
                    if let (Some(a), Some(b)) = (corner(i), corner(i | bit)) {
                        painter.line_segment([a, b], egui::Stroke::new(1.5_f32, egui::Color32::YELLOW));
                    }
                }
            }
        }

        if let Some(at) = session.menu_at {
            let mut close = false;
            egui::Area::new(egui::Id::new("piece_menu")).order(egui::Order::Foreground).fixed_pos([at.x, at.y]).show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.strong(&geom.name);
                    if ui.button("Browse textures").clicked() {
                        session.show_textures = true;
                        close = true;
                    }
                    if ui.button("View model...").clicked() {
                        session.model_view = Some(object.geom);
                        session.orbit = Orbit::default();
                        close = true;
                    }
                });
            });
            if close {
                session.menu_at = None;
            }
        }

        if session.show_textures {
            let mut list: Vec<(usize, &str)> = Vec::new();
            for part in &geom.parts {
                let base = part.mat.tex.map(|t| (t, part.mat.role));
                let detail = part.mat.detail.map(|d| (d.0, "road detail"));
                let frames = part.mat.anim.into_iter().flat_map(|a| city.animations[a].frames.iter().map(|&t| (t, "animation frame")));
                for entry in [base, detail].into_iter().flatten().chain(frames) {
                    if !list.iter().any(|&(t, _)| t == entry.0) {
                        list.push(entry);
                    }
                }
            }
            let mut open = true;
            egui::Window::new(format!("Textures: {}", geom.name)).id(egui::Id::new("textures")).open(&mut open).default_size([560.0, 500.0]).show(&ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    // As many columns as the window is wide.
                    let spacing = ui.spacing().item_spacing.x;
                    let columns = (((ui.available_width() + spacing) / (CELL + spacing)) as usize).max(1);
                    egui::Grid::new("texture_grid").num_columns(columns).min_col_width(CELL).max_col_width(CELL).show(ui, |ui| {
                        for (n, (id, role)) in list.into_iter().enumerate() {
                            let t = &city.textures[id];
                            let handle = thumbnails.entry(id).or_insert_with(|| {
                                let image = egui::ColorImage::from_rgba_unmultiplied([t.w, t.h], &t.rgba);
                                ui.ctx().load_texture(format!("tex{id}"), image, egui::TextureOptions::LINEAR)
                            });
                            ui.vertical(|ui| {
                                ui.set_width(CELL);
                                let scale = CELL / t.w.max(t.h).max(1) as f32;
                                let size = egui::vec2(t.w as f32 * scale, t.h as f32 * scale);
                                // A square slot, so the labels of a row line up.
                                let (slot, response) = ui.allocate_exact_size(egui::Vec2::splat(CELL), egui::Sense::click());
                                egui::Image::new((handle.id(), size)).paint_at(ui, egui::Rect::from_center_size(slot.center(), size));
                                response
                                    .on_hover_text(format!("{role}: {}\nRight click to export or replace", t.label))
                                    .context_menu(|ui| {
                                        if ui.button("Export texture").clicked() {
                                            texture_export = Some(id);
                                            ui.close();
                                        }
                                        if ui.button("Replace texture").clicked() {
                                            texture_import = Some(id);
                                            ui.close();
                                        }
                                        if ui.button("Export PCSX2 replacement").clicked() {
                                            replacement_export = Some(id);
                                            ui.close();
                                        }
                                    });
                                ui.add(egui::Label::new(&t.label).wrap());
                                ui.weak(role);
                            });
                            if (n + 1) % columns == 0 {
                                ui.end_row();
                            }
                        }
                    });
                });
            });
            session.show_textures = open;
        }
    }

    // Model popup.
    if let Some((index, geom)) = session.model_view.and_then(|i| Some((i, city.geoms.get(i)?))) {
        let mut open = true;
        egui::Window::new(format!("Model: {}", geom.name)).id(egui::Id::new("model")).open(&mut open).collapsible(false).resizable(false).show(&ctx, |ui| {
            let size = egui::vec2(preview::SIZE as f32 * 0.625, preview::SIZE as f32 * 0.625);
            let view = ui.add(egui::Image::new((preview_target.0, size)).sense(egui::Sense::click_and_drag()));
            if view.dragged() {
                let d = view.drag_delta();
                session.orbit.yaw -= d.x * 0.01;
                session.orbit.pitch = (session.orbit.pitch - d.y * 0.01).clamp(-1.55, 1.55);
            }
            if view.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                session.orbit.zoom = (session.orbit.zoom * (-scroll * 0.003).exp()).clamp(0.2, 5.0);
            }
            let triangles: usize = geom.parts.iter().map(|p| p.idx.len() / 3).sum();
            ui.label(format!("{triangles} triangles. Drag to rotate, scroll to zoom."));
            ui.horizontal(|ui| {
                if ui.button("Export to glTF/GLB").clicked() {
                    export_request = Some((index, geom.name.clone()));
                }
                if ui.button("Replace with glTF/GLB").clicked() {
                    model_import = Some(geom.name.clone());
                }
            });
        });
        if !open {
            session.model_view = None;
        }
    }

    // Object fit dialog. Apply is handled after the window, it changes the city.
    let mut apply = false;
    let mut cancel = false;
    if let Some(dialog) = session.fit.as_mut() {
        if let Some(t) = city.textures.get(dialog.texture) {
            let (w, h) = (t.w as u32, t.h as u32);
            egui::Window::new("Replace texture").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
                let (sw, sh) = dialog.source.dimensions();
                ui.label(format!("Image {sw}x{sh} into texture {w}x{h}"));
                ui.label("Object fit:");
                for (mode, name, help) in Fit::ALL {
                    if ui.radio_value(&mut dialog.mode, mode, format!("{name}: {help}")).changed() {
                        dialog.preview = None;
                    }
                }
                let handle = dialog.preview.get_or_insert_with(|| {
                    let fitted = edit::fit(&dialog.source, w, h, dialog.mode);
                    let image = egui::ColorImage::from_rgba_unmultiplied([t.w, t.h], fitted.as_raw());
                    ui.ctx().load_texture("fit_preview", image, egui::TextureOptions::LINEAR)
                });
                let scale = (256.0 / w.max(h) as f32).min(4.0);
                ui.image((handle.id(), egui::vec2(w as f32 * scale, h as f32 * scale)));
                ui.label("Changes every model that uses this texture.");
                ui.horizontal(|ui| {
                    apply = ui.button("Apply").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        } else {
            cancel = true;
        }
    }

    if let Some(texture) = texture_export {
        session.open_dialog(move || {
            rfd::FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name(format!("texture_{texture}.png"))
                .save_file()
                .map(|path| DialogResult::ExportTexture { path, texture })
        });
    }
    if let Some(texture) = replacement_export {
        export_pcsx2(&config, session, vec![texture]);
    }
    if let Some(texture) = texture_import {
        session.open_dialog(move || {
            let path = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "bmp", "tga"]).pick_file()?;
            Some(match image::open(&path) {
                Ok(image) => DialogResult::ImportTexture { texture, image: image.into_rgba8() },
                Err(e) => DialogResult::Error(format!("Could not read {}: {e}", path.display())),
            })
        });
    }
    if let Some(name) = model_import {
        session.open_dialog(move || {
            rfd::FileDialog::new()
                .add_filter("glTF", &["glb", "gltf"])
                .pick_file()
                .map(|path| DialogResult::ImportModel { path, name })
        });
    }

    if let Some((geom, name)) = export_request {
        session.open_dialog(move || {
            rfd::FileDialog::new()
                .add_filter("glTF binary", &["glb"])
                .add_filter("glTF", &["gltf"])
                .set_file_name(format!("{name}.glb"))
                .save_file()
                .map(|path| DialogResult::Export { path, geom })
        });
    }

    if apply {
        if let (Some(dialog), Some(city)) = (session.fit.take(), session.city.as_mut()) {
            if let Some(t) = city.textures.get_mut(dialog.texture) {
                t.rgba = edit::fit(&dialog.source, t.w as u32, t.h as u32, dialog.mode).into_raw();
                t.label = format!("replaced ({}x{})", t.w, t.h);
                let k = edit::hires_scale(&dialog.source, t.w as u32, t.h as u32, dialog.mode);
                t.hires = Some(edit::fit(&dialog.source, t.w as u32 * k, t.h as u32 * k, dialog.mode));
                t.source = None;
                session.spawn_pending = true;
                session.status = "Texture replaced. Not written to the game files.".into();
            }
        }
    } else if cancel {
        session.fit = None;
    }

    // Nothing behind the browser reacts to the mouse or keys.
    session.ui_has_pointer = session.show_browser || ctx.wants_pointer_input() || ctx.is_pointer_over_area();
    session.ui_has_keyboard = session.show_browser || ctx.wants_keyboard_input();
    Ok(())
}
