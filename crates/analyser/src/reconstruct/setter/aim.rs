//! Where a set should go, and the flight that takes it there. A hitter wants the
//! ball about a metre off the net: close enough to hit down over it, far
//! enough not to touch it. A high set to a pin peaks one to two metres above
//! the antenna and comes down nearly straight, so the hitter's timing doesn't
//! hang on a perfect tempo (see DECISIONS.md, "Setter studio").

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::super::flight::{DRAG, G};
use super::{V3, add, scale};

/// The hitter a set is for.
#[derive(Serialize, Deserialize, TS, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Aim {
    /// Whichever the set went nearest.
    Auto,
    /// Left front: the outside hitter, the usual high ball.
    Outside,
    /// A quick set to the middle hitter in front of the setter.
    Middle,
    /// A high set to the middle of the net, as younger teams play it.
    HighMiddle,
    /// Right front, behind the setter: the opposite.
    Opposite,
    /// A back-row attack from behind the three-metre line, the pipe.
    Back,
}

impl Aim {
    pub fn name(self) -> &'static str {
        match self {
            Aim::Auto | Aim::Outside => "the outside hitter (left front)",
            Aim::Middle => "the middle (a quick set)",
            Aim::HighMiddle => "the middle (a high set)",
            Aim::Opposite => "the opposite (right front)",
            Aim::Back => "a back-row hitter (pipe)",
        }
    }
}

/// The setter's half of the court as their team faces the net: metres across
/// from their left sideline, and off the net into their own half.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Half {
    /// -1 for the half where y < 9, else 1.
    pub side: f64,
}

impl Half {
    pub fn of(y: f64) -> Half {
        Half {
            side: if y < 9.0 { -1.0 } else { 1.0 },
        }
    }

    /// Across the court from this team's left sideline, where the outside
    /// hitter attacks.
    pub fn across(self, p: V3) -> f64 {
        if self.side < 0.0 { p[0] } else { 9.0 - p[0] }
    }

    /// Off the net into this team's half; less than nought is over the net.
    pub fn off(self, p: V3) -> f64 {
        (p[1] - 9.0) * self.side
    }

    pub fn place(self, across: f64, off: f64, z: f64) -> V3 {
        let x = if self.side < 0.0 { across } else { 9.0 - across };
        [x, 9.0 + self.side * off, z]
    }

    /// The way towards the left sideline, along the net.
    pub fn left(self) -> V3 {
        [if self.side < 0.0 { -1.0 } else { 1.0 }, 0.0, 0.0]
    }
}

/// Where a set for one hitter should arrive, and how good is good enough.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub aim: Aim,
    /// Where the hitter meets the ball.
    pub at: V3,
    /// How high it peaks, and the heights that still work.
    pub apex: f64,
    pub apex_range: (f64, f64),
    /// Metres off the net that still work.
    pub off_range: (f64, f64),
    /// Metres across from the left sideline that still work.
    pub across_range: (f64, f64),
}

/// The best place for a set to `aim` from a setter at `setter`, with a net
/// `net` high and a hitter who meets the ball `hitting` high.
pub fn target(aim: Aim, half: Half, setter: V3, net: f64, hitting: f64) -> Target {
    let across = half.across(setter);
    let (along, off, apex, apex_range, off_range, across_range) = match aim {
        Aim::Auto | Aim::Outside => (
            0.6,
            1.0,
            net + 2.0,
            (net + 1.2, net + 3.0),
            (0.5, 1.8),
            (0.15, 1.6),
        ),
        Aim::Opposite => (
            8.4,
            1.0,
            net + 1.8,
            (net + 1.0, net + 3.0),
            (0.5, 1.8),
            (7.4, 8.85),
        ),
        Aim::Middle => {
            // In front of the setter, towards the outside hitter.
            let at = (across - 1.0).clamp(1.5, 7.5);
            (
                at,
                0.7,
                (hitting + 0.3).max(net + 0.5),
                (net + 0.2, net + 1.4),
                (0.3, 1.4),
                (at - 1.0, at + 0.8),
            )
        }
        Aim::HighMiddle => (
            4.5,
            1.0,
            net + 1.6,
            (net + 0.8, net + 3.0),
            (0.5, 1.8),
            (3.0, 6.0),
        ),
        Aim::Back => (
            4.5,
            3.3,
            net + 1.6,
            (net + 0.9, net + 2.8),
            (2.4, 4.5),
            (3.0, 6.0),
        ),
    };
    Target {
        aim,
        at: half.place(along, off, hitting),
        apex,
        apex_range,
        off_range,
        across_range,
    }
}

/// What the hitter really did, for a set to be fitted to.
#[derive(Clone, Copy, Debug)]
pub struct Came {
    /// Where their approach started, and where they left the floor.
    pub from: V3,
    pub takeoff: V3,
    /// Where they hit it, and how high the set peaked.
    pub hit: V3,
    pub peak: Option<f64>,
    /// Where they usually hit from there: metres across and off the net.
    pub usual: Option<[f64; 2]>,
}

