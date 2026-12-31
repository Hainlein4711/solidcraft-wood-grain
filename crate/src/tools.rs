//! The two tools, as the SolidCraft commands they run.

use std::f64::consts::TAU;

use serde_json::{Value, json};

use crate::attached::{Attached, Grid};
use crate::common::{PlanError, choice, field, number, round};
use crate::face::{self, Round, Vec3};
use crate::grain::{self, Grain, KINDS, Kind, Look, QUALITIES, Quality};

/// Runs a SolidCraft command and returns its reply.
pub trait Host {
    type Error: From<PlanError>;
    fn run(&mut self, command: &str, params: Value) -> Result<Value, Self::Error>;
    /// Whether this run only draws the dialog's preview.
    fn preview(&mut self) -> bool;
    /// Reports progress (0.0..=1.0) when running as a background job.
    fn progress(&mut self, _fraction: f32, _message: &str) {}
    /// Returns true if the user cancelled the job.
    fn cancelled(&mut self) -> bool {
        false
    }
}

/// What must stay of the wall below the deepest line.
const LEAST_WALL: f64 = 1.2;
/// How far the cut that makes room for the sleeve reaches out of the face, how far below the
/// deepest line it goes, and how far the sleeve then reaches into what is left.
const CLEAR: f64 = 0.3;
const OVERLAP: f64 = 0.4;
/// Probes for what stands on the face: how far apart, also in the preview, how many at most, how
/// far above and below the face, and how far beside an outline.
const PROBE_STEP: f64 = 1.5;
const PREVIEW_STEP: f64 = 2.5;
const MOST_PROBES: usize = 9000;
const ABOVE: f64 = CLEAR + 0.05;
const BELOW: f64 = 0.02;
const BESIDE_EDGE: f64 = 0.15;
/// Points SolidCraft classifies in one command.
const PROBES_AT_ONCE: usize = 256;
/// The room between a new vase and what the design holds already.
const BESIDE: f64 = 10.0;
/// How many circles shape the inside of a vase.
const HOLLOW: usize = 9;

/// How far below the deepest line the room for the sleeve goes. Between cross-sections the
/// surface swings a little deeper than the lines, the more the deeper they are.
fn room_below(depth: f64) -> f64 {
    (0.25 * depth).clamp(0.4, LEAST_WALL - OVERLAP - 0.05)
}

pub fn run<H: Host>(host: &mut H, entry: &str, params: &Value) -> Result<Value, H::Error> {
    match entry {
        "wrap-face" => wrap_face(host, params),
        "grain-vase" => grain_vase(host, params),
        other => Err(field("entry", format!("unknown entry: {other}")).into()),
    }
}

/// Dialog patches: depth, spacing and waviness follow the grain.
pub fn dialog_patches(values: &Value) -> Value {
    let kind = Kind::named(values["grain"].as_str().unwrap_or_default());
    let (depth, spacing, waviness) = kind.defaults();
    json!({
        "depth": {"default": depth},
        "spacing": {"default": spacing},
        "waviness": {"default": waviness},
    })
}

fn look(params: &Value) -> Result<Look, PlanError> {
    let kind = Kind::named(choice(params, "grain", &KINDS)?);
    let (depth, spacing, waviness) = kind.defaults();
    Ok(Look {
        kind,
        depth: number(params, "depth", depth, (0.2, 3.0))?,
        spacing: number(params, "spacing", spacing, (3.0, 40.0))?,
        waviness: number(params, "waviness", waviness, (0.0, 100.0))? / 100.0,
        knots: number(params, "knots", 3.0, (0.0, 12.0))?.round() as usize,
        variation: number(params, "variation", 1.0, (1.0, 999.0))?.round() as u64,
    })
}

fn quality<H: Host>(host: &mut H, params: &Value) -> Result<Quality, H::Error> {
    let asked = Quality::named(choice(params, "quality", &QUALITIES)?);
    Ok(if host.preview() {
        Quality::Draft
    } else {
        asked
    })
}

