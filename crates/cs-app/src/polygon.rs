//! Polygon helpers shared by the 2D canvas and the 3D mesh builder.

use circuitscope_core::geometry::{Point, Rect, distance, point_in_polygon, polygon_area};
use circuitscope_core::{Board, BoardOutline, Graphic};

pub fn clean_polygon(points: &[Point]) -> Vec<Point> {
    let mut cleaned: Vec<Point> = Vec::with_capacity(points.len());
    for &point in points {
        if cleaned
            .last()
            .is_none_or(|previous| distance(*previous, point) > 1.0e-7)
        {
            cleaned.push(point);
        }
    }
    if cleaned.len() > 2
        && cleaned.first().is_some_and(|first| {
            cleaned
                .last()
                .is_some_and(|last| distance(*first, *last) <= 1.0e-7)
        })
    {
        cleaned.pop();
    }
    cleaned
}

/// Triangulate a simple polygon (no holes).
pub fn triangulate_simple(points: &[Point]) -> Vec<[Point; 3]> {
    let points = clean_polygon(points);
    if points.len() < 3 {
        return Vec::new();
    }
    let vertices: Vec<f64> = points.iter().flat_map(|point| [point.x, point.y]).collect();
    let Ok(indices) = earcutr::earcut(&vertices, &[], 2) else {
        return Vec::new();
    };
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|triangle| {
            let a = points.get(triangle[0]).copied()?;
            let b = points.get(triangle[1]).copied()?;
            let c = points.get(triangle[2]).copied()?;
            Some([a, b, c])
        })
        .collect()
}

#[derive(Debug, Clone, Default)]
pub struct LoopHierarchy {
    pub loops: Vec<Vec<Point>>,
    pub parents: Vec<Option<usize>>,
    pub depths: Vec<usize>,
}

impl LoopHierarchy {
    pub fn analyze(loops: &[Vec<Point>]) -> Self {
        let mut cleaned = Vec::new();
        for points in loops {
            let points = clean_polygon(points);
            if points.len() >= 3 && polygon_area(&points).abs() > 1.0e-10 {
                cleaned.push(points);
            }
        }
        let areas: Vec<f64> = cleaned
            .iter()
            .map(|loop_points| polygon_area(loop_points).abs())
            .collect();
        let mut parents = vec![None; cleaned.len()];
        for (index, loop_points) in cleaned.iter().enumerate() {
            let probe = loop_points[0];
            let mut best: Option<(usize, f64)> = None;
            for (other_index, other) in cleaned.iter().enumerate() {
                if other_index == index || areas[other_index] <= areas[index] {
                    continue;
                }
                if point_in_polygon(probe, other) {
                    match best {
                        Some((_, best_area)) if best_area <= areas[other_index] => {}
                        _ => best = Some((other_index, areas[other_index])),
                    }
                }
            }
            parents[index] = best.map(|(parent, _)| parent);
        }
        let mut depths = vec![0; cleaned.len()];
        for index in 0..cleaned.len() {
            let mut depth = 0;
            let mut current = parents[index];
            let mut guard = 0;
            while let Some(parent) = current {
                depth += 1;
                current = parents[parent];
                guard += 1;
                if guard > cleaned.len() {
                    break;
                }
            }
            depths[index] = depth;
        }
        Self {
            loops: cleaned,
            parents,
            depths,
        }
    }

    /// True when `point` lies on the board material, considering holes and
    /// islands by nesting depth.
    pub fn contains(&self, point: Point) -> bool {
        let mut inside = false;
        for (loop_points, depth) in self.loops.iter().zip(self.depths.iter()) {
            if point_in_polygon(point, loop_points) {
                inside = depth % 2 == 0;
            }
        }
        inside
    }
}

/// Triangulate all loops, assigning holes to their direct parent.
pub fn triangulate_loops(loops: &[Vec<Point>]) -> Vec<[Point; 3]> {
    let hierarchy = LoopHierarchy::analyze(loops);
    let mut triangles = Vec::new();
    for (outer_index, outer) in hierarchy.loops.iter().enumerate() {
        if !hierarchy.depths[outer_index].is_multiple_of(2) {
            continue;
        }
        let mut vertices: Vec<f64> = outer.iter().flat_map(|point| [point.x, point.y]).collect();
        let mut all_points = outer.clone();
        let mut hole_indices = Vec::new();
        let mut vertex_count = outer.len();
        for (hole_index, hole) in hierarchy.loops.iter().enumerate() {
            if hierarchy.parents[hole_index] != Some(outer_index) {
                continue;
            }
            hole_indices.push(vertex_count);
            vertices.extend(hole.iter().flat_map(|point| [point.x, point.y]));
            vertex_count += hole.len();
            all_points.extend(hole.iter().copied());
        }
        let Ok(indices) = earcutr::earcut(&vertices, &hole_indices, 2) else {
            continue;
        };
        for triangle in indices.as_chunks::<3>().0 {
            if let (Some(a), Some(b), Some(c)) = (
                all_points.get(triangle[0]).copied(),
                all_points.get(triangle[1]).copied(),
                all_points.get(triangle[2]).copied(),
            ) {
                triangles.push([a, b, c]);
            }
        }
    }
    triangles
}