/// The furthest a better set is put from where the hitter really met the ball,
/// across and off the net: a little better, not another play.
const NUDGE_M: f64 = 0.6;

impl Target {
    /// The same set for this hitter as they really came in: in front of them, on
    /// the line of their own approach and where they usually hit, inside the
    /// antenna and a good way off the net, and no further from where they
    /// met it than that takes.
    pub fn fitted(self, half: Half, came: &Came) -> Target {
        let hit = [half.across(came.hit), half.off(came.hit)];
        // Straight on from where they came from and to: halfway between is
        // where they'd have met it had they not had to chase it sideways.
        let ahead = 0.5 * (half.across(came.from) + half.across(came.takeoff));
        let across = came.usual.map_or(ahead, |u| (2.0 * ahead + u[0]) / 3.0);
        let off = came.usual.map_or(half.off(self.at), |u| 0.5 * (half.off(self.at) + u[1]));
        let within = |v: f64, from: f64, range: (f64, f64), inside: f64| {
            // As near to what is wanted as the nudge allows, but always good.
            v.clamp(from - NUDGE_M, from + NUDGE_M).clamp(range.0 + inside, range.1 - inside)
        };
        let at = half.place(
            within(across, hit[0], self.across_range, 0.25),
            within(off, hit[1], self.off_range, 0.3),
            self.at[2],
        );
        // As high as it was, if that was a good height.
        let apex = came.peak.map_or(self.apex, |p| 0.5 * (p.clamp(self.apex_range.0, self.apex_range.1) + self.apex));
        Target { at, apex: apex.max(at[2] + 0.3), ..self }
    }
}

/// Which hitter a set that arrived at `arrived`, `tempo` seconds after it was
/// played, was most likely for.
pub fn classify(half: Half, arrived: V3, tempo: Option<f64>) -> Aim {
    let (across, off) = (half.across(arrived), half.off(arrived));
    let quick = tempo.is_some_and(|t| t < 0.6);
    if off > 2.6 {
        Aim::Back
    } else if quick && (2.0..=7.0).contains(&across) {
        Aim::Middle
    } else if across < 3.0 {
        Aim::Outside
    } else if across > 6.0 {
        Aim::Opposite
    } else if tempo.is_some_and(|t| t <= 0.9) {
        Aim::Middle
    } else {
        Aim::HighMiddle
    }
}

/// One step of a flight through the air, with drag: the midpoint method, as the
/// rally's flights are worked out.
fn step(p: &mut V3, v: &mut V3, dt: f64) {
    let pull = |v: V3| {
        let speed = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        [-DRAG * speed * v[0], -DRAG * speed * v[1], -G - DRAG * speed * v[2]]
    };
    let half = add(*v, scale(pull(*v), dt / 2.0));
    *p = add(*p, scale(half, dt));
    *v = add(*v, scale(pull(half), dt));
}

/// Thrown from `from` at `v`: how high it peaks, and how far along the ground
/// it has gone and when, as it comes down through `through`.
pub fn fly(from: V3, v: V3, through: f64) -> Option<(f64, f64, f64)> {
    let dt = 1.0 / 500.0;
    let (mut p, mut v, mut t) = (from, v, 0.0);
    let mut top = from[2];
    while t < 6.0 {
        let was = p;
        step(&mut p, &mut v, dt);
        t += dt;
        top = top.max(p[2]);
        if v[2] < 0.0 && p[2] <= through && was[2] > through {
            let k = (was[2] - through) / (was[2] - p[2]).max(1e-12);
            let at = [
                was[0] + (p[0] - was[0]) * k,
                was[1] + (p[1] - was[1]) * k,
            ];
            let gone = (at[0] - from[0]).hypot(at[1] - from[1]);
            return Some((top, gone, t - dt + dt * k));
        }
    }
    None
}

