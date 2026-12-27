//! What stands on the picked face: a handle, a rib or a peg, and how the grain goes round it.

use std::f64::consts::{PI, TAU};

/// How far the surface rises round everything that stands on the face. It has to reach well into
/// parts that were cut off just above the face, so that they join it again without a gap.
pub const COLLAR: f64 = 0.7;
/// Around a part the collar is this wide before it slopes off, at least.
const LEAST_MARGIN: f64 = 3.0;
/// How far the foot of a rounded joint may reach past where the probes meet it.
const FOOT: f64 = 3.0;

/// Probe points spread evenly over a face `length` long and `radius` in radius.
#[derive(Debug, Clone)]
pub struct Grid {
    around: usize,
    rows: usize,
    radius: f64,
    length: f64,
}

impl Grid {
    /// About `step` mm apart, and further when that would take more than `most` points.
    pub fn new(radius: f64, length: f64, step: f64, most: usize) -> Grid {
        let step = step.max((TAU * radius * length / most as f64).sqrt());
        Grid {
            around: ((TAU * radius / step) as usize).max(16),
            rows: ((length / step) as usize).max(4),
            radius,
            length,
        }
    }

    pub fn len(&self) -> usize {
        self.around * self.rows
    }

    /// The angle and the distance along the axis of point `i`.
    pub fn at(&self, i: usize) -> (f64, f64) {
        (
            TAU * (i % self.around) as f64 / self.around as f64,
            self.length * ((i / self.around) as f64 + 0.5) / self.rows as f64,
        )
    }

    fn cell(&self) -> (f64, f64) {
        (
            TAU * self.radius / self.around as f64,
            self.length / self.rows as f64,
        )
    }
}

/// Where parts stand on the face.
#[derive(Debug, Clone)]
pub struct Attached {
    grid: Grid,
    taken: Vec<bool>,
    /// The taken points with a free one next to them, and points on the outlines.
    rim: Vec<(f64, f64)>,
    margin: f64,
}

impl Attached {
    /// `taken` says for every point of `grid` whether something stands there, `marks` are points on
    /// the outlines, which find parts thinner than the grid. `pitch` is the
    /// widest distance between two points of the new surface; the collar must not fall between.
    pub fn new(grid: Grid, taken: Vec<bool>, marks: &[(f64, f64)], pitch: f64) -> Attached {
        let (n, rows) = (grid.around, grid.rows);
        let free = |row: usize, col: usize| !taken[row * n + col % n];
        let rim = (0..taken.len())
            .filter(|i| {
                let (row, col) = (i / n, i % n);
                taken[*i]
                    && (free(row, col + 1)
                        || free(row, col + n - 1)
                        || (row > 0 && free(row - 1, col))
                        || (row + 1 < rows && free(row + 1, col)))
            })
            .map(|i| grid.at(i))
            .chain(marks.iter().copied())
            .collect();
        Attached {
            grid,
            taken,
            rim,
            margin: LEAST_MARGIN.max(0.6 * pitch),
        }
    }

    /// Distance over the face to the nearest part, 0 on it and `far` at most.
    fn distance(&self, angle: f64, at: f64, far: f64) -> f64 {
        let (n, rows) = (self.grid.around, self.grid.rows);
        let col = (angle.rem_euclid(TAU) / TAU * n as f64).round() as usize % n;
        let row = ((at / self.grid.length * rows as f64) as usize).min(rows - 1);
        if self.taken[row * n + col] {
            return 0.0;
        }
        let mut near = far;
        for (a, z) in &self.rim {
            let along = (at - z).abs();
            if along < near {
                let across = ((angle - a + PI).rem_euclid(TAU) - PI) * self.grid.radius;
                near = near.min(across.hypot(along));
            }
        }
        near
    }

    /// How much of the grain's depth is left here, and how far the surface rises.
    pub fn shape(&self, angle: f64, at: f64) -> (f64, f64) {
        if self.rim.is_empty() {
            return (1.0, 0.0);
        }
        let m = self.margin;
        let far = self.distance(angle, at, 3.0 * m);
        let step = |hi: f64| {
            let u = ((far - m) / (hi - m)).clamp(0.0, 1.0);
            u * u * (3.0 - 2.0 * u)
        };
        (step(2.7 * m), COLLAR * (1.0 - step(2.0 * m)))
    }

    /// The most area these parts can take off the face.
    pub fn most_area(&self) -> f64 {
        let (w, h) = self.grid.cell();
        let reach = FOOT + w.max(h);
        let count = (0..self.grid.len())
            .filter(|i| {
                let (angle, at) = self.grid.at(*i);
                self.distance(angle, at, 2.0 * reach) <= reach
            })
            .count();
        count as f64 * w * h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A peg 10 mm across at angle 0, half way up a face 60 mm long.
    fn peg() -> Attached {
        let grid = Grid::new(20.0, 60.0, 1.5, 9000);
        let taken = (0..grid.len())
            .map(|i| {
                let (angle, at) = grid.at(i);
                let across = ((angle + PI).rem_euclid(TAU) - PI) * 20.0;
                across.hypot(at - 30.0) < 5.0
            })
            .collect();
        Attached::new(grid, taken, &[], 4.0)
    }

    #[test]
    fn the_surface_rises_at_a_part_and_the_grain_stops_there() {
        let peg = peg();
        for (angle, at) in [(0.0, 30.0), (TAU, 34.0), (-0.2, 30.0), (0.35, 30.0)] {
            assert_eq!(peg.shape(angle, at), (0.0, COLLAR), "{angle} {at}");
        }
        for (angle, at) in [(PI, 30.0), (0.0, 50.0), (0.8, 30.0)] {
            assert_eq!(peg.shape(angle, at), (1.0, 0.0), "{angle} {at}");
        }
    }

    #[test]
    fn the_slope_has_no_step() {
        let peg = peg();
        for i in 0..400 {
            let at = 30.0 + i as f64 * 0.05;
            let (a, b) = (peg.shape(0.0, at), peg.shape(0.0, at + 0.05));
            assert!((a.0 - b.0).abs() < 0.05 && (a.1 - b.1).abs() < 0.05, "{at}");
        }
    }

    #[test]
    fn a_part_covers_its_foot_but_not_a_hole_elsewhere() {
        let foot = PI * 25.0;
        let most = peg().most_area();
        assert!(most > foot && most < foot * 5.0, "{most}");
    }

    #[test]
    fn a_large_face_gets_no_more_probes_than_allowed() {
        for (radius, length) in [(3.0, 8.0), (35.0, 90.0), (500.0, 2000.0)] {
            assert!(Grid::new(radius, length, 1.5, 9000).len() <= 9000);
        }
        let none = Grid::new(20.0, 60.0, 3.0, 9000);
        let taken = vec![false; none.len()];
        assert_eq!(
            Attached::new(none, taken, &[], 5.0).shape(1.0, 2.0),
            (1.0, 0.0)
        );
    }
}
