use serde::{Deserialize, Serialize};

/// A two-dimensional point in millimetres, in KiCad board coordinates (Y down).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Self) -> f64 {
        distance(self, other)
    }

    pub fn midpoint(self, other: Self) -> Self {
        Self::new((self.x + other.x) * 0.5, (self.y + other.y) * 0.5)
    }

    /// KiCad's board-space rotation matrix (`RotatePoint` for the Y-down frame).
    ///
    /// A positive footprint orientation in a `.kicad_pcb` rotates local geometry
    /// with this matrix. The convention was verified against pad-to-track
    /// connectivity on real KiCad 10 boards; using the textbook CCW matrix
    /// mirrors 90°/270° placements and disconnects pads from their tracks.
    pub fn rotate_kicad_degrees(self, degrees: f64) -> Self {
        let radians = degrees.to_radians();
        let (sin, cos) = radians.sin_cos();
        Self::new(self.x * cos + self.y * sin, -self.x * sin + self.y * cos)
    }
}

impl std::ops::Add for Point {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl std::ops::Sub for Point {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl std::ops::Mul<f64> for Point {
    type Output = Self;

    fn mul(self, rhs: f64) -> Self::Output {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

impl std::ops::Neg for Point {
    type Output = Self;

    fn neg(self) -> Self::Output {
        Self::new(-self.x, -self.y)
    }
}

/// An axis-aligned rectangle in board coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub min: Point,
    pub max: Point,
}

impl Rect {
    pub fn from_points(a: Point, b: Point) -> Self {
        Self {
            min: Point::new(a.x.min(b.x), a.y.min(b.y)),
            max: Point::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    pub fn from_center_size(center: Point, width: f64, height: f64) -> Self {
        let half = Point::new(width.abs() * 0.5, height.abs() * 0.5);
        Self {
            min: center - half,
            max: center + half,
        }
    }

    pub fn width(&self) -> f64 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f64 {
        self.max.y - self.min.y
    }

    pub fn center(&self) -> Point {
        (self.min + self.max) * 0.5
    }

    pub fn expanded(&self, margin: f64) -> Self {
        Self {
            min: self.min - Point::new(margin, margin),
            max: self.max + Point::new(margin, margin),
        }
    }

    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y <= self.max.y
    }

    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: Point::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: Point::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    pub fn intersects(&self, other: &Self) -> bool {
        self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
    }
}

pub fn distance(a: Point, b: Point) -> f64 {
    (a - b).length()
}

impl Point {
    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn length_sq(self) -> f64 {
        self.x * self.x + self.y * self.y
    }
}

/// Shortest distance from a point to a closed line segment.
pub fn distance_to_segment(point: Point, start: Point, end: Point) -> f64 {
    let ab = end - start;
    let len_sq = ab.length_sq();
    if len_sq <= f64::EPSILON {
        return distance(point, start);
    }
    let t = (((point - start).x * ab.x + (point - start).y * ab.y) / len_sq).clamp(0.0, 1.0);
    distance(point, start + ab * t)
}

/// Signed area of a closed polygon using the shoelace formula.
///
/// The sign is expressed in the Y-down board coordinate system. Its magnitude is
/// the geometric area regardless of ordering.
pub fn polygon_area(points: &[Point]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut twice_area = 0.0;
    for index in 0..points.len() {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        twice_area += a.x * b.y - b.x * a.y;
    }
    twice_area * 0.5
}

pub fn polygon_bounds(points: &[Point]) -> Option<Rect> {
    let first = points.first().copied()?;
    let mut rect = Rect::from_points(first, first);
    for point in &points[1..] {
        rect.min.x = rect.min.x.min(point.x);
        rect.min.y = rect.min.y.min(point.y);
        rect.max.x = rect.max.x.max(point.x);
        rect.max.y = rect.max.y.max(point.y);
    }
    Some(rect)
}

/// Even-odd point-in-polygon test. Points exactly on an edge are treated as
/// inside, which makes hit-testing forgiving rather than surprising.
pub fn point_in_polygon(point: Point, polygon: &[Point]) -> bool {
    if polygon.len() < 3 {
        return false;
    }

    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for current in polygon {
        let on_edge = distance_to_segment(point, previous, *current) < 1.0e-9;
        if on_edge {
            return true;
        }
        let crosses = ((current.y > point.y) != (previous.y > point.y))
            && (point.x
                < (previous.x - current.x) * (point.y - current.y) / (previous.y - current.y)
                    + current.x);
        if crosses {
            inside = !inside;
        }
        previous = *current;
    }
    inside
}

/// Return the centre of a circular arc through three ordered points, plus the
/// sweep that passes through `mid`.
pub fn arc_through_points(start: Point, mid: Point, end: Point) -> Option<ArcGeometry> {
    let ax = start.x;
    let ay = start.y;
    let bx = mid.x;
    let by = mid.y;
    let cx = end.x;
    let cy = end.y;

    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1.0e-12 {
        return None;
    }

    let a_sq = ax * ax + ay * ay;
    let b_sq = bx * bx + by * by;
    let c_sq = cx * cx + cy * cy;
    let ux = (a_sq * (by - cy) + b_sq * (cy - ay) + c_sq * (ay - by)) / d;
    let uy = (a_sq * (cx - bx) + b_sq * (ax - cx) + c_sq * (bx - ax)) / d;
    let center = Point::new(ux, uy);
    let radius = distance(center, start);
    if radius <= f64::EPSILON {
        return None;
    }

    let angle = |p: Point| (p.y - center.y).atan2(p.x - center.x);
    let start_angle = angle(start);
    let mid_angle = angle(mid);
    let end_angle = angle(end);

    let positive = |a: f64| -> f64 {
        let tau = std::f64::consts::TAU;
        let mut value = a % tau;
        if value < 0.0 {
            value += tau;
        }
        value
    };

    let ccw_sweep = positive(end_angle - start_angle);
    let mid_offset = positive(mid_angle - start_angle);
    let sweep = if mid_offset <= ccw_sweep + 1.0e-9 {
        ccw_sweep
    } else {
        ccw_sweep - std::f64::consts::TAU
    };

    Some(ArcGeometry {
        center,
        radius,
        start_angle,
        sweep,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct ArcGeometry {
    pub center: Point,
    pub radius: f64,
    pub start_angle: f64,
    pub sweep: f64,
}

impl ArcGeometry {
    /// Sample an arc into a polyline, including both endpoints.
    pub fn sample(&self, maximum_step_degrees: f64) -> Vec<Point> {
        let sweep_degrees = self.sweep.to_degrees().abs();
        let segments = ((sweep_degrees / maximum_step_degrees).ceil() as usize).clamp(4, 720);
        let mut points = Vec::with_capacity(segments + 1);
        for index in 0..=segments {
            let t = index as f64 / segments as f64;
            let angle = self.start_angle + self.sweep * t;
            points.push(Point::new(
                self.center.x + self.radius * angle.cos(),
                self.center.y + self.radius * angle.sin(),
            ));
        }
        points
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn kicad_rotation_is_clockwise_in_math_but_counter_clockwise_on_screen() {
        let rotated = Point::new(1.0, 0.0).rotate_kicad_degrees(90.0);
        assert!(rotated.x.abs() < 1.0e-12);
        assert!((rotated.y + 1.0).abs() < 1.0e-12);
    }

    #[test]
    fn arc_through_points_samples_midpoint() {
        let arc = arc_through_points(
            Point::new(1.0, 0.0),
            Point::new(0.0, -1.0),
            Point::new(-1.0, 0.0),
        )
        .unwrap();
        assert!((arc.radius - 1.0).abs() < 1.0e-9);
        assert!((arc.sweep.abs() - PI).abs() < 1.0e-9);
        let samples = arc.sample(10.0);
        assert_eq!(samples[0], Point::new(1.0, 0.0));
        assert!((samples[samples.len() / 2].x).abs() < 0.02);
        assert!((samples[samples.len() / 2].y + 1.0).abs() < 0.02);
    }

    #[test]
    fn polygon_area_uses_magnitude() {
        let square = [
            Point::new(0.0, 0.0),
            Point::new(4.0, 0.0),
            Point::new(4.0, 3.0),
            Point::new(0.0, 3.0),
        ];
        assert!((polygon_area(&square).abs() - 12.0).abs() < 1.0e-9);
    }
}
