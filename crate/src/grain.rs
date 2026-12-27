//! The kinds of grain, and two textures beside them, as height fields round a face, and the cross-sections that carry them.
//! Pure and testable without the host.
//!
//! A field gives, for an angle round the axis and a distance along it, how deep the surface is
//! cut: 0 leaves it, 1 cuts it to the full depth. It is periodic round the axis, so there is no
//! seam. Every cross-section is a periodic cubic B-spline with as many control points as the
//! others, so SolidCraft lofts them into one smooth face.

use std::f64::consts::{PI, TAU};

use crate::common::{PlanError, field};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Knotty,
    Straight,
    Cathedral,
    Bark,
    Hammered,
    Waves,
}

pub const KINDS: [&str; 6] = [
    "knotty",
    "straight",
    "cathedral",
    "bark",
    "hammered",
    "waves",
];

impl Kind {
    pub fn named(name: &str) -> Kind {
        match name {
            "straight" => Kind::Straight,
            "cathedral" => Kind::Cathedral,
            "bark" => Kind::Bark,
            "hammered" => Kind::Hammered,
            "waves" => Kind::Waves,
            _ => Kind::Knotty,
        }
    }

    /// Depth, spacing and waviness when none are given.
    pub fn defaults(self) -> (f64, f64, f64) {
        match self {
            Kind::Knotty => (0.8, 7.0, 60.0),
            Kind::Straight => (0.5, 5.0, 20.0),
            Kind::Cathedral => (0.8, 7.0, 40.0),
            Kind::Bark => (1.5, 8.0, 60.0),
            Kind::Hammered => (0.8, 10.0, 60.0),
            Kind::Waves => (1.0, 10.0, 40.0),
        }
    }

    /// Control points per line for a clean line, and the fewest that still show it.
    fn points_per_line(self) -> (f64, f64) {
        match self {
            Kind::Cathedral => (14.0, 9.0),
            Kind::Knotty | Kind::Hammered => (9.0, 6.0),
            Kind::Straight | Kind::Bark | Kind::Waves => (8.0, 6.0),
        }
    }

    /// Whether it repeats along the axis too, so that the cross-sections have to follow it.
    fn repeats_along(self) -> bool {
        matches!(self, Kind::Hammered | Kind::Waves)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    Draft,
    Standard,
    Fine,
}

pub const QUALITIES: [&str; 3] = ["standard", "draft", "fine"];

impl Quality {
    pub fn named(name: &str) -> Quality {
        match name {
            "draft" => Quality::Draft,
            "fine" => Quality::Fine,
            _ => Quality::Standard,
        }
    }
}

/// More control points in one cross-section than SolidCraft takes.
const MOST_POINTS: f64 = 480.0;
/// SolidCraft lofts through at most this many cross-sections.
const MOST_SECTIONS: usize = 50;
/// Control points of all cross-sections together that SolidCraft still matches to one another.
const MOST_TOGETHER: usize = 16_000;
/// Cross-sections from dent to dent or wave to wave that still show it; a draft
/// makes do with `DRAFT_PER_WAVE`.
const FEWEST_PER_WAVE: f64 = 4.5;
const DRAFT_PER_WAVE: f64 = 3.5;

/// What the user sets.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub kind: Kind,
    pub depth: f64,
    pub spacing: f64,
    /// 0 to 1.
    pub waviness: f64,
    pub knots: usize,
    pub variation: u64,
}

struct Wave {
    around: f64,
    along: f64,
    phase: f64,
    size: f64,
}

struct Knot {
    angle: f64,
    at: f64,
    /// Half its width as an angle, half its height in mm.
    half: (f64, f64),
}

/// A grain laid round a face `length` long.
pub struct Grain {
    kind: Kind,
    lines: usize,
    spacing: f64,
    waviness: f64,
    length: f64,
    waves: Vec<Wave>,
    knots: Vec<Knot>,
    /// How far apart the arches of `Cathedral` stand, and its boards round the axis.
    arch: f64,
    boards: f64,
    phase: f64,
    /// The middle of every dent of `Hammered`, in rows round the axis: angle and distance along.
    dents: Vec<Vec<(f64, f64)>>,
}

