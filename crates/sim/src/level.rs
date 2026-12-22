use glam::{Vec3, vec3};

/// What a solid is made of. Only affects how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Floor,
    Wall,
    Platform,
    Trim,
}

/// An axis-aligned box that blocks movement and shots.
#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub min: Vec3,
    pub max: Vec3,
    pub surface: Surface,
}

impl Solid {
    pub fn new(min: Vec3, max: Vec3, surface: Surface) -> Self {
        Self { min, max, surface }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Spawn {
    pub pos: Vec3,
    pub yaw: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PickupKind {
    Health,
    Armor,
    Shells,
    Nails,
    Rockets,
}

#[derive(Clone, Copy, Debug)]
pub struct Pickup {
    pub pos: Vec3,
    pub kind: PickupKind,
}

/// First contact of a moving box. `t` is the fraction of the move completed.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f32,
    pub normal: Vec3,
}

#[derive(Clone, Debug, Default)]
pub struct Level {
    pub solids: Vec<Solid>,
    pub spawns: Vec<Spawn>,
    pub pickups: Vec<Pickup>,
    pub waypoints: Vec<Vec3>,
}

/// Entry point of a segment into a box: `(fraction, normal)`.
/// A segment that starts inside, or only slides along a face, does not hit.
pub(crate) fn segment_box(from: Vec3, delta: Vec3, min: Vec3, max: Vec3) -> Option<(f32, Vec3)> {
    let (mut enter, mut exit, mut normal) = (f32::NEG_INFINITY, 1.0f32, Vec3::ZERO);
    for axis in 0..3 {
        let (p, d, lo, hi) = (from[axis], delta[axis], min[axis], max[axis]);
        if d == 0.0 {
            if p <= lo || p >= hi {
                return None;
            }
            continue;
        }
        let (near, far) = if d > 0.0 { (lo, hi) } else { (hi, lo) };
        let t = (near - p) / d;
        if t > enter {
            enter = t;
            normal = Vec3::ZERO;
            normal[axis] = -d.signum();
        }
        exit = exit.min((far - p) / d);
    }
    (enter >= 0.0 && enter < exit).then_some((enter, normal))
}

impl Level {
    pub fn from_solids(solids: Vec<Solid>) -> Self {
        Self { solids, ..Default::default() }
    }

    /// Moves a box with half-size `half` along `delta` and returns the first contact.
    pub fn sweep(&self, from: Vec3, delta: Vec3, half: Vec3) -> Option<Hit> {
        let (low, high) = (from.min(from + delta) - half, from.max(from + delta) + half);
        self.solids
            .iter()
            .filter(|s| s.min.cmple(high).all() && s.max.cmpge(low).all())
            .filter_map(|s| segment_box(from, delta, s.min - half, s.max + half))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(t, normal)| Hit { t, normal })
    }

    /// Distance to the first solid along unit vector `dir`, up to `max`.
    pub fn raycast(&self, from: Vec3, dir: Vec3, max: f32) -> Option<f32> {
        self.sweep(from, dir * max, Vec3::ZERO).map(|hit| hit.t * max)
    }

    pub fn line_of_sight(&self, a: Vec3, b: Vec3) -> bool {
        self.sweep(a, b - a, Vec3::ZERO).is_none()
    }

    pub fn overlaps(&self, pos: Vec3, half: Vec3) -> bool {
        self.solids
            .iter()
            .any(|s| (s.min - half).cmplt(pos).all() && (s.max + half).cmpgt(pos).all())
    }

    /// The plain test level: a central tower, bridges to two side galleries,
    /// and four corner platforms that can be vaulted.
    pub fn arena() -> Self {
        use Surface::*;
        let mut level = Self::default();
        let mut add = |x: [f32; 2], y: [f32; 2], z: [f32; 2], surface| {
            level.solids.push(Solid::new(
                vec3(x[0].min(x[1]), y[0], z[0].min(z[1])),
                vec3(x[0].max(x[1]), y[1], z[0].max(z[1])),
                surface,
            ));
        };

        add([-31.0, 31.0], [-1.0, 0.0], [-31.0, 31.0], Floor);
        for s in [-1.0, 1.0] {
            add([30.0 * s, 31.0 * s], [0.0, 14.0], [-31.0, 31.0], Wall);
            add([-30.0, 30.0], [0.0, 14.0], [30.0 * s, 31.0 * s], Wall);
        }

        // Central tower with a spire, reached by stairs from north and south.
        add([-5.0, 5.0], [0.0, 4.0], [-5.0, 5.0], Platform);
        add([-1.0, 1.0], [4.0, 14.0], [-1.0, 1.0], Trim);
        for s in [-1.0, 1.0] {
            for i in 0..7 {
                let i = i as f32;
                let z = [(5.0 + 0.7 * i) * s, (5.7 + 0.7 * i) * s];
                add([-2.0, 2.0], [0.0, 3.5 - 0.5 * i], z, Platform);
            }
            // Side gallery and the bridge to it.
            add([24.0 * s, 30.0 * s], [0.0, 4.0], [-12.0, 12.0], Platform);
            add([5.0 * s, 24.0 * s], [3.6, 4.0], [-1.5, 1.5], Trim);
            for t in [-1.0, 1.0] {
                add([20.0 * s, 30.0 * s], [0.0, 2.0], [20.0 * t, 30.0 * t], Platform);
                for i in 0..4 {
                    let i = i as f32;
                    let z = [(20.0 - 2.0 * i) * t, (18.0 - 2.0 * i) * t];
                    add([25.0 * s, 30.0 * s], [0.0, 2.0 + 0.5 * i], z, Platform);
                }
                add([11.0 * s, 13.0 * s], [0.0, 9.0], [11.0 * t, 13.0 * t], Trim);
                add([13.5 * s, 14.5 * s], [0.0, 2.0], [4.0 * t, 8.0 * t], Wall);
            }
            add([-1.5, 1.5], [0.0, 1.5], [18.0 * s, 21.0 * s], Wall);
        }

        use std::f32::consts::{FRAC_PI_4, PI};
        let stand = |x: f32, floor: f32, z: f32| vec3(x, floor + crate::HALF.y + 0.01, z);
        for (x, z, yaw) in [
            (-25.0, -25.0, PI + FRAC_PI_4),
            (25.0, -25.0, PI - FRAC_PI_4),
            (-25.0, 25.0, -FRAC_PI_4),
            (25.0, 25.0, FRAC_PI_4),
        ] {
            level.spawns.push(Spawn { pos: stand(x, 2.0, z), yaw });
        }
        for (x, y, z, yaw) in [
            (-18.0, 0.0, 0.0, -PI / 2.0),
            (18.0, 0.0, 0.0, PI / 2.0),
            (0.0, 0.0, 26.0, 0.0),
            (0.0, 0.0, -26.0, PI),
            (-27.0, 4.0, 0.0, -PI / 2.0),
            (27.0, 4.0, 0.0, PI / 2.0),
        ] {
            level.spawns.push(Spawn { pos: stand(x, y, z), yaw });
        }

        use PickupKind::*;
        let mut item = |x: f32, floor: f32, z: f32, kind| {
            level.pickups.push(Pickup { pos: vec3(x, floor + 0.6, z), kind });
        };
        item(0.0, 4.0, 3.0, Rockets);
        item(0.0, 4.0, -3.0, Armor);
        for s in [-1.0, 1.0] {
            item(27.0 * s, 4.0, 8.0 * s, Rockets);
            item(27.0 * s, 4.0, -8.0 * s, Health);
            item(22.0 * s, 2.0, 22.0 * s, Nails);
            item(22.0 * s, 2.0, -22.0 * s, Shells);
            item(9.0 * s, 0.0, 0.0, Nails);
            item(16.0 * s, 0.0, 16.0 * s, Health);
            item(16.0 * s, 0.0, -16.0 * s, Health);
            item(0.0, 0.0, 24.0 * s, Nails);
        }

        let mut point = |x, floor, z| level.waypoints.push(stand(x, floor, z));
        for s in [-1.0, 1.0] {
            for t in [-1.0, 1.0] {
                point(24.0 * s, 2.0, 24.0 * t);
                point(27.5 * s, 2.0, 19.0 * t);
                point(27.0 * s, 4.0, 9.0 * t);
                point(3.5 * s, 4.0, 3.5 * t);
                point(17.0 * s, 0.0, 17.0 * t);
                point(8.0 * s, 0.0, 8.0 * t);
                point(17.0 * s, 0.0, 6.0 * t);
                point(6.0 * s, 0.0, 22.0 * t);
            }
            point(26.0 * s, 4.0, 0.0);
            point(14.0 * s, 4.0, 0.0);
            point(4.0 * s, 4.0, 0.0);
            point(9.0 * s, 0.0, 0.0);
            point(0.0, 0.0, 13.0 * s);
            point(0.0, 4.0, 4.0 * s);
            point(0.0, 0.0, 25.0 * s);
        }
        level
    }
}
