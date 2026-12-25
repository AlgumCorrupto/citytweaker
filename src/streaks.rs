//! Light streaks: each lamp leaves a fading trail along the path it took across the screen.
use crate::city::City;
use bevy::prelude::*;
use bevy_egui::egui;
use std::collections::{HashMap, VecDeque};

/// Seconds a trail takes to fade to about a third, and the longest it is kept.
const PERSIST: f32 = 0.55;
const KEEP: f32 = 1.2;
/// Lamps further than this leave no trail.
const RANGE: f32 = 220.0;
/// Visibility rays per frame; each one is tested against the city's triangles.
const RAYS: usize = 8;

#[derive(Default)]
pub struct State {
    trails: HashMap<usize, VecDeque<(egui::Pos2, f64)>>,
    visible: HashMap<usize, bool>,
    next: usize,
    generation: u32,
}

/// Is anything solid between the two points?
fn hidden(city: &City, from: Vec3, to: Vec3) -> bool {
    let distance = from.distance(to);
    let direction = (to - from) / distance.max(0.001);
    city.objects.iter().any(|object| {
        let geom = &city.geoms[object.geom];
        let inverse = object.transform.inverse();
        let (o, d) = (inverse.transform_point3(from), inverse.transform_vector3(direction));
        let (t0, t1) = ((geom.min - o) / d, (geom.max - o) / d);
        let (enter, leave) = (t0.min(t1).max_element().max(0.0), t0.max(t1).min_element());
        // Stop short of the lamp so its own post and head do not hide it.
        if enter > leave || enter > distance - 3.0 {
            return false;
        }
        geom.parts.iter().filter(|p| p.mat.blend == crate::city::Blend::Opaque).any(|part| {
            part.idx.chunks_exact(3).any(|f| {
                let [a, b, c] = [f[0], f[1], f[2]].map(|i| Vec3::from_array(part.pos[i as usize]));
                let (e1, e2) = (b - a, c - a);
                let p = d.cross(e2);
                let det = e1.dot(p);
                if det.abs() < 1e-7 {
                    return false;
                }
                let s = o - a;
                let u = s.dot(p) / det;
                let q = s.cross(e1);
                let v = d.dot(q) / det;
                let t = e2.dot(q) / det;
                u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.5 && t < distance - 3.0
            })
        })
    })
}

pub fn draw(
    painter: &egui::Painter,
    city: &City,
    generation: u32,
    camera: &Camera,
    at: &GlobalTransform,
    now: f64,
    state: &mut State,
) {
    if state.generation != generation {
        *state = State { generation, ..default() };
    }
    let eye = at.translation();
    let near: Vec<(usize, Vec2)> = city
        .lamps
        .iter()
        .enumerate()
        .filter(|(_, l)| l.position.distance_squared(eye) < RANGE * RANGE)
        .filter_map(|(i, l)| Some((i, camera.world_to_viewport(at, l.position).ok()?)))
        .filter(|(_, p)| painter.clip_rect().contains(egui::pos2(p.x, p.y)))
        .collect();
    // New lamps are tested first, then the rest in turn.
    let mut budget = RAYS;
    for &(i, _) in &near {
        if budget > 0 && !state.visible.contains_key(&i) {
            state.visible.insert(i, !hidden(city, eye, city.lamps[i].position));
            budget -= 1;
        }
    }
    for k in 0..budget.min(near.len()) {
        let (i, _) = near[(state.next + k) % near.len()];
        state.visible.insert(i, !hidden(city, eye, city.lamps[i].position));
    }
    state.next = state.next.wrapping_add(budget);

    for (i, p) in near {
        if state.visible.get(&i) != Some(&true) {
            continue;
        }
        let trail = state.trails.entry(i).or_default();
        let p = egui::pos2(p.x, p.y);
        // A jump (teleport, or the lamp coming back into view) starts a new trail.
        if trail.back().is_some_and(|&(q, t)| q.distance(p) > 250.0 || now - t > 0.1) {
            trail.clear();
        }
        trail.push_back((p, now));
    }
    state.trails.retain(|_, trail| {
        while trail.front().is_some_and(|&(_, t)| (now - t) as f32 > KEEP) {
            trail.pop_front();
        }
        !trail.is_empty()
    });
    for trail in state.trails.values() {
        for (&(a, t0), &(b, t1)) in trail.iter().zip(trail.iter().skip(1)) {
            // Only real movement streaks.
            let speed = a.distance(b) / (t1 - t0).max(0.001) as f32;
            if speed < 60.0 {
                continue;
            }
            let age = (now - t1) as f32;
            let glow = (-age / PERSIST).exp() * (speed / 400.0).min(1.0);
            // Hot near the head, orange, then dark red in the tail. Alpha 0 makes egui add.
            let mix = |x: f32, y: f32, k: f32| x + (y - x) * k.clamp(0.0, 1.0);
            let rgb = [(0.45, 1.0, 1.0), (0.07, 0.6, 0.93), (0.01, 0.22, 0.78)]
                .map(|(tail, mid, hot)| mix(mix(tail, mid, glow * 2.0), hot, glow * 2.0 - 1.0));
            let [r, g, bl] = rgb.map(|c| (c * glow * 255.0) as u8);
            let width = 0.6 + 2.4 * glow;
            painter.line_segment([a, b], egui::Stroke::new(width, egui::Color32::from_rgba_premultiplied(r, g, bl, 0)));
        }
    }
}