/// The rows of dents stand this share of the spacing apart, as in a honeycomb.
const ROW: f64 = 0.866;

/// SplitMix64: the same variation always gives the same grain.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn between(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

/// How many cross-sections a grain on a face of this length gets.
fn sections(length: f64, quality: Quality) -> usize {
    let standard = ((length / 5.5).round() as usize + 1).clamp(11, 21);
    match quality {
        Quality::Draft => standard / 2 + 2,
        Quality::Standard => standard,
        Quality::Fine => ((length / 3.5).round() as usize + 1).clamp(standard + 4, 33),
    }
}

/// The shorter way from angle `b` to angle `a`.
fn turn(a: f64, b: f64) -> f64 {
    (a - b + PI).rem_euclid(TAU) - PI
}

impl Grain {
    /// `radius` is the widest radius of the face.
    pub fn new(look: &Look, radius: f64, length: f64) -> Result<Grain, PlanError> {
        let round = TAU * radius;
        let lines = (round / look.spacing).round() as usize;
        if lines < 4 {
            return Err(field(
                "spacing",
                format!(
                    "at most {} mm for this diameter",
                    (round / 4.0 * 10.0).floor() / 10.0
                ),
            ));
        }
        let most = (MOST_POINTS / look.kind.points_per_line().1).floor();
        if lines as f64 > most {
            return Err(field(
                "spacing",
                format!(
                    "at least {} mm for this diameter",
                    (round / most * 10.0).ceil() / 10.0
                ),
            ));
        }
        if look.kind.repeats_along() {
            let least = length * FEWEST_PER_WAVE / (MOST_SECTIONS - 1) as f64;
            if look.spacing < least {
                return Err(field(
                    "spacing",
                    format!(
                        "at least {} mm for this length and grain type",
                        (least * 10.0).ceil() / 10.0
                    ),
                ));
            }
        }
        // Longer faces get longer waves, so that the cross-sections still follow them.
        let pitch = length / (sections(length, Quality::Standard) - 1) as f64;
        let wavelength = (6.0 * pitch).max(80.0);
        let mut random = Random(look.variation);
        // Below 1 over all waves, times the turns each makes: lines never cross.
        let size = look.waviness * (2.6 / lines as f64).min(0.09);
        let waves = (0..5)
            .map(|i| (i % 3 + 1) as f64)
            .map(|around| Wave {
                around,
                along: random.between(0.4, 1.4) * TAU / wavelength
                    * if random.next() < 0.5 { -1.0 } else { 1.0 },
                phase: random.between(0.0, TAU),
                size: size / around.sqrt() * random.between(0.7, 1.3),
            })
            .collect();
        let mut grain = Grain {
            kind: look.kind,
            lines,
            spacing: look.spacing,
            waviness: look.waviness,
            length,
            waves,
            knots: Vec::new(),
            arch: (7.0 * pitch).max(6.0 * look.spacing),
            boards: (lines as f64 / 9.0).round().max(1.0),
            phase: random.between(0.0, TAU),
            dents: Vec::new(),
        };
        if look.kind == Kind::Hammered {
            grain.place_dents(look.waviness, &mut random);
        }
        if look.kind == Kind::Knotty {
            grain.place_knots(look, radius, pitch, &mut random);
        }
        Ok(grain)
    }

    /// Two rows more than the face holds at each end. Waviness moves the dents out of line.
    fn place_dents(&mut self, waviness: f64, random: &mut Random) {
        let rows = (self.length / (ROW * self.spacing)).ceil() as i64 + 2;
        let stray = 0.3 * waviness;
        self.dents = (-2..=rows)
            .map(|row| {
                let half = row.rem_euclid(2) as f64 / 2.0;
                (0..self.lines)
                    .map(|i| {
                        let across = i as f64 + half + random.between(-stray, stray);
                        let along = row as f64 + random.between(-stray, stray);
                        (across * TAU / self.lines as f64, along * ROW * self.spacing)
                    })
                    .collect()
            })
            .collect();
    }

