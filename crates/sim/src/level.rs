use glam::{Vec3, vec3};

/// What a solid is made of. Only affects how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    Floor,
    Wall,
    Platform,
    Trim,
    Roof,
    Pillar,
    Stairs,
    Bridge,
    House,
    Crate,
    /// Edge of the playable area.
    Boundary,
}

/// An axis-aligned box that blocks movement and shots.
#[derive(Clone, Copy, Debug)]
pub struct Solid {
    pub min: Vec3,
    pub max: Vec3,
    pub surface: Surface,
    /// Which breakable piece of the level this is, if any.
    pub piece: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PieceKind {
    Glass,
    Wall,
    Bridge,
}

/// Part of the level that is either whole or gone. Its number is its place in
/// [`Level::pieces`].
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub kind: PieceKind,
    pub min: Vec3,
    pub max: Vec3,
}

impl Piece {
    pub fn health(&self) -> f32 {
        match self.kind {
            // Two nails or a few pellets.
            PieceKind::Glass => 15.0,
            // Two rockets, or a long burst of anything else.
            PieceKind::Wall | PieceKind::Bridge => 180.0,
        }
    }
}

impl Solid {
    pub fn new(min: Vec3, max: Vec3, surface: Surface) -> Self {
        Self { min, max, surface, piece: None }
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
    pub piece: Option<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Level {
    pub solids: Vec<Solid>,
    pub spawns: Vec<Spawn>,
    pub pickups: Vec<Pickup>,
    pub waypoints: Vec<Vec3>,
    pub pieces: Vec<Piece>,
    /// One bit per piece: set when it is broken and no longer there.
    pub broken: u32,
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

    /// Adds a breakable box.
    pub fn add_piece(&mut self, min: Vec3, max: Vec3, kind: PieceKind) {
        let surface = match kind {
            PieceKind::Glass | PieceKind::Wall => Surface::Wall,
            PieceKind::Bridge => Surface::Bridge,
        };
        let piece = Some(self.pieces.len() as u8);
        self.solids.push(Solid { piece, ..Solid::new(min, max, surface) });
        self.pieces.push(Piece { kind, min, max });
        assert!(self.pieces.len() <= 32, "a level has room for 32 breakable pieces");
    }

    /// Everything that is there right now.
    pub fn standing(&self) -> impl Iterator<Item = &Solid> {
        self.solids.iter().filter(|s| s.piece.is_none_or(|p| self.broken >> p & 1 == 0))
    }

    /// Moves a box with half-size `half` along `delta` and returns the first contact.
    pub fn sweep(&self, from: Vec3, delta: Vec3, half: Vec3) -> Option<Hit> {
        let (low, high) = (from.min(from + delta) - half, from.max(from + delta) + half);
        self.standing()
            .filter(|s| s.min.cmple(high).all() && s.max.cmpge(low).all())
            .filter_map(|s| Some((segment_box(from, delta, s.min - half, s.max + half)?, s.piece)))
            .min_by(|a, b| a.0.0.total_cmp(&b.0.0))
            .map(|((t, normal), piece)| Hit { t, normal, piece })
    }

    /// Distance to the first solid along unit vector `dir`, up to `max`.
    pub fn raycast(&self, from: Vec3, dir: Vec3, max: f32) -> Option<f32> {
        self.sweep(from, dir * max, Vec3::ZERO).map(|hit| hit.t * max)
    }

    pub fn line_of_sight(&self, a: Vec3, b: Vec3) -> bool {
        self.sweep(a, b - a, Vec3::ZERO).is_none()
    }

    pub fn overlaps(&self, pos: Vec3, half: Vec3) -> bool {
        self.standing().any(|s| (s.min - half).cmplt(pos).all() && (s.max + half).cmpgt(pos).all())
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

    /// The cathedral district. A cathedral with an open nave, galleries and a walkable
    /// roof stands between two blocks, joined to them by bridges and flying buttresses.
    /// Everything is mirrored through the centre, so no side has an advantage.
    pub fn cathedral() -> Self {
        use Surface::*;
        let mut level = Self::default();
        let mut one = |x: [f32; 2], y: [f32; 2], z: [f32; 2], surface| {
            level.solids.push(Solid::new(vec3(x[0], y[0], z[0]), vec3(x[1], y[1], z[1]), surface));
        };
        one([-42.0, 42.0], [-1.0, 0.0], [-42.0, 42.0], Floor);
        // A hole in the cathedral roof lets rain, light and players in.
        one([-10.0, 10.0], [12.0, 12.5], [4.0, 20.0], Roof);
        one([-10.0, 10.0], [12.0, 12.5], [-20.0, -4.0], Roof);

        // Every box below also gets a twin on the opposite side.
        let mut add = |x: [f32; 2], y: [f32; 2], z: [f32; 2], surface| {
            one(x, y, z, surface);
            one([-x[1], -x[0]], y, [-z[1], -z[0]], surface);
        };
        add([40.0, 42.0], [0.0, 60.0], [-42.0, 42.0], Boundary);
        add([-40.0, 40.0], [0.0, 60.0], [40.0, 42.0], Boundary);
        add([3.0, 10.0], [12.0, 12.5], [-4.0, 4.0], Roof);

        // Front wall with a tall door; the east wall has a street door and a gallery door.
        // Gaps are left for the breakable pieces, which are added at the end.
        add([-10.0, -8.6], [0.0, 12.0], [19.0, 20.0], Wall);
        add([-8.6, -6.4], [0.0, 5.4], [19.0, 20.0], Wall);
        add([-8.6, -6.4], [9.5, 12.0], [19.0, 20.0], Wall);
        add([-6.4, -2.5], [0.0, 12.0], [19.0, 20.0], Wall);
        add([2.5, 10.0], [0.0, 12.0], [19.0, 20.0], Wall);
        add([-2.5, 2.5], [6.0, 12.0], [19.0, 20.0], Wall);
        add([9.0, 10.0], [0.0, 12.0], [2.5, 5.4], Wall);
        add([9.0, 10.0], [0.0, 5.4], [5.4, 7.6], Wall);
        add([9.0, 10.0], [9.5, 12.0], [5.4, 7.6], Wall);
        add([9.0, 10.0], [0.0, 12.0], [7.6, 7.8], Wall);
        add([9.0, 10.0], [3.2, 12.0], [7.8, 10.8], Wall);
        add([9.0, 10.0], [0.0, 12.0], [10.8, 19.0], Wall);
        add([9.0, 10.0], [4.0, 12.0], [-2.5, 2.5], Wall);
        add([9.0, 10.0], [0.0, 12.0], [-6.0, -2.5], Wall);
        add([9.0, 10.0], [0.0, 5.0], [-9.0, -6.0], Wall);
        add([9.0, 10.0], [8.5, 12.0], [-9.0, -6.0], Wall);
        add([9.0, 10.0], [0.0, 12.0], [-19.0, -14.1], Wall);
        add([9.0, 10.0], [0.0, 5.4], [-14.1, -11.9], Wall);
        add([9.0, 10.0], [9.5, 12.0], [-14.1, -11.9], Wall);
        add([9.0, 10.0], [0.0, 12.0], [-11.9, -9.0], Wall);
        // Four towers and two gables stand on the roof.
        add([6.0, 10.0], [12.5, 25.0], [16.0, 20.0], Wall);
        add([-10.0, -6.0], [12.5, 25.0], [16.0, 20.0], Wall);
        add([-4.0, 4.0], [12.5, 18.5], [19.0, 20.0], Wall);
        // Nave pillars, and the gallery with its stairs.
        for z in [-14.0, -7.0, 7.0, 14.0] {
            add([4.4, 5.6], [0.0, 12.0], [z - 0.6, z + 0.6], Pillar);
        }
        add([6.0, 9.0], [4.5, 5.0], [-19.0, 11.0], Platform);
        for i in 0..9 {
            let i = i as f32;
            let z = [18.2 - 0.8 * i, 19.0 - 0.8 * i];
            add([6.0, 9.0], [0.0, 0.5 + 0.5 * i], z, Stairs);
        }
        add([-1.6, 1.6], [0.0, 1.0], [10.0, 11.6], Platform);

        // Side block: a terrace at gallery height and a taller house behind it.
        // A sealed tunnel runs through the terrace.
        add([20.0, 25.5], [0.0, 5.0], [-12.0, 12.0], House);
        add([25.5, 28.5], [3.2, 5.0], [-12.0, 12.0], House);
        add([28.5, 30.0], [0.0, 5.0], [-12.0, 12.0], House);
        add([30.0, 40.0], [0.0, 9.0], [-12.0, 12.0], House);
        add([10.0, 11.5], [4.6, 5.0], [-9.0, -6.0], Bridge);
        add([18.5, 20.0], [4.6, 5.0], [-9.0, -6.0], Bridge);
        add([17.0, 20.0], [0.0, 5.0], [0.0, 2.0], Stairs);
        for i in 0..9 {
            let i = i as f32;
            let z = [2.0 + 0.9 * i, 2.9 + 0.9 * i];
            add([17.0, 20.0], [0.0, 4.5 - 0.5 * i], z, Stairs);
        }
        add([28.0, 30.0], [5.0, 7.0], [6.0, 9.0], Crate);
        add([24.0, 25.5], [5.0, 6.4], [-6.0, -2.5], Crate);
        // Flying buttress from the house roof up to the cathedral roof.
        for i in 0..6 {
            let i = i as f32;
            let x = [30.0 - 20.0 / 6.0 * (i + 1.0), 30.0 - 20.0 / 6.0 * i];
            add(x, [8.7 + 0.5 * i, 9.5 + 0.5 * i], [-0.9, 0.9], Bridge);
        }

        // One corner is a solid house climbed by crates, the next an open market hall.
        add([24.0, 40.0], [0.0, 7.2], [24.0, 40.0], House);
        add([21.6, 24.0], [0.0, 2.4], [30.0, 33.0], Crate);
        add([21.6, 24.0], [0.0, 4.8], [33.0, 36.0], Crate);
        add([-40.0, -24.0], [4.5, 5.0], [24.0, 40.0], Roof);
        for x in [-39.0, -32.0, -25.0] {
            for z in [25.0, 32.0, 39.0] {
                add([x - 0.5, x + 0.5], [0.0, 4.5], [z - 0.5, z + 0.5], Pillar);
            }
        }
        add([-24.0, -21.0], [0.0, 5.0], [27.0, 30.0], Stairs);
        for i in 0..9 {
            let i = i as f32;
            let z = [30.0 + 0.9 * i, 30.9 + 0.9 * i];
            add([-24.0, -21.0], [0.0, 4.5 - 0.5 * i], z, Stairs);
        }

        // Squares and streets: a monument and things to hide behind.
        add([-2.0, 2.0], [0.0, 0.9], [28.0, 32.0], Platform);
        add([-0.8, 0.8], [0.9, 2.6], [29.2, 30.8], Pillar);
        add([9.0, 13.0], [0.0, 1.5], [26.0, 27.4], Crate);
        add([-14.0, -12.6], [0.0, 1.9], [30.0, 34.0], Crate);
        add([13.5, 15.0], [0.0, 1.5], [-18.0, -15.0], Crate);
        add([27.0, 31.0], [0.0, 1.9], [17.0, 18.5], Crate);

        for (x, y, z, kind) in [
            // Windows of the gallery.
            ([9.0, 10.0], [5.4, 9.5], [5.4, 7.6], PieceKind::Glass),
            ([9.0, 10.0], [5.4, 9.5], [-14.1, -11.9], PieceKind::Glass),
            ([-8.6, -6.4], [5.4, 9.5], [19.0, 20.0], PieceKind::Glass),
            // From the aisle to the street, and both ends of the tunnel.
            ([9.0, 10.0], [0.0, 3.2], [7.8, 10.8], PieceKind::Wall),
            ([25.5, 28.5], [0.0, 3.2], [11.0, 12.0], PieceKind::Wall),
            ([25.5, 28.5], [0.0, 3.2], [-12.0, -11.0], PieceKind::Wall),
            // From the gallery to the terrace.
            ([11.5, 18.5], [4.6, 5.0], [-9.0, -6.0], PieceKind::Bridge),
        ] {
            level.add_piece(vec3(x[0], y[0], z[0]), vec3(x[1], y[1], z[1]), kind);
            level.add_piece(vec3(-x[1], y[0], -z[1]), vec3(-x[0], y[1], -z[0]), kind);
        }

        use std::f32::consts::{FRAC_PI_2, PI};
        let stand = |x: f32, floor: f32, z: f32| vec3(x, floor + crate::HALF.y + 0.01, z);
        use PickupKind::*;
        for s in [-1.0f32, 1.0] {
            let turn = if s < 0.0 { PI } else { 0.0 };
            for (x, y, z, yaw) in [
                (0.0, 0.0, 36.5, 0.0),
                (35.0, 0.0, 21.0, FRAC_PI_2),
                (35.0, 9.0, -8.0, FRAC_PI_2),
                (-34.0, 5.0, 35.0, 0.0),
                (15.0, 0.0, -24.0, FRAC_PI_2),
                (0.0, 0.0, 16.0, 0.0),
            ] {
                level.spawns.push(Spawn { pos: stand(x * s, y, z * s), yaw: yaw + turn });
            }
            for (x, y, z, kind) in [
                (7.0, 12.5, 10.0, Rockets),
                (0.0, 1.0, 10.8, Armor),
                (7.5, 5.0, -16.0, Nails),
                (25.0, 5.0, 9.0, Rockets),
                (35.0, 9.0, 8.0, Health),
                (32.0, 7.2, 32.0, Armor),
                (-32.0, 5.0, 28.5, Nails),
                (-28.5, 0.0, 35.5, Health),
                (15.0, 0.0, -10.0, Nails),
                (35.0, 0.0, 15.0, Shells),
                (5.0, 0.0, 34.0, Health),
                (12.5, 0.0, 14.0, Health),
                (0.0, 0.0, 24.0, Shells),
                (27.0, 0.0, 0.0, Armor),
            ] {
                level.pickups.push(Pickup { pos: vec3(x * s, y + 0.6, z * s), kind });
            }
            for (x, y, z) in [
                // Nave, gallery and roof.
                (0.0, 0.0, 6.0),
                (0.0, 0.0, 14.5),
                (7.5, 0.0, 0.0),
                (2.5, 0.0, 17.0),
                (7.5, 0.5, 18.6),
                (7.5, 5.0, 9.0),
                (7.5, 5.0, 0.0),
                (7.5, 5.0, -7.5),
                (7.5, 5.0, -16.0),
                (7.0, 12.5, 0.0),
                (7.0, 12.5, 10.0),
                (0.0, 12.5, 14.0),
                // Street, terrace and house roof.
                (0.0, 0.0, 22.5),
                (13.0, 0.0, 0.0),
                (13.0, 0.0, 12.0),
                (13.0, 0.0, -12.0),
                (15.0, 5.0, -7.5),
                (22.0, 5.0, -7.5),
                (18.5, 5.0, 1.0),
                (18.5, 0.0, 12.0),
                (22.0, 5.0, 3.0),
                (26.0, 5.0, 7.5),
                (29.0, 7.0, 7.5),
                (32.0, 9.0, 7.5),
                (32.0, 9.0, 0.0),
                (35.0, 9.0, -8.0),
                (20.0, 11.0, 0.0),
                // Squares and corners.
                (5.5, 0.0, 33.0),
                (-7.0, 0.0, 36.0),
                (17.0, 0.0, 20.5),
                (24.0, 0.0, 20.5),
                (36.0, 0.0, 19.0),
                (34.0, 0.0, 14.5),
                (19.5, 0.0, 31.5),
                (22.8, 2.4, 31.5),
                (22.8, 4.8, 34.5),
                (27.0, 7.2, 34.0),
                (32.0, 7.2, 32.0),
                (-17.0, 0.0, 24.0),
                (-22.5, 0.0, 39.2),
                (-18.5, 0.0, 36.5),
                (-22.5, 5.0, 28.5),
                (-28.0, 5.0, 28.5),
                (-34.0, 5.0, 35.0),
                (-28.5, 0.0, 28.5),
                (-35.5, 0.0, 35.5),
                (-28.5, 0.0, 20.5),
                // Beside the breakable pieces, and inside the tunnel.
                (7.5, 5.0, 6.5),
                (7.5, 5.0, -13.0),
                (12.5, 0.0, 6.5),
                (-7.5, 0.0, 22.8),
                (7.5, 0.0, 9.3),
                (12.0, 0.0, 9.3),
                (27.0, 0.0, 14.0),
                (27.0, 0.0, 8.0),
                (27.0, 0.0, 0.0),
                (27.0, 0.0, -8.0),
                (27.0, 0.0, -14.0),
            ] {
                level.waypoints.push(stand(x * s, y, z * s));
            }
        }
        level
    }
}