#[derive(Debug, Clone, Default)]
pub struct BoardShape {
    pub triangles: Vec<[Point; 3]>,
    pub fallback: bool,
    pub hierarchy: LoopHierarchy,
}

pub fn board_shape(outline: &BoardOutline, fallback_bounds: Option<Rect>) -> BoardShape {
    if !outline.loops.is_empty() {
        return BoardShape {
            triangles: triangulate_loops(&outline.loops),
            fallback: false,
            hierarchy: LoopHierarchy::analyze(&outline.loops),
        };
    }
    let Some(bounds) = outline.bounds.or(fallback_bounds) else {
        return BoardShape::default();
    };
    let rectangle = vec![
        Point::new(bounds.min.x, bounds.min.y),
        Point::new(bounds.max.x, bounds.min.y),
        Point::new(bounds.max.x, bounds.max.y),
        Point::new(bounds.min.x, bounds.max.y),
    ];
    BoardShape {
        triangles: triangulate_simple(&rectangle),
        fallback: true,
        hierarchy: LoopHierarchy::analyze(&[rectangle]),
    }
}

pub fn graphics_triangles(graphic: &Graphic) -> Vec<[Point; 3]> {
    if !graphic.filled || graphic.points.len() < 3 {
        return Vec::new();
    }
    triangulate_simple(&graphic.points)
}

#[derive(Debug, Clone, Default)]
pub struct ZoneTriangles {
    pub layer: String,
    pub net: Option<String>,
    pub triangles: Vec<[Point; 3]>,
}

#[derive(Debug, Clone, Default)]
pub struct BoardRenderData {
    pub board_shape: BoardShape,
    pub zone_fills: Vec<ZoneTriangles>,
    pub failed_zone_fills: usize,
}

/// Build triangulations that are reused by both renderers and by picking.
pub fn build_render_data(board: &Board) -> BoardRenderData {
    let board_shape = board_shape(&board.outline, board.bounds());
    let mut zone_fills = Vec::new();
    let mut failed_zone_fills = 0;
    for zone in &board.zones {
        for fill in &zone.filled {
            let triangles = triangulate_simple(&fill.points);
            if triangles.is_empty() {
                failed_zone_fills += 1;
            } else {
                zone_fills.push(ZoneTriangles {
                    layer: fill.layer.clone(),
                    net: zone.net.clone(),
                    triangles,
                });
            }
        }
    }
    BoardRenderData {
        board_shape,
        zone_fills,
        failed_zone_fills,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangulates_a_polygon_with_a_hole() {
        let outer = vec![
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        let hole = vec![
            Point::new(3.0, 3.0),
            Point::new(7.0, 3.0),
            Point::new(7.0, 7.0),
            Point::new(3.0, 7.0),
        ];
        let triangles = triangulate_loops(&[outer, hole]);
        assert!(!triangles.is_empty());
        let area: f64 = triangles
            .iter()
            .map(|triangle| polygon_area(triangle).abs())
            .sum();
        assert!((area - 84.0).abs() < 1.0e-6, "area was {area}");
    }

    #[test]
    fn an_island_inside_a_hole_is_a_separate_region() {
        let outer = vec![
            Point::new(0.0, 0.0),
            Point::new(20.0, 0.0),
            Point::new(20.0, 20.0),
            Point::new(0.0, 20.0),
        ];
        let hole = vec![
            Point::new(5.0, 5.0),
            Point::new(15.0, 5.0),
            Point::new(15.0, 15.0),
            Point::new(5.0, 15.0),
        ];
        let island = vec![
            Point::new(8.0, 8.0),
            Point::new(12.0, 8.0),
            Point::new(12.0, 12.0),
            Point::new(8.0, 12.0),
        ];
        let hierarchy = LoopHierarchy::analyze(&[outer, hole, island]);
        assert_eq!(hierarchy.depths, [0, 1, 2]);
        assert_eq!(hierarchy.parents, [None, Some(0), Some(1)]);
        let triangles = triangulate_loops(&hierarchy.loops);
        let area: f64 = triangles
            .iter()
            .map(|triangle| polygon_area(triangle).abs())
            .sum();
        assert!(
            (area - (400.0 - 100.0 + 16.0)).abs() < 1.0e-6,
            "area was {area}"
        );
    }
}