    /// Spreads the knots over the face, each on a line and on a cross-section. A face too small
    /// for all of them gets fewer.
    fn place_knots(&mut self, look: &Look, radius: f64, pitch: f64, random: &mut Random) {
        let half = (
            (0.65 * look.spacing / radius).min(0.5),
            (1.3 * look.spacing).max(2.0 * pitch),
        );
        let (first, last) = (half.1 * 1.3, self.length - half.1 * 1.3);
        if last < first {
            return;
        }
        for _ in 0..look.knots * 40 {
            if self.knots.len() == look.knots {
                break;
            }
            let at = (random.between(first, last) / pitch).round() * pitch;
            let near = random.between(0.0, TAU);
            let free = self.knots.iter().all(|k| {
                let across = turn(near, k.angle) / (3.5 * half.0);
                let along = (at - k.at) / (2.4 * half.1);
                across.hypot(along) > 1.0
            });
            if !free {
                continue;
            }
            // The line next to `near`, which the knot then parts.
            let n = self.lines as f64;
            let step = TAU / n / 200.0;
            let angle = (0..=200)
                .map(|i| near + (i as f64 - 100.0) * step)
                .min_by(|a, b| {
                    let off = |t: f64| (self.base(t, at) * n / 2.0).sin().abs();
                    off(*a).total_cmp(&off(*b))
                })
                .unwrap_or(near);
            self.knots.push(Knot { angle, at, half });
        }
    }

    /// How many cross-sections carry this grain. They lie closer together to go `round_parts`
    /// that stand on the face.
    pub fn sections(&self, quality: Quality, round_parts: bool) -> usize {
        let mut count = sections(self.length, quality);
        if self.kind.repeats_along() {
            let per_wave = match quality {
                Quality::Draft => DRAFT_PER_WAVE,
                Quality::Standard => 6.0,
                Quality::Fine => 8.0,
            };
            let needed = (self.length / self.spacing * per_wave).ceil() as usize + 1;
            count = needed.max(count.min(11));
        }
        if round_parts {
            let pitch = if quality == Quality::Draft { 8.0 } else { 6.0 };
            count = count.max((self.length / pitch).ceil() as usize + 1);
        }
        count
            .min(MOST_SECTIONS)
            .min(MOST_TOGETHER / self.fewest_points())
    }

    /// Never fewer than show every line.
    fn fewest_points(&self) -> usize {
        (self.lines * 5).clamp(64, MOST_POINTS as usize)
    }

    pub fn lines(&self) -> usize {
        self.lines
    }

    pub fn knots(&self) -> usize {
        self.knots.len()
    }

    /// Control points of each of `sections` cross-sections.
    pub fn points(&self, quality: Quality, sections: usize) -> usize {
        let (good, _) = self.kind.points_per_line();
        let (share, most) = match quality {
            Quality::Draft => (0.65, 240.0),
            Quality::Standard => (0.9, 300.0),
            Quality::Fine => (1.35, MOST_POINTS),
        };
        ((self.lines as f64 * good * share).min(most).round() as usize)
            .min(MOST_TOGETHER / sections)
            .max(self.fewest_points())
    }

    /// The angle, bent by the waves.
    fn base(&self, angle: f64, at: f64) -> f64 {
        angle
            + self
                .waves
                .iter()
                .map(|w| w.size * (w.around * angle + w.along * at + w.phase).sin())
                .sum::<f64>()
    }

