//! Reading the picked round face from SolidCraft's replies.

use std::f64::consts::TAU;

use serde_json::Value;

use crate::common::{PlanError, field};

pub const KEY: &str = "face";
const PICK: &str = "pick the outside of a cylinder or a cone";

pub type Vec3 = [f64; 3];

pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `a + b * by`
pub fn along(a: Vec3, b: Vec3, by: f64) -> Vec3 {
    [0, 1, 2].map(|i| a[i] + b[i] * by)
}

fn unit(a: Vec3) -> Option<Vec3> {
    let length = dot(a, a).sqrt();
    (length.is_finite() && length > 1e-9).then(|| a.map(|c| c / length))
}

fn vec3(v: &Value) -> Option<Vec3> {
    let v = v.as_array().filter(|v| v.len() == 3)?;
    Some([v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?])
}

/// The picked face: its body and index.
pub fn picked(params: &Value) -> Result<(String, u64), PlanError> {
    let pick = match &params[KEY] {
        Value::Array(a) if a.len() == 1 => &a[0],
        pick @ Value::Object(_) => pick,
        _ => return Err(field(KEY, PICK)),
    };
    match (pick["body"].as_str(), pick["index"].as_u64()) {
        (Some(body), Some(index)) if pick["type"] == "face" => Ok((body.to_string(), index)),
        _ => Err(field(KEY, PICK)),
    }
}

/// A cylinder or a frustum that goes all the way round, from `start` along `axis`.
#[derive(Debug, Clone, PartialEq)]
pub struct Round {
    pub start: Vec3,
    pub axis: Vec3,
    /// Square to the axis: where the angle round it is 0, and where it is a quarter turn.
    pub x: Vec3,
    pub y: Vec3,
    pub length: f64,
    /// The radius at the start and at the end.
    pub radii: (f64, f64),
    /// The area that holes, slots or parts standing on it take off the full face, 0 for none.
    pub missing: f64,
    /// Points on the outlines of those, as the angle round the axis and the distance along it.
    pub marks: Vec<(f64, f64)>,
}

impl Round {
    pub fn radius(&self, at: f64) -> f64 {
        self.radii.0 + (self.radii.1 - self.radii.0) * at / self.length
    }

    pub fn point(&self, angle: f64, at: f64, radius: f64) -> Vec3 {
        let on_axis = along(self.start, self.axis, at);
        along(
            along(on_axis, self.x, radius * angle.cos()),
            self.y,
            radius * angle.sin(),
        )
    }
}

