//! Exact-enough 2D pad outlines for rendering and hit-testing.

use crate::geometry::{Point, point_in_polygon};
use crate::{Pad, PadShape};

pub fn pad_outline(pad: &Pad) -> Vec<Point> {
    let width = pad.size[0].max(1.0e-6);
    let height = pad.size[1].max(1.0e-6);
    let local = match pad.shape {
        PadShape::Circle => circle_points([0.0, 0.0], width.min(height) * 0.5, 32),
        PadShape::Rect | PadShape::Trapezoid | PadShape::Custom | PadShape::Other => {
            rectangle_points(width, height)
        }
        PadShape::Oval => capsule_points(width, height, 12),
        PadShape::RoundRect => {
            let ratio = pad.roundrect_ratio.unwrap_or(0.25).clamp(0.0, 0.5);
            let radius = ratio * width.min(height);
            rounded_rectangle_points(width, height, radius, 7)
        }
    };
    local
        .into_iter()
        .map(|point| pad.position + point.rotate_kicad_degrees(pad.rotation_deg))
        .collect()
}

pub fn pad_contains(pad: &Pad, point: Point) -> bool {
    let outline = pad_outline(pad);
    point_in_polygon(point, &outline)
}

fn rectangle_points(width: f64, height: f64) -> Vec<Point> {
    let half_width = width * 0.5;
    let half_height = height * 0.5;
    vec![
        Point::new(-half_width, -half_height),
        Point::new(half_width, -half_height),
        Point::new(half_width, half_height),
        Point::new(-half_width, half_height),
    ]
}

fn circle_points(center: [f64; 2], radius: f64, segments: usize) -> Vec<Point> {
    (0..segments)
        .map(|index| {
            let angle = std::f64::consts::TAU * index as f64 / segments as f64;
            Point::new(
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            )
        })
        .collect()
}

fn capsule_points(width: f64, height: f64, arc_segments: usize) -> Vec<Point> {
    let mut points = Vec::new();
    if width >= height {
        let radius = height * 0.5;
        let offset = (width - height) * 0.5;
        for index in 0..=arc_segments {
            let angle = -std::f64::consts::FRAC_PI_2
                + std::f64::consts::PI * index as f64 / arc_segments as f64;
            points.push(Point::new(
                offset + radius * angle.cos(),
                radius * angle.sin(),
            ));
        }
        for index in 0..=arc_segments {
            let angle = std::f64::consts::FRAC_PI_2
                + std::f64::consts::PI * index as f64 / arc_segments as f64;
            points.push(Point::new(
                -offset + radius * angle.cos(),
                radius * angle.sin(),
            ));
        }
    } else {
        let radius = width * 0.5;
        let offset = (height - width) * 0.5;
        for index in 0..=arc_segments {
            let angle = std::f64::consts::PI * index as f64 / arc_segments as f64;
            points.push(Point::new(
                radius * angle.cos(),
                offset + radius * angle.sin(),
            ));
        }
        for index in 0..=arc_segments {
            let angle =
                std::f64::consts::PI + std::f64::consts::PI * index as f64 / arc_segments as f64;
            points.push(Point::new(
                radius * angle.cos(),
                -offset + radius * angle.sin(),
            ));
        }
    }
    points
}

fn rounded_rectangle_points(
    width: f64,
    height: f64,
    radius: f64,
    corner_segments: usize,
) -> Vec<Point> {
    let half_width = width * 0.5;
    let half_height = height * 0.5;
    let radius = radius.clamp(0.0, half_width.min(half_height));
    let mut points = Vec::new();
    let corners = [
        (
            [half_width - radius, -half_height + radius],
            -std::f64::consts::FRAC_PI_2,
            0.0,
        ),
        (
            [half_width - radius, half_height - radius],
            0.0,
            std::f64::consts::FRAC_PI_2,
        ),
        (
            [-half_width + radius, half_height - radius],
            std::f64::consts::FRAC_PI_2,
            std::f64::consts::PI,
        ),
        (
            [-half_width + radius, -half_height + radius],
            std::f64::consts::PI,
            1.5 * std::f64::consts::PI,
        ),
    ];
    for (center, start, end) in corners {
        for index in 0..=corner_segments {
            let t = index as f64 / corner_segments as f64;
            let angle = start + (end - start) * t;
            points.push(Point::new(
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ));
        }
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::Drill;

    fn test_pad(shape: PadShape, size: [f64; 2]) -> Pad {
        Pad {
            number: "1".to_owned(),
            kind: crate::PadKind::Smd,
            shape,
            position: Point::new(10.0, 5.0),
            size,
            rotation_deg: 0.0,
            drill: None::<Drill>,
            layers: vec!["F.Cu".to_owned()],
            net: Some("GND".to_owned()),
            roundrect_ratio: Some(0.25),
            chamfer_ratio: None,
            bounds: crate::geometry::Rect::from_center_size(
                Point::new(10.0, 5.0),
                size[0],
                size[1],
            ),
            plated: true,
        }
    }

    #[test]
    fn circle_and_roundrect_contain_their_centres() {
        for shape in [PadShape::Circle, PadShape::RoundRect, PadShape::Oval] {
            let pad = test_pad(shape, [2.0, 1.0]);
            assert!(pad_contains(&pad, Point::new(10.0, 5.0)));
            assert!(!pad_contains(&pad, Point::new(20.0, 5.0)));
        }
    }

    #[test]
    fn rotation_is_applied() {
        let mut pad = test_pad(PadShape::Rect, [4.0, 1.0]);
        pad.rotation_deg = 90.0;
        assert!(pad_contains(&pad, Point::new(10.0, 6.5)));
        assert!(!pad_contains(&pad, Point::new(11.5, 5.0)));
    }
}
