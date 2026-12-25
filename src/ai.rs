//! AI data: traffic and train rails from <city>_city.aib, pedestrian areas from <city>.graph.
use crate::data::Pck;
use bevy::math::Vec3;
use std::collections::HashSet;

pub type Line = [Vec3; 2];

#[derive(Default)]
pub struct Ai {
    /// Lanes and train tracks run from the first point to the second.
    pub roads: Vec<Line>,
    pub trains: Vec<Line>,
    /// Walkable both ways.
    pub peds: Vec<Line>,
}

/// Reads an AIB tagged stream ("TSV1", then u16 tag, u32 length, data).
/// Returns (road lanes, train tracks).
pub fn parse_aib(data: &[u8]) -> Option<(Vec<Line>, Vec<Line>)> {
    if !data.starts_with(b"TSV") {
        return None;
    }
    let (mut nodes, mut rails, mut train) = (Vec::new(), Vec::new(), HashSet::new());
    let mut at = 4;
    while at + 6 <= data.len() {
        let p = Pck(data);
        let (tag, len) = (p.u16(at), p.u32(at + 2) as usize);
        let body = data.get(at + 6..(at + 6).checked_add(len)?)?;
        let b = Pck(body);
        match tag {
            // Node: position, direction, 4 more bytes.
            0x4101 => nodes = (0..len / 28).map(|i| b.vec3(i * 28)).collect(),
            // Rail: ten shorts, the first two are the node ids.
            0x4109 => rails = (0..len / 20).map(|i| [b.u16(i * 20) as usize, b.u16(i * 20 + 2) as usize]).collect(),
            // Road: name, type, centre, rail ids. "xx_hood_rr_..." is a railway.
            0x4103 | 0x4107 => {
                let n = b.u16(0) as usize;
                let name = String::from_utf8_lossy(body.get(2..2 + n)?);
                if name.split('_').nth(2) == Some("rr") {
                    let count_at = 2 + n + 1 + 1 + 12;
                    for i in 0..b.u16(count_at) as usize {
                        train.insert(b.u16(count_at + 2 + i * 2) as usize);
                    }
                }
            }
            _ => {}
        }
        at += 6 + len;
    }
    let (mut roads, mut trains) = (Vec::new(), Vec::new());
    for (i, [a, c]) in rails.into_iter().enumerate() {
        let (Some(&a), Some(&c)) = (nodes.get(a), nodes.get(c)) else { continue };
        if train.contains(&i) { trains.push([a, c]) } else { roads.push([a, c]) }
    }
    Some((roads, trains))
}

/// Reads the text .graph: polygons (sidewalk, corner, ...) joined by shared edges.
/// Returns a line from the middle of each polygon to the middle of each shared edge.
pub fn parse_graph(text: &str) -> Vec<Line> {
    let mut words = text.split_whitespace();
    let (mut vertices, mut edges, mut areas) = (Vec::<Vec3>::new(), Vec::<[usize; 2]>::new(), Vec::new());
    // Ids of the "Name count { a b c }" list that starts after the name.
    fn list<'a>(words: &mut impl Iterator<Item = &'a str>) -> Vec<usize> {
        let n: usize = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
        words.next(); // {
        let ids = words.by_ref().take(n).filter_map(|w| w.parse().ok()).collect();
        words.next(); // }
        ids
    }
    let (mut corners, mut links) = (Vec::new(), Vec::new());
    while let Some(word) = words.next() {
        match word {
            "VertexArray" => {
                let n: usize = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
                words.next();
                let mut next = || words.next().and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
                for _ in 0..n.min(1_000_000) {
                    vertices.push(Vec3::new(next(), next(), next()));
                }
            }
            "Vertex1" => edges.push([words.next().and_then(|w| w.parse().ok()).unwrap_or(0), 0]),
            "Vertex2" => {
                if let Some(e) = edges.last_mut() {
                    e[1] = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
                }
            }
            "Vertices" => corners = list(&mut words),
            "Connections" => links = list(&mut words),
            "Type" => {
                if words.next() != Some("wall") {
                    areas.push((std::mem::take(&mut corners), std::mem::take(&mut links)));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (corners, links) in areas {
        let points: Vec<Vec3> = corners.iter().filter_map(|&i| vertices.get(i).copied()).collect();
        if points.is_empty() {
            continue;
        }
        let centre = points.iter().sum::<Vec3>() / points.len() as f32;
        for [a, b] in links.iter().filter_map(|&i| edges.get(i)) {
            if let (Some(&a), Some(&b)) = (vertices.get(*a), vertices.get(*b)) {
                out.push([centre, (a + b) * 0.5]);
            }
        }
    }
    out
}
