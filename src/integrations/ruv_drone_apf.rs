#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    #[must_use]
    pub fn distance(self, other: Self) -> f64 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Obstacle {
    pub center: Point,
    pub radius: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    InvalidInput,
    BlockedFallback,
}

pub struct Planner {
    pub obstacles: Vec<Obstacle>,
    pub repulsion_distance: f64,
    pub step_size: f64,
    pub bounds: Bounds,
}

impl Planner {
    #[must_use]
    pub fn apf_force(&self, point: Point) -> Point {
        let mut force = Point { x: 0.0, y: 0.0 };
        for obstacle in &self.obstacles {
            let distance = point.distance(obstacle.center) - obstacle.radius;
            if distance < self.repulsion_distance && distance > 1.0e-6 {
                let strength = (self.repulsion_distance - distance) / (distance * distance);
                let center_distance = point.distance(obstacle.center).max(1.0e-6);
                force.x += strength * (point.x - obstacle.center.x) / center_distance;
                force.y += strength * (point.y - obstacle.center.y) / center_distance;
            }
        }
        force
    }

    pub fn plan(
        &self,
        start: Point,
        goal: Point,
        iterations: usize,
        seed: u64,
    ) -> Result<Vec<Point>, PlanError> {
        if !valid_point(start, self.bounds)
            || !valid_point(goal, self.bounds)
            || !(1..=4_000).contains(&iterations)
            || !self.step_size.is_finite()
            || self.step_size <= 0.0
        {
            return Err(PlanError::InvalidInput);
        }
        let mut rng = XorShift64::new(seed);
        let mut tree = vec![(start, 0_usize)];
        let threshold = self.step_size * 1.5;
        for _ in 0..iterations {
            let sample = if rng.unit() < 0.16 {
                goal
            } else {
                Point {
                    x: rng.unit() * self.bounds.width,
                    y: rng.unit() * self.bounds.height,
                }
            };
            let (nearest_index, nearest) = tree
                .iter()
                .enumerate()
                .min_by(|(_, (a, _)), (_, (b, _))| {
                    a.distance(sample).total_cmp(&b.distance(sample))
                })
                .map(|(index, (point, _))| (index, *point))
                .unwrap_or((0, start));
            let distance = nearest.distance(sample);
            if distance < 1.0e-9 {
                continue;
            }
            let scale = self.step_size.min(distance) / distance;
            let mut next = Point {
                x: nearest.x + (sample.x - nearest.x) * scale,
                y: nearest.y + (sample.y - nearest.y) * scale,
            };
            let force = self.apf_force(next);
            next.x = (next.x + force.x * 0.42).clamp(0.0, self.bounds.width);
            next.y = (next.y + force.y * 0.42).clamp(0.0, self.bounds.height);
            if self.point_blocked(next) || self.segment_blocked(nearest, next) {
                continue;
            }
            tree.push((next, nearest_index));
            if next.distance(goal) <= threshold && !self.segment_blocked(next, goal) {
                let mut path = vec![goal];
                let mut cursor = tree.len() - 1;
                while cursor != 0 {
                    let (point, parent) = tree[cursor];
                    path.push(point);
                    cursor = parent;
                }
                path.push(start);
                path.reverse();
                return Ok(simplify(path));
            }
        }
        if self.segment_blocked(start, goal) {
            Err(PlanError::BlockedFallback)
        } else {
            Ok(vec![start, goal])
        }
    }

    #[must_use]
    pub fn segment_blocked(&self, a: Point, b: Point) -> bool {
        self.obstacles
            .iter()
            .any(|obstacle| segment_circle(a, b, *obstacle))
    }

    fn point_blocked(&self, point: Point) -> bool {
        self.obstacles
            .iter()
            .any(|obstacle| point.distance(obstacle.center) <= obstacle.radius)
    }
}

fn valid_point(point: Point, bounds: Bounds) -> bool {
    point.x.is_finite()
        && point.y.is_finite()
        && point.x >= 0.0
        && point.y >= 0.0
        && point.x <= bounds.width
        && point.y <= bounds.height
}

fn segment_circle(a: Point, b: Point, obstacle: Obstacle) -> bool {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let denominator = dx * dx + dy * dy;
    let t = if denominator <= 1.0e-12 {
        0.0
    } else {
        (((obstacle.center.x - a.x) * dx + (obstacle.center.y - a.y) * dy) / denominator)
            .clamp(0.0, 1.0)
    };
    Point {
        x: a.x + t * dx,
        y: a.y + t * dy,
    }
    .distance(obstacle.center)
        <= obstacle.radius
}

fn simplify(path: Vec<Point>) -> Vec<Point> {
    let mut result = Vec::with_capacity(path.len());
    for point in path {
        if result
            .last()
            .is_none_or(|last: &Point| last.distance(point) >= 0.75)
        {
            result.push(point);
        }
    }
    result
}

struct XorShift64(u64);
impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    fn unit(&mut self) -> f64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        (value as f64) / (u64::MAX as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn planner() -> Planner {
        Planner {
            obstacles: vec![Obstacle {
                center: Point { x: 5.0, y: 5.0 },
                radius: 2.0,
            }],
            repulsion_distance: 5.0,
            step_size: 1.5,
            bounds: Bounds {
                width: 10.0,
                height: 10.0,
            },
        }
    }

    #[test]
    fn force_pushes_away() {
        assert!(planner().apf_force(Point { x: 1.0, y: 5.0 }).x < 0.0);
    }

    #[test]
    fn blocked_direct_fallback_rejects() {
        let mut p = planner();
        p.step_size = 20.0;
        assert_eq!(
            p.plan(Point { x: 0.0, y: 5.0 }, Point { x: 10.0, y: 5.0 }, 1, 4),
            Err(PlanError::BlockedFallback)
        );
    }
}