/// How much of the depth is left `at` mm along a face whose grain runs out over `fade` mm.
fn fading(at: f64, length: f64, fade: f64) -> f64 {
    if fade <= 0.0 {
        return 1.0;
    }
    let share = (at.min(length - at) / fade).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// Where the cross-sections lie: a plane square to the axis, `at` mm along it.
struct Frame {
    start: Vec3,
    axis: Vec3,
    x: Vec3,
    y: Vec3,
}

/// Starts a sketch square to the axis, `at` mm along it.
fn plane<H: Host>(host: &mut H, frame: &Frame, at: f64) -> Result<Value, H::Error> {
    let origin = face::along(frame.start, frame.axis, at).map(round);
    let plane = json!({"origin": origin, "x_dir": frame.x, "y_dir": frame.y});
    Ok(host.run("sketch.create", json!({"plane": plane}))?["sketch"].clone())
}

/// A sketch with circles round the axis, `at` mm along it.
fn circles<H: Host>(
    host: &mut H,
    frame: &Frame,
    at: f64,
    radii: &[f64],
) -> Result<Value, H::Error> {
    let sketch = plane(host, frame, at)?;
    for radius in radii {
        host.run(
            "sketch.circle.center",
            json!({"center": [0.0, 0.0], "radius": round(*radius)}),
        )?;
    }
    host.run("sketch.finish", json!({}))?;
    Ok(sketch)
}

/// Draws one cross-section and returns its sketch and its curve.
fn section<H: Host>(
    host: &mut H,
    frame: &Frame,
    at: f64,
    outline: &[[f64; 2]],
) -> Result<(Value, Value), H::Error> {
    let sketch = plane(host, frame, at)?;
    let points: Vec<[f64; 2]> = grain::control_points(outline)
        .into_iter()
        .map(|p| p.map(|c| (c * 1e6).round() / 1e6))
        .collect();
    let curve = host.run(
        "sketch.spline.control_point",
        json!({"points": points, "periodic": true}),
    )?;
    host.run("sketch.finish", json!({}))?;
    Ok((sketch, curve["curves"][0].clone()))
}

/// Makes a solid body, named `name`, whose outside carries the grain, for a face with the radius
/// `radius(at)`. The grain keeps clear of what is `attached`. Adds its features to `made`.
///
/// The connector pins the start of every cross-section to the start of the next. Without it
/// SolidCraft looks for the nearest point instead, and starts a hair apart make the loft many
/// times slower and split its face. It takes a connector only on sections without holes, so the
/// body is hollowed afterwards.
fn carved<H: Host>(
    host: &mut H,
    frame: &Frame,
    (grain, depth, fade): (&Grain, f64, f64),
    (length, count, quality): (f64, usize, Quality),
    radius: impl Fn(f64) -> f64,
    attached: Option<&Attached>,
    (name, made): (&str, &mut Made),
) -> Result<String, H::Error> {
    let points = grain.points(quality, count);
    let (mut sketches, mut starts) = (Vec::new(), Vec::new());
    for i in 0..count {
        if host.cancelled() {
            return Err(field("grain", "cancelled").into());
        }
        host.progress(
            0.25 + 0.55 * (i as f32 / count.max(1) as f32),
            &format!("Building cross-section {}/{}", i + 1, count),
        );
        let at = length * i as f64 / (count - 1) as f64;
        let deep = depth * fading(at, length, fade);
        let outline: Vec<[f64; 2]> = (0..points)
            .map(|j| {
                let angle = TAU * j as f64 / points as f64;
                let (left, rise) = attached.map_or((1.0, 0.0), |a| a.shape(angle, at));
                let r = radius(at) - deep * left * grain.cut(angle, at) + rise;
                [r * angle.cos(), r * angle.sin()]
            })
            .collect();
        let (sketch, curve) = section(host, frame, at, &outline)?;
        sketches.push(sketch);
        starts.push(json!({"curve": curve, "at": 0}));
    }
    host.progress(0.82, "Lofting wood grain surface");
    let reply = host.run(
        "solid.loft",
        json!({"sections": loft(&sketches), "connectors": [starts], "body_name": name}),
    )?;
    made.add(sketches, &reply);
    reply["created_bodies"][0]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| field("grain", "SolidCraft made no body from the grain").into())
}

/// The sketches and features of this run.
#[derive(Default)]
struct Made {
    sketches: Vec<Value>,
    features: Vec<Value>,
}

impl Made {
    fn add(&mut self, sketches: Vec<Value>, reply: &Value) {
        self.sketches.extend(sketches);
        self.features.push(reply["feature"].clone());
    }
}