    /// How deep the surface is cut here, 0 to 1.
    pub fn cut(&self, angle: f64, at: f64) -> f64 {
        let n = self.lines as f64;
        let wave = |i: usize| self.waves[i].along * at + self.waves[i].phase;
        let cut = match self.kind {
            Kind::Straight => {
                let line = 0.5 + 0.5 * (self.base(angle, at) * n).cos();
                let strength = 0.68 + 0.32 * (5.0 * angle + 0.8 * wave(0).sin()).sin();
                line.powi(2) * strength
            }
            Kind::Knotty => {
                let mut bent = self.base(angle, at);
                for k in &self.knots {
                    let across = turn(angle, k.angle);
                    let far = (across / k.half.0).powi(2) + ((at - k.at) / k.half.1).powi(2);
                    if far < 1.0 {
                        // One ring round a dimple.
                        return 0.5 + 0.5 * (TAU * far.sqrt()).cos();
                    }
                    // Lines part round the knot like water round a stone.
                    bent -= across / far * (-(far - 1.0) / 10.0).exp();
                }
                let line = 0.5 + 0.5 * (bent * n).cos();
                line.powi(2) * (0.75 + 0.25 * (3.0 * angle + wave(0)).sin())
            }
            Kind::Cathedral => {
                let rings = n / (2.0 * self.boards);
                let bend = self.base(angle, at) + self.phase / self.boards;
                let board = (1.0 - (self.boards * bend).cos()) / 2.0;
                let line = 0.5 + 0.5 * (TAU * (rings * board + at / self.arch)).cos();
                line.powf(1.5)
            }
            Kind::Bark => {
                let bent = self.base(angle, at)
                    + 0.9 / n * (5.0 * angle - 1.6 * wave(1)).sin()
                    + 0.6 / n * (7.0 * angle + 2.1 * wave(2)).sin();
                let furrow = (bent * n / 2.0).cos().abs().powf(1.5);
                furrow * (0.7 + 0.3 * (4.0 * angle + 2.0 * wave(3)).sin())
            }
            Kind::Hammered => {
                let row = (at / (ROW * self.spacing)).round() as usize + 2;
                let rows = row.saturating_sub(2)..(row + 3).min(self.dents.len());
                let col = (angle.rem_euclid(TAU) / TAU * n) as usize + self.lines;
                let mut near = f64::MAX;
                for dents in &self.dents[rows] {
                    for i in col - 2..=col + 2 {
                        let (a, z) = dents[i % self.lines];
                        let across = turn(angle, a) / TAU * n * self.spacing;
                        near = near.min(across * across + (at - z) * (at - z));
                    }
                }
                // Round hollows that meet in ridges.
                1.0 - near / (0.62 * self.spacing).powi(2)
            }
            Kind::Waves => {
                // They climb round the axis, by a whole number of waves a turn.
                let climb = (n / 8.0).round().max(1.0) * self.waves[0].along.signum();
                let sway: f64 = self
                    .waves
                    .iter()
                    .map(|w| (w.around * angle + w.along * at + w.phase).sin())
                    .sum();
                let phase = TAU * at / self.spacing + climb * angle;
                0.5 + 0.5 * (phase + 0.6 * self.waviness * sway).cos()
            }
        };
        cut.clamp(0.0, 1.0)
    }
}

