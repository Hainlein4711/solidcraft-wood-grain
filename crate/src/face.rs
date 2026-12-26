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

    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for edge in edges["edges"].as_array().into_iter().flatten() {
        if !edge["name"]
            .as_str()
            .is_some_and(|n| edge_faces(n).contains(&name))
        {
            continue;
        }
        for p in ["start", "mid", "end"]
            .iter()
            .filter_map(|k| vec3(&edge[*k]))
        {
            let at = dot(along(p, origin, -1.0), axis);
            (lo, hi) = (lo.min(at), hi.max(at));
        }
    }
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
    let round = Round {
        start: along(origin, axis, lo),
        axis,
        x: world,
        y: cross(axis, world),
        length: hi - lo,
        radii,
    };
    // A hole, a slot, a flat or a slanted end takes area off the full face.
    let slant = round.length.hypot(radii.1 - radii.0);
    let full = TAU * (radii.0 + radii.1) / 2.0 * slant;
    let area = face["area"].as_f64().ok_or_else(pick)?;
    if (area - full).abs() > full * 2e-3 {
        return Err(field(
            KEY,
            "must be round all the way, with straight ends and nothing attached: no holes, slots, flats or handles",
        ));
    }
    Ok(round)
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
    fn a_face_with_a_piece_missing_is_refused() {
        let error = round(&cone(7600.0), &edges(), 0).unwrap_err();
        assert!(
            error.reason.contains("round all the way"),
            "{}",
            error.reason
        );
    }

    #[test]
    fn bars_inside_brackets_do_not_split_an_edge_name() {
        assert_eq!(edge_faces("blend(a|b)|F1:side"), ["blend(a|b)", "F1:side"]);
    }
}