/// Cuts the loft through `sketches` out of `body`. Returns the bodies this split off it.
fn cut<H: Host>(
    host: &mut H,
    sketches: Vec<Value>,
    body: &str,
    made: &mut Made,
) -> Result<Vec<Value>, H::Error> {
    host.progress(0.82, "Lofting wood grain surface");
    let reply = host.run(
        "solid.loft",
        json!({"sections": loft(&sketches), "operation": "cut", "targets": [body]}),
    )?;
    made.add(sketches, &reply);
    Ok(reply["created_bodies"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

/// Hides the sketches and puts everything this run made into one timeline folder.
fn tidy<H: Host>(host: &mut H, made: &Made, name: &str) -> Result<(), H::Error> {
    host.run(
        "browser.visibility",
        json!({"items": made.sketches, "visible": false}),
    )?;
    let all: Vec<&Value> = made.sketches.iter().chain(&made.features).collect();
    host.run("timeline.group", json!({"features": all, "name": name}))?;
    Ok(())
}

fn loft(sketches: &[Value]) -> Vec<Value> {
    sketches.iter().map(|s| json!({"sketch": s})).collect()
}

fn wrap_face<H: Host>(host: &mut H, params: &Value) -> Result<Value, H::Error> {
    let look = look(params)?;
    let fade = number(params, "fade", 3.0, (0.0, 30.0))?;
    let quality = quality(host, params)?;
    host.progress(0.05, "Inspecting round face");
    let (body, index) = face::picked(params)?;
    let faces = host.run("model.faces", json!({"body": body}))?;
    let edges = host.run("model.edges", json!({"body": body}))?;
    let round = face::round(&faces, &edges, index)?;
    let (narrow, wide) = (
        round.radii.0.min(round.radii.1),
        round.radii.0.max(round.radii.1),
    );
    if narrow < 3.0 {
        return Err(field(face::KEY, "must be at least 6 mm across everywhere").into());
    }
    if round.length < 8.0 {
        return Err(field(face::KEY, "must be at least 8 mm long").into());
    }
    if look.depth > narrow / 3.0 {
        let most = (narrow / 3.0 * 10.0).floor() / 10.0;
        return Err(field("depth", format!("at most {most} mm for this diameter")).into());
    }
    let grain = Grain::new(&look, wide, round.length)?;
    let under = round.point(
        0.0,
        round.length / 2.0,
        round.radius(round.length / 2.0) - BELOW,
    );
    if !inside(host, &body, &[under])?[0] {
        return Err(field(face::KEY, "pick an outer face, not a hole").into());
    }
    let count = grain.sections(quality, round.missing != 0.0);
    let pitch =
        (round.length / (count - 1) as f64).max(TAU * wide / grain.points(quality, count) as f64);
    host.progress(0.15, "Checking attached geometry");
    let attached = attached(host, &body, &round, pitch)?;
    check_wall(host, &body, &round, look.depth)?;
    if host.cancelled() {
        return Err(field(face::KEY, "cancelled").into());
    }

    let frame = Frame {
        start: round.start,
        axis: round.axis,
        x: round.x,
        y: round.y,
    };

    // The face makes room for a sleeve that carries the grain. Cutting the grain straight into
    // the face would leave slivers of it wherever the two touch.
    let ends = [0.0, round.length];
    let mut made = Made::default();
    let mut room = Vec::new();
    for at in ends {
        let r = round.radius(at);
        room.push(circles(
            host,
            &frame,
            at,
            &[r + CLEAR, r - look.depth - room_below(look.depth)],
        )?);
    }
    // This also cuts off what stands on the face. The sleeve rises into it to join it again.
    let loose = cut(host, room, &body, &mut made)?;
    let sleeve = carved(
        host,
        &frame,
        (&grain, look.depth, fade),
        (round.length, count, quality),
        |at| round.radius(at),
        attached.as_ref(),
        ("Wood Grain", &mut made),
    )?;
    let mut bore = Vec::new();
    for at in ends {
        let r = round.radius(at) - look.depth - room_below(look.depth) - OVERLAP;
        bore.push(circles(host, &frame, at, &[r])?);
    }
    cut(host, bore, &sleeve, &mut made)?;
    let mut tools = vec![json!(sleeve)];
    tools.extend(loose);
    host.progress(0.90, "Joining wood grain onto body");
    let joined = host.run(
        "solid.combine",
        json!({"target": body, "tools": tools, "operation": "join"}),
    )?;
    made.add(Vec::new(), &joined);
    // SolidCraft warns when the pieces do not touch.
    if attached.is_some() && joined["warning"].is_string() {
        return Err(field(
            face::KEY,
            "what stands on this face could not be joined to the grain again",
        )
        .into());
    }
    tidy(host, &made, "Wood Grain")?;
    Ok(json!({
        "body": body,
        "lines": grain.lines(),
        "knots": grain.knots(),
    }))
}

/// Whether each of `points` is inside `body`.
fn inside<H: Host>(host: &mut H, body: &str, points: &[Vec3]) -> Result<Vec<bool>, H::Error> {
    let mut inside = Vec::new();
    for points in points.chunks(PROBES_AT_ONCE) {
        host.progress(0.82, "Lofting wood grain surface");
    let reply = host.run(
            "inspect.classify_points",
            json!({"body": body, "points": points}),
        )?;
        let results = reply["results"].as_array().into_iter().flatten();
        inside.extend(results.map(|r| r["class"] == "inside"));
    }
    if inside.len() != points.len() {
        return Err(field(face::KEY, "SolidCraft could not check this face").into());
    }
    Ok(inside)
}

/// Finds what stands on the face, or refuses a face with a hole, a slot or a flat in it.
fn attached<H: Host>(
    host: &mut H,
    body: &str,
    round: &Round,
    pitch: f64,
) -> Result<Option<Attached>, H::Error> {
    if round.missing == 0.0 {
        return Ok(None);
    }
    // Just under the face the body goes on beside the outline of a part, but not beside a hole's.
    let wide = round.radii.0.max(round.radii.1);
    let beside: Vec<Vec3> = round
        .marks
        .iter()
        .flat_map(|(angle, at)| {
            let turn = BESIDE_EDGE / wide;
            [
                (angle - turn, *at),
                (angle + turn, *at),
                (*angle, at - BESIDE_EDGE),
                (*angle, at + BESIDE_EDGE),
            ]
        })
        .map(|(angle, at)| round.point(angle, at, round.radius(at) - BELOW))
        .collect();
    let whole = !inside(host, body, &beside)?.contains(&false);

    let step = if host.preview() {
        PREVIEW_STEP
    } else {
        PROBE_STEP
    };
    let grid = Grid::new(wide, round.length, step, MOST_PROBES);
    let over: Vec<Vec3> = (0..grid.len())
        .map(|i| {
            let (angle, at) = grid.at(i);
            round.point(angle, at, round.radius(at) + ABOVE)
        })
        .collect();
    let found = Attached::new(grid, inside(host, body, &over)?, &round.marks, pitch);
    // More area gone than the parts found can cover: something else is there.
    if !whole || round.missing < 0.0 || round.missing > found.most_area() {
        return Err(field(
            face::KEY,
            "must be round all the way, with straight ends: no holes, slots or flats",
        )
        .into());
    }
    Ok(Some(found))
}

/// Probes the body below the deepest line, all round and along the whole face.
fn check_wall<H: Host>(
    host: &mut H,
    body: &str,
    round: &Round,
    depth: f64,
) -> Result<(), H::Error> {
    const ROUND: usize = 24;
    const ALONG: usize = 10;
    let probe = |under: f64| -> Vec<Vec3> {
        (0..ROUND * ALONG)
            .map(|i| {
                let angle = TAU * (i % ROUND) as f64 / ROUND as f64;
                let at = round.length * ((i / ROUND) as f64 + 0.5) / ALONG as f64;
                round.point(angle, at, round.radius(at) - under)
            })
            .collect()
    };
    let points = probe(depth + LEAST_WALL);
    let inside = inside(host, body, &points)?;
    if inside.contains(&false) {
        return Err(field(
            "depth",
            format!("would leave less than {LEAST_WALL} mm of the wall in places"),
        )
        .into());
    }
    Ok(())
}

/// The radius of a vase, from its three diameters: a parabola through them.
fn profile(diameters: [f64; 3], height: f64) -> impl Fn(f64) -> f64 {
    let [low, middle, high] = diameters.map(|d| d / 2.0);
    move |at| {
        let u = at / height;
        low * (1.0 - u) * (1.0 - 2.0 * u)
            + middle * 4.0 * u * (1.0 - u)
            + high * u * (2.0 * u - 1.0)
    }
}

fn grain_vase<H: Host>(host: &mut H, params: &Value) -> Result<Value, H::Error> {
    let look = look(params)?;
    let height = number(params, "height", 100.0, (20.0, 300.0))?;
    let bottom = number(params, "bottom", 50.0, (15.0, 250.0))?;
    let middle = number(params, "middle", 70.0, (15.0, 250.0))?;
    let top = number(params, "top", 45.0, (15.0, 250.0))?;
    let wall = number(params, "wall", 2.0, (LEAST_WALL, 10.0))?;
    let floor = number(params, "floor", 2.4, (0.8, 10.0))?;
    let quality = quality(host, params)?;

    let radius = profile([bottom, middle, top], height);
    let steps = || (0..=40).map(|i| radius(height * i as f64 / 40.0));
    let (narrow, wide) = steps().fold((f64::MAX, 0.0f64), |(lo, hi), r| (lo.min(r), hi.max(r)));
    let inset = wall + look.depth;
    if narrow - inset < 2.0 {
        return Err(field(
            "wall",
            "leaves no room inside: use a thinner wall, less depth or larger diameters",
        )
        .into());
    }
    let grain = Grain::new(&look, wide, height)?;

    host.progress(0.05, "Planning grain vase");
    let measured = host.run("inspect.measure", json!({}))?;
    let right = measured["bodies"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["bbox"]["max"][0].as_f64())
        .fold(f64::MIN, f64::max);
    let x = if right == f64::MIN {
        0.0
    } else {
        round((right + BESIDE + wide).max(0.0))
    };
    let frame = Frame {
        start: [x, 0.0, 0.0],
        axis: [0.0, 0.0, 1.0],
        x: [1.0, 0.0, 0.0],
        y: [0.0, 1.0, 0.0],
    };
    let mut made = Made::default();
    let body = carved(
        host,
        &frame,
        (&grain, look.depth, 0.0),
        (height, grain.sections(quality, false), quality),
        &radius,
        None,
        ("Vase", &mut made),
    )?;
    // From the floor to just above the rim.
    let mut hollow = Vec::new();
    for i in 0..HOLLOW {
        let at = floor + (height + 1.0 - floor) * i as f64 / (HOLLOW - 1) as f64;
        hollow.push(circles(host, &frame, at, &[radius(at) - inset])?);
    }
    host.progress(0.88, "Hollowing vase interior");
    cut(host, hollow, &body, &mut made)?;
    tidy(host, &made, "Grain Vase")?;
    Ok(json!({
        "body": body,
        "lines": grain.lines(),
        "knots": grain.knots(),
        "notes": ["Printed vases are often not watertight. For fresh flowers put a glass inside or seal it."],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vase_has_the_three_diameters() {
        let radius = profile([50.0, 70.0, 45.0], 100.0);
        assert_eq!([0.0, 50.0, 100.0].map(radius), [25.0, 35.0, 22.5]);
    }

    #[test]
    fn the_grain_fades_only_near_the_ends() {
        assert_eq!(fading(0.0, 80.0, 3.0), 0.0);
        assert_eq!(fading(3.0, 80.0, 3.0), 1.0);
        assert_eq!(fading(80.0, 80.0, 3.0), 0.0);
        assert_eq!(fading(0.0, 80.0, 0.0), 1.0);
    }

    #[test]
    fn the_longest_face_stays_within_the_command_budget() {
        // Three commands per cross-section, 50 at most, and per circle of a vase, and two dozen round them; SolidCraft allows 256.
        let vase = 50 * 3 + HOLLOW * 3 + 24;
        let wrap = 50 * 3 + MOST_PROBES.div_ceil(PROBES_AT_ONCE) + 40;
        assert!(vase < 256 && wrap < 256, "{vase} {wrap}");
        let mut look = look(&json!({"grain": "hammered"})).unwrap();
        look.spacing = 40.0;
        let grain = Grain::new(&look, 60.0, 400.0).unwrap();
        assert!(grain.sections(Quality::Fine, true) <= 50);
    }

    #[test]
    fn the_dialog_follows_the_grain() {
        assert_eq!(
            dialog_patches(&json!({"grain": "bark"}))["depth"]["default"],
            1.5
        );
        assert_eq!(dialog_patches(&json!({}))["spacing"]["default"], 7.0);
    }
}