/// The flight from `from` that peaks `apex` high and comes down through `to`:
/// how fast it leaves, and how long it takes.
pub fn flight(from: V3, to: V3, apex: f64) -> Option<(V3, f64)> {
    let apex = apex.max(from[2] + 0.1).max(to[2] + 0.1);
    let way = [to[0] - from[0], to[1] - from[1]];
    let distance = way[0].hypot(way[1]);
    let dir = if distance > 1e-6 {
        [way[0] / distance, way[1] / distance]
    } else {
        [0.0, 0.0]
    };
    // Without drag, to start from.
    let up = (2.0 * G * (apex - from[2])).sqrt();
    let down = (2.0 * (apex - to[2]) / G).sqrt();
    let mut x = [up, distance / (up / G + down)];
    let miss = |x: [f64; 2]| {
        let v = [dir[0] * x[1], dir[1] * x[1], x[0]];
        fly(from, v, to[2]).map(|(top, gone, _)| [top - apex, gone - distance])
    };
    for _ in 0..40 {
        let r = miss(x)?;
        if r[0].abs() < 1e-4 && r[1].abs() < 1e-4 {
            break;
        }
        // How each part changes with each speed.
        let h = 1e-4;
        let a = miss([x[0] + h, x[1]])?;
        let b = miss([x[0], x[1] + h])?;
        let j = [
            [(a[0] - r[0]) / h, (b[0] - r[0]) / h],
            [(a[1] - r[1]) / h, (b[1] - r[1]) / h],
        ];
        let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        if det.abs() < 1e-12 {
            return None;
        }
        let dx = [
            (j[1][1] * r[0] - j[0][1] * r[1]) / det,
            (j[0][0] * r[1] - j[1][0] * r[0]) / det,
        ];
        // No more than a metre a second at a time, so it can't run off.
        let most = dx[0].abs().max(dx[1].abs()).max(1.0);
        x = [x[0] - dx[0] / most, (x[1] - dx[1] / most).max(0.0)];
    }
    let v = [dir[0] * x[1], dir[1] * x[1], x[0]];
    let (top, gone, lasts) = fly(from, v, to[2])?;
    ((top - apex).abs() < 0.02 && (gone - distance).abs() < 0.02).then_some((v, lasts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_are_seen_from_their_own_side() {
        let near = Half::of(4.0);
        let far = Half::of(14.0);
        // Left front is x = 0 for the team at y < 9, x = 9 for the other.
        assert_eq!(near.place(0.6, 1.0, 2.8), [0.6, 8.0, 2.8]);
        assert_eq!(far.place(0.6, 1.0, 2.8), [8.4, 10.0, 2.8]);
        assert!((near.off([3.0, 8.0, 0.0]) - 1.0).abs() < 1e-12);
        assert!((far.off([3.0, 10.0, 0.0]) - 1.0).abs() < 1e-12);
        assert!((far.across([8.4, 10.0, 0.0]) - 0.6).abs() < 1e-12);
    }

    #[test]
    fn the_ideal_flight_peaks_and_arrives_where_asked() {
        let from = [6.0, 8.4, 2.3];
        let to = [0.6, 8.0, 2.9];
        let (v, lasts) = flight(from, to, 4.4).expect("a flight");
        let (top, gone, when) = fly(from, v, to[2]).unwrap();
        assert!((top - 4.4).abs() < 0.02, "{top}");
        assert!((gone - 5.415).abs() < 0.03, "{gone}");
        assert!((when - lasts).abs() < 1e-9);
        // A high outside set takes about a second and a half.
        assert!((1.0..2.0).contains(&lasts), "{lasts}");
        // Steep, as a high set leaves the hands: skilled setters' front sets
        // leave at about 60°.
        let angle = v[2].atan2(v[0].hypot(v[1])).to_degrees();
        assert!((45.0..75.0).contains(&angle), "{angle}");
    }

    #[test]
    fn a_better_set_is_in_front_of_the_hitter_as_they_came_in() {
        let half = Half::of(14.0);
        let goal = target(Aim::Outside, half, [3.0, 13.4, 2.0], 2.43, 2.71);
        // Came in from by the sideline and had to drift 1 m in to reach it, tight.
        let came = Came { from: [8.27, 12.97, 0.0], takeoff: [7.32, 10.32, 0.0], hit: [7.18, 9.4, 2.58], peak: Some(5.19), usual: None };
        let fit = goal.fitted(half, &came);
        let (across, off) = (half.across(fit.at), half.off(fit.at));
        assert!((across - 1.22).abs() < 0.1 && (0.8..=1.05).contains(&off), "{across} {off}");
        assert!((fit.apex - 0.5 * (5.19 + goal.apex)).abs() < 1e-9);
        // Always a good set, however far off the real one was, and never past the antenna.
        for hit in [[12.0, 8.0, 2.4], [4.0, 14.0, 2.4]] {
            let fit = goal.fitted(half, &Came { hit, usual: Some([-1.0, 6.0]), ..came });
            assert!((0.15..=1.6).contains(&half.across(fit.at)) && (0.5..=1.8).contains(&half.off(fit.at)), "{:?}", fit.at);
        }
    }

    #[test]
    fn a_set_is_put_down_to_the_hitter_it_reached() {
        let half = Half::of(4.0);
        assert_eq!(classify(half, [0.9, 8.0, 2.9], Some(1.3)), Aim::Outside);
        assert_eq!(classify(half, [8.2, 8.2, 2.9], Some(1.1)), Aim::Opposite);
        assert_eq!(classify(half, [4.8, 8.3, 2.9], Some(0.45)), Aim::Middle);
        assert_eq!(classify(half, [4.5, 5.5, 2.8], Some(1.2)), Aim::Back);
        // Slow to the middle of the net: a high ball there, not a quick.
        assert_eq!(classify(half, [4.5, 8.0, 2.9], Some(1.3)), Aim::HighMiddle);
        assert_eq!(classify(half, [4.5, 8.0, 2.9], Some(0.8)), Aim::Middle);
        // The far team's left front is at x = 9.
        assert_eq!(classify(Half::of(14.0), [8.3, 10.0, 2.9], Some(1.3)), Aim::Outside);
    }
}