/// The faces an edge lies between: `a|b`, where a name may hold `|` inside brackets.
fn edge_faces(name: &str) -> Vec<&str> {
    let (mut depth, mut start, mut faces) = (0, 0, Vec::new());
    for (i, c) in name.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '|' if depth == 0 => {
                faces.push(&name[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    faces.push(&name[start..]);
    faces
}

/// Face `index` from the replies of `model.faces` and `model.edges`.
pub fn round(faces: &Value, edges: &Value, index: u64) -> Result<Round, PlanError> {
    let pick = || field(KEY, PICK);
    let face = faces["faces"]
        .as_array()
        .and_then(|all| all.iter().find(|f| f["index"].as_u64() == Some(index)))
        .ok_or_else(pick)?;
    // A point on the axis, the axis, and the radius there and per mm along it.
    let (origin, axis, radius, slope) = if let Some(c) = face.get("cylinder") {
        let radius = c["radius"].as_f64().ok_or_else(pick)?;
        (&c["origin"], &c["axis"], radius, 0.0)
    } else if let Some(c) = face.get("cone") {
        let half = c["half_angle_deg"].as_f64().ok_or_else(pick)?;
        (&c["apex"], &c["axis"], 0.0, half.to_radians().tan())
    } else {
        return Err(pick());
    };
    let origin = vec3(origin).ok_or_else(pick)?;
    let axis = vec3(axis).and_then(unit).ok_or_else(pick)?;
    let name = face["name"].as_str().ok_or_else(pick)?;

    // From where to where along the axis a face goes.
    let range = |name: &str| {
        let ends = edges["edges"].as_array().into_iter().flatten();
        ends.filter(|e| {
            e["name"]
                .as_str()
                .is_some_and(|n| edge_faces(n).contains(&name))
        })
        .flat_map(|e| ["start", "mid", "end"].map(|k| vec3(&e[k])))
        .flatten()
        .map(|p| dot(along(p, origin, -1.0), axis))
        .fold((f64::MAX, f64::MIN), |(lo, hi), at| {
            (lo.min(at), hi.max(at))
        })
    };
    let (lo, hi) = range(name);
    if hi - lo < 1e-6 {
        return Err(pick());
    }
    let radii = (radius + slope * lo, radius + slope * hi);
    // The world axis least along the face's axis, made square to it.
    let world = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        .into_iter()
        .min_by(|a, b| dot(*a, axis).abs().total_cmp(&dot(*b, axis).abs()))
        .and_then(|w| unit(along(w, axis, -dot(w, axis))))
        .ok_or_else(pick)?;
    // Anything that touches the face takes area off the full one.
    let slant = (hi - lo).hypot(radii.1 - radii.0);
    let full = TAU * (radii.0 + radii.1) / 2.0 * slant;
    let area = face["area"].as_f64().ok_or_else(pick)?;
    let mut missing = full - area;
    let mut strips = vec![name];
    if missing > full * 1e-5 {
        // Ribs from end to end split it into strips, `F1:side#1` and `F1:side#2`.
        let whole = |name: &str| name.split('#').next().map(str::to_string);
        for other in faces["faces"].as_array().into_iter().flatten() {
            let (Some(other), Some(area)) = (other["name"].as_str(), other["area"].as_f64()) else {
                continue;
            };
            let (from, to) = range(other);
            let within = from > lo - 1e-6 && to < hi + 1e-6 && from < to;
            if other != name && whole(other) == whole(name) && within {
                missing -= area;
                strips.push(other);
            }
        }
    }
    if missing.abs() <= full * 1e-5 {
        missing = 0.0;
    }
    let y = cross(axis, world);
    let mut marks = Vec::new();
    if missing != 0.0 {
        for edge in edges["edges"].as_array().into_iter().flatten() {
            let beside = edge["name"].as_str().map(edge_faces).unwrap_or_default();
            // The seam lies between the face and itself.
            if beside.len() < 2 || !beside.iter().any(|f| strips.contains(f)) {
                continue;
            }
            for p in ["start", "mid", "end"]
                .iter()
                .filter_map(|k| vec3(&edge[*k]))
            {
                let from = along(p, origin, -1.0);
                let at = dot(from, axis);
                if at - lo > 0.3 && hi - at > 0.3 {
                    marks.push((dot(from, y).atan2(dot(from, world)), at - lo));
                }
            }
        }
    }
    Ok(Round {
        start: along(origin, axis, lo),
        axis,
        x: world,
        y,
        length: hi - lo,
        radii,
        missing,
        marks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cone(area: f64) -> Value {
        json!({"faces": [{"index": 0, "name": "F1:side", "area": area,
            "cone": {"apex": [0, 0, 150], "axis": [0, 0, -1], "half_angle_deg": 9.462322208025617}}]})
    }

    fn edges() -> Value {
        json!({"edges": [
            {"name": "F1:side", "start": [15, 0, 60], "mid": [20, 0, 30], "end": [25, 0, 0]},
            {"name": "F1:side|F1:top", "start": [15, 0, 60], "mid": [-15, 0, 60], "end": [15, 0, 60]},
            {"name": "F2:side|F2:top", "start": [15, 0, 90], "mid": [-15, 0, 90], "end": [15, 0, 90]}
        ]})
    }

    #[test]
    fn a_cone_is_read_from_its_apex() {
        let round = round(&cone(7643.8248), &edges(), 0).unwrap();
        assert!((round.length - 60.0).abs() < 1e-9);
        assert!((round.radii.0 - 15.0).abs() < 1e-9 && (round.radii.1 - 25.0).abs() < 1e-9);
        let p = round.point(0.7, 60.0, round.radius(60.0));
        assert!((p[0].hypot(p[1]) - 25.0).abs() < 1e-9 && p[2].abs() < 1e-9);
        assert!((dot(cross(round.x, round.y), round.axis) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn a_missing_piece_is_measured_and_rounding_is_not_one() {
        let missing = |area| round(&cone(area), &edges(), 0).unwrap().missing;
        assert!((missing(7600.0) - 43.8248).abs() < 1e-3);
        assert_eq!(missing(7643.82), 0.0);
    }

    #[test]
    fn strips_of_one_face_count_together_but_not_what_a_groove_parts() {
        let side = |index, name, area| json!({"index": index, "name": name, "area": area, "cylinder": {"origin": [0, 0, 0], "axis": [0, 0, 1], "radius": 10}});
        let edge = |name, lo, hi| json!({"name": name, "start": [10, 0, lo], "end": [10, 0, hi]});
        let faces = json!({"faces": [
            side(0, "F1:side#1", 300.0), side(1, "F1:side#2", 900.0), side(2, "F1:side#3", 500.0)]});
        let edges = json!({"edges": [
            edge("F1:side#1|F2:+y", 0, 20), edge("F1:side#2|F2:-y", 0, 20), edge("F1:side#3|F1:top", 25, 40)]});
        let round = round(&faces, &edges, 1).unwrap();
        assert!((round.missing - (TAU * 200.0 - 1200.0)).abs() < 1e-9);
        // The ends of a face are no outline of a part on it.
        assert!(round.marks.is_empty());
    }

    #[test]
    fn bars_inside_brackets_do_not_split_an_edge_name() {
        assert_eq!(edge_faces("blend(a|b)|F1:side"), ["blend(a|b)", "F1:side"]);
    }
}