/// The control points of the uniform periodic cubic B-spline through `through`.
///
/// Such a spline passes `(p[i-1] + 4 p[i] + p[i+1]) / 6` at its knots; this solves that cyclic
/// system, one coordinate at a time, by Gauss-Seidel sweeps (each gains more than a digit).
pub fn control_points(through: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = through.len();
    let mut p = through.to_vec();
    for _ in 0..24 {
        for i in 0..n {
            let (before, after) = (p[(i + n - 1) % n], p[(i + 1) % n]);
            for c in 0..2 {
                p[i][c] = (6.0 * through[i][c] - before[c] - after[c]) / 4.0;
            }
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(name: &str) -> Look {
        let kind = Kind::named(name);
        let (depth, spacing, waviness) = kind.defaults();
        Look {
            kind,
            depth,
            spacing,
            waviness: waviness / 100.0,
            knots: 3,
            variation: 1,
        }
    }

    #[test]
    fn every_grain_closes_round_the_axis_and_stays_in_range() {
        for name in KINDS {
            for variation in 1..20 {
                let mut look = look(name);
                look.variation = variation;
                look.waviness = 1.0;
                let grain = Grain::new(&look, 20.0, 80.0).unwrap();
                let (mut lo, mut hi) = (1.0f64, 0.0f64);
                for i in 0..400 {
                    let (angle, at) = (i as f64 * 0.37, i as f64 * 0.2);
                    let cut = grain.cut(angle, at);
                    assert!((cut - grain.cut(angle + TAU, at)).abs() < 1e-9, "{name}");
                    (lo, hi) = (lo.min(cut), hi.max(cut));
                }
                assert!(lo < 0.1 && hi > 0.7, "{name} {variation}: {lo} to {hi}");
            }
        }
    }

    #[test]
    fn the_same_variation_gives_the_same_grain() {
        let cut = |variation| {
            let look = Look {
                variation,
                ..look("knotty")
            };
            Grain::new(&look, 20.0, 80.0).unwrap().cut(1.0, 33.0)
        };
        assert_eq!(cut(5), cut(5));
        assert_ne!(cut(5), cut(6));
    }

    #[test]
    fn lines_never_cross_at_full_waviness() {
        for radius in [4.0, 20.0, 60.0] {
            let mut look = look("knotty");
            look.waviness = 1.0;
            let grain = Grain::new(&look, radius, 80.0).unwrap();
            for i in 0..2000 {
                let angle = i as f64 * TAU / 2000.0;
                assert!(grain.base(angle + 1e-4, 20.0) > grain.base(angle, 20.0));
            }
        }
    }

    #[test]
    fn knots_stay_on_the_face_and_a_short_one_gets_none() {
        let grain = Grain::new(&look("knotty"), 20.0, 80.0).unwrap();
        assert_eq!(grain.knots(), 3);
        for k in &grain.knots {
            assert!(k.at - k.half.1 > 0.0 && k.at + k.half.1 < 80.0);
            assert!((grain.cut(k.angle, k.at) - 1.0).abs() < 1e-6);
        }
        assert_eq!(Grain::new(&look("knotty"), 20.0, 15.0).unwrap().knots(), 0);
    }

    #[test]
    fn a_spacing_that_does_not_fit_names_one_that_does() {
        for (radius, spacing) in [(3.0, 15.0), (200.0, 3.0)] {
            let mut look = look("knotty");
            look.spacing = spacing;
            let Err(error) = Grain::new(&look, radius, 80.0) else {
                panic!("must not fit")
            };
            assert_eq!(error.field, "spacing");
            look.spacing = error
                .reason
                .split(' ')
                .find_map(|w| w.parse().ok())
                .unwrap();
            assert!(Grain::new(&look, radius, 80.0).is_ok(), "{}", error.reason);
        }
    }

    #[test]
    fn dents_and_waves_get_enough_sections_or_name_a_spacing_that_does() {
        for name in ["hammered", "waves"] {
            for length in [8.0, 60.0, 100.0, 300.0] {
                let mut look = look(name);
                if let Err(error) = Grain::new(&look, 30.0, length) {
                    assert!(length > 100.0, "{name} {length}: {}", error.reason);
                    let number = error.reason.split(' ').find_map(|w| w.parse().ok());
                    look.spacing = number.unwrap();
                }
                let grain = Grain::new(&look, 30.0, length).unwrap();
                for (quality, least) in [
                    (Quality::Draft, 3.4),
                    (Quality::Standard, 4.4),
                    (Quality::Fine, 4.4),
                ] {
                    let pitch = length / (grain.sections(quality, false) - 1) as f64;
                    assert!(look.spacing / pitch > least, "{name} {length}");
                    assert!(grain.sections(quality, true) <= MOST_SECTIONS);
                }
            }
        }
    }

    #[test]
    fn the_spline_passes_through_its_points() {
        let through: Vec<[f64; 2]> = (0..64)
            .map(|i| {
                let a = i as f64 * TAU / 64.0;
                let r = 20.0 + (9.0 * a).sin();
                [r * a.cos(), r * a.sin()]
            })
            .collect();
        let p = control_points(&through);
        for i in 0..64 {
            for c in 0..2 {
                let at = (p[(i + 63) % 64][c] + 4.0 * p[i][c] + p[(i + 1) % 64][c]) / 6.0;
                assert!((at - through[i][c]).abs() < 1e-9);
            }
        }
    }
}
