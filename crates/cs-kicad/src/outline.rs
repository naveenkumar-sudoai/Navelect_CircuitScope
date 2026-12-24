use std::collections::HashMap;

use circuitscope_core::geometry::Rect;
use circuitscope_core::{BoardOutline, Graphic, OutlineSource, Point};

const QUANTIZATION_PER_MM: f64 = 10_000.0;

type VertexKey = (i64, i64);

#[derive(Clone)]
struct Edge {
    start: VertexKey,
    end: VertexKey,
    start_point: Point,
    end_point: Point,
    used: bool,
}

fn key(point: Point) -> VertexKey {
    (
        (point.x * QUANTIZATION_PER_MM).round() as i64,
        (point.y * QUANTIZATION_PER_MM).round() as i64,
    )
}

/// Reconstruct closed copper-free board boundaries from `Edge.Cuts` graphics.
///
/// A rectangle drawn as four lines, mixed lines and arcs, or a single closed
/// polygon all end up as loops. The outline is intentionally not assumed to be
/// a rectangle.
pub(crate) fn derive_outline<'a>(
    edge_graphics: impl IntoIterator<Item = &'a Graphic>,
) -> BoardOutline {
    let graphics: Vec<&Graphic> = edge_graphics.into_iter().collect();
    let mut bounds: Option<Rect> = None;
    let mut loops = Vec::new();
    let mut edges: Vec<Edge> = Vec::new();

    for graphic in graphics {
        let points = clean_polyline(&graphic.points);
        if points.is_empty() {
            continue;
        }
        for point in &points {
            bounds = Some(match bounds {
                Some(rect) => {
                    let mut expanded = rect;
                    expanded.min.x = expanded.min.x.min(point.x);
                    expanded.min.y = expanded.min.y.min(point.y);
                    expanded.max.x = expanded.max.x.max(point.x);
                    expanded.max.y = expanded.max.y.max(point.y);
                    expanded
                }
                None => Rect::from_points(*point, *point),
            });
        }

        if graphic.closed && points.len() >= 3 {
            loops.push(points);
            continue;
        }

        for pair in points.windows(2) {
            if pair[0].distance(pair[1]) < 1.0e-9 {
                continue;
            }
            edges.push(Edge {
                start: key(pair[0]),
                end: key(pair[1]),
                start_point: pair[0],
                end_point: pair[1],
                used: false,
            });
        }
    }

    let mut adjacency: HashMap<VertexKey, Vec<usize>> = HashMap::new();
    for (index, edge) in edges.iter().enumerate() {
        adjacency.entry(edge.start).or_default().push(index);
        adjacency.entry(edge.end).or_default().push(index);
    }

    let mut open_chains = Vec::new();
    for first_edge in 0..edges.len() {
        if edges[first_edge].used {
            continue;
        }
        let start_key = edges[first_edge].start;
        let mut chain = Vec::new();

        edges[first_edge].used = true;
        chain.push(edges[first_edge].start_point);
        chain.push(edges[first_edge].end_point);
        let mut current_key = edges[first_edge].end;
        let mut closed = current_key == start_key && chain.len() >= 4;

        while !closed {
            let Some(candidates) = adjacency.get(&current_key) else {
                break;
            };
            let Some(&next_index) = candidates.iter().find(|index| !edges[**index].used) else {
                break;
            };
            let edge = &mut edges[next_index];
            edge.used = true;
            if edge.start == current_key {
                chain.push(edge.end_point);
                current_key = edge.end;
            } else {
                chain.push(edge.start_point);
                current_key = edge.start;
            }
            if current_key == start_key && chain.len() >= 4 {
                closed = true;
            }
        }

        let chain = clean_polyline(&chain);
        if closed && chain.len() >= 3 {
            loops.push(chain);
        } else if chain.len() >= 2 {
            open_chains.push(chain);
        }
    }

    BoardOutline {
        closed: !loops.is_empty() && open_chains.is_empty(),
        loops,
        open_chains,
        bounds,
        source: if bounds.is_some() {
            Some(OutlineSource::EdgeCuts)
        } else {
            None
        },
    }
}

fn clean_polyline(points: &[Point]) -> Vec<Point> {
    let mut cleaned: Vec<Point> = Vec::with_capacity(points.len());
    for &point in points {
        if cleaned
            .last()
            .is_none_or(|previous| previous.distance(point) > 1.0e-9)
        {
            cleaned.push(point);
        }
    }
    if cleaned.len() > 2
        && cleaned.first().is_some_and(|first| {
            cleaned
                .last()
                .is_some_and(|last| first.distance(*last) <= 1.0e-9)
        })
    {
        cleaned.pop();
    }
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: Point, end: Point) -> Graphic {
        Graphic {
            layer: "Edge.Cuts".to_owned(),
            width_mm: 0.1,
            filled: false,
            closed: false,
            points: vec![start, end],
        }
    }

    #[test]
    fn stitches_four_lines_into_a_loop() {
        let corners = [
            Point::new(0.0, 0.0),
            Point::new(40.0, 0.0),
            Point::new(40.0, 30.0),
            Point::new(0.0, 30.0),
        ];
        let graphics = [
            line(corners[0], corners[1]),
            line(corners[1], corners[2]),
            line(corners[2], corners[3]),
            line(corners[3], corners[0]),
        ];
        let outline = derive_outline(graphics.iter());
        assert!(outline.closed);
        assert_eq!(outline.loops.len(), 1);
        assert_eq!(outline.loops[0].len(), 4);
        assert!(outline.open_chains.is_empty());
        let bounds = outline.bounds.unwrap();
        assert_eq!(bounds.width(), 40.0);
        assert_eq!(bounds.height(), 30.0);
    }

    #[test]
    fn leaves_an_incomplete_chain_open() {
        let graphics = [
            line(Point::new(0.0, 0.0), Point::new(10.0, 0.0)),
            line(Point::new(10.0, 0.0), Point::new(10.0, 5.0)),
        ];
        let outline = derive_outline(graphics.iter());
        assert!(!outline.closed);
        assert!(outline.loops.is_empty());
        assert_eq!(outline.open_chains.len(), 1);
    }
}
