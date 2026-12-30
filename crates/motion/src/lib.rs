//! Springs that can be interrupted at any moment without a jump, and the motion
//! tokens the shell is built from. No OS code.

use std::time::{Duration, Instant};

/// A mass-1 spring. `omega` is the undamped angular frequency in rad/s, `zeta` the damping ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(omega: f32, zeta: f32) -> Self {
        Self { omega, zeta }
    }

    /// What Windows calls the period of a spring animation. Despite the name it is not the time of
    /// one oscillation but the inverse of the angular frequency (measured, not documented).
    pub fn period(&self) -> Duration {
        Duration::from_secs_f32(1.0 / self.omega)
    }

    /// Position and velocity `t` seconds after starting at `x0` with velocity `v0`.
    pub fn sample(&self, x0: f32, v0: f32, target: f32, t: f32) -> (f32, f32) {
        let (w, z, d) = (self.omega, self.zeta, x0 - target);
        if t <= 0.0 {
            return (x0, v0);
        }
        if (z - 1.0).abs() < 1e-3 {
            let c = v0 + w * d;
            let e = (-w * t).exp();
            return (target + (d + c * t) * e, (c - w * (d + c * t)) * e);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * t).exp();
            let b = (v0 + z * w * d) / wd;
            let (s, c) = (wd * t).sin_cos();
            let x = e * (d * c + b * s);
            let v = -z * w * x + e * wd * (b * c - d * s);
            return (target + x, v);
        }
        let q = w * (z * z - 1.0).sqrt();
        let (r1, r2) = (-z * w + q, -z * w - q);
        let c2 = (v0 - r1 * d) / (r2 - r1);
        let c1 = d - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }

    /// Time until the envelope is within `eps` of the travelled distance.
    pub fn settle(&self, eps: f32) -> f32 {
        let decay = if self.zeta <= 1.0 { self.zeta * self.omega } else { self.omega * (self.zeta - (self.zeta * self.zeta - 1.0).sqrt()) };
        -eps.ln() / decay
    }

    pub fn overshoot(&self) -> f32 {
        if self.zeta >= 1.0 {
            0.0
        } else {
            (-self.zeta * std::f32::consts::PI / (1.0 - self.zeta * self.zeta).sqrt()).exp()
        }
    }
}

/// A value on a spring. Mirrors what the compositor runs, so a new target can start
/// from the exact position and velocity on screen.
#[derive(Clone, Copy, Debug)]
pub struct Animated {
    pub spring: Spring,
    from: f32,
    velocity: f32,
    target: f32,
    start: Instant,
    instant: bool,
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self { spring: Spring::new(15.0, 1.0), from: value, velocity: 0.0, target: value, start: Instant::now(), instant: true }
    }
    pub fn target(&self) -> f32 {
        self.target
    }
    pub fn at(&self, now: Instant) -> (f32, f32) {
        if self.instant {
            return (self.target, 0.0);
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        if t > self.spring.settle(0.0005) {
            return (self.target, 0.0);
        }
        self.spring.sample(self.from, self.velocity, self.target, t)
    }
    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }
    /// Set out only after a while. Right after `go`.
    pub fn wait(&mut self, time: Duration) {
        self.start += time;
    }
    /// How long until it is within `eps` of its target and stays there.
    pub fn left(&self, now: Instant, eps: f32) -> Duration {
        if self.settled(now) {
            return Duration::ZERO;
        }
        let ahead = self.start.saturating_duration_since(now);
        let gone = now.saturating_duration_since(self.start).as_secs_f32();
        const STEP: f32 = 0.004;
        let steps = ((self.spring.settle(0.0005) - gone) / STEP).max(0.0) as u32;
        let far = |i: &u32| (self.spring.sample(self.from, self.velocity, self.target, gone + *i as f32 * STEP).0 - self.target).abs() > eps;
        (0..=steps).rev().find(far).map_or(Duration::ZERO, |i| ahead + Duration::from_secs_f32((i + 1) as f32 * STEP))
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.instant || now.saturating_duration_since(self.start).as_secs_f32() > self.spring.settle(0.0005)
    }
    pub fn set(&mut self, value: f32) {
        *self = Self { target: value, from: value, velocity: 0.0, instant: true, ..*self };
    }
    /// Head for `target`, keeping position and velocity. Returns the starting velocity.
    pub fn go(&mut self, now: Instant, target: f32, spring: Option<Spring>) -> f32 {
        let Some(spring) = spring else {
            self.set(target);
            return 0.0;
        };
        let (x, v) = self.at(now);
        *self = Self { spring, from: x, velocity: v, target, start: now, instant: (x - target).abs() < 1e-4 && v.abs() < 1e-3 };
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Springy,
    Calm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Speed {
    Relaxed,
    #[default]
    Normal,
    Snappy,
}

/// How a drop comes out of something, or goes back into it: see `Motion::drip`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drip {
    /// The way out: the edge towards what it comes from.
    pub fall: (Duration, Spring),
    /// To both sides.
    pub spread: (Duration, Spring),
    /// Away from where it comes from.
    pub swell: (Duration, Spring),
    /// When what is on it comes, or when all of it is gone, and how long that takes.
    pub show: (Duration, Duration),
}

impl Drip {
    /// For what comes out at the far end of another drop: it goes along with that end.
    pub fn riding(self) -> Drip {
        Drip { fall: self.swell, ..self }
    }
}

/// Every duration and spring in the shell comes from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Motion {
    pub style: Style,
    pub speed: Speed,
    /// Windows' "Animation effects" is off: everything arrives at once.
    pub reduced: bool,
}

impl Motion {
    fn k(&self) -> f32 {
        match self.speed {
            Speed::Relaxed => 0.72,
            Speed::Normal => 1.0,
            Speed::Snappy => 1.4,
        }
    }
    fn spring(&self, omega: f32, zeta: f32) -> Option<Spring> {
        if self.reduced {
            return None;
        }
        let zeta = if self.style == Style::Calm { 1.0 } else { zeta };
        Some(Spring::new(omega * self.k(), zeta))
    }
    fn time(&self, ms: f32) -> Duration {
        if self.reduced {
            Duration::ZERO
        } else {
            Duration::from_secs_f32(ms / 1000.0 / self.k())
        }
    }
    /// From one desktop to the next, across the whole screen.
    /// It sets out gently and takes its time to arrive.
    pub fn travel(&self) -> Option<Spring> {
        self.spring(10.0, 1.0)
    }
    /// The pill growing into a panel, an island opening.
    pub fn panel(&self) -> Option<Spring> {
        self.spring(15.0, 0.78)
    }
    /// Shrinking back never overshoots: a bounce on the way out reads as a glitch.
    pub fn retreat(&self) -> Option<Spring> {
        self.spring(19.0, 1.0)
    }
    /// Selection rings, dragged things finding their place, icon magnification.
    pub fn follow(&self) -> Option<Spring> {
        self.spring(22.0, 0.82)
    }
    /// A line of a song on its way to the next: slow enough for the eye to go along, and it never swings.
    pub fn verse(&self) -> Option<Spring> {
        self.spring(9.0, 1.0)
    }
    /// The knob of a switch: the edge that goes ahead, and the one behind it, which lets go a little later. So the knob
    /// gets longer on its way and is round again when it arrives.
    pub fn knob(&self) -> Option<(Spring, Spring)> {
        Some((self.spring(27.0, 0.64)?, self.spring(18.0, 0.88)?))
    }
    /// A drop comes out: it hangs on for a moment, and spreads once it is free. It must not be wider than what it comes out
    /// of before that.
    pub fn drip(&self) -> Option<Drip> {
        Some(Drip {
            fall: (Duration::ZERO, self.spring(13.0, 0.58)?),
            spread: (self.time(105.0), self.spring(16.5, 0.74)?),
            swell: (Duration::ZERO, self.spring(17.0, 0.86)?),
            show: (self.time(130.0), self.time(130.0)),
        })
    }
    /// A whole panel does it too. It opens up to all sides together and only when the drop is on its way, or it would shoot up
    /// as a column first.
    pub fn pour(&self) -> Option<Drip> {
        let after = self.time(65.0);
        Some(Drip { fall: (Duration::ZERO, self.spring(16.0, 0.64)?), spread: (after, self.spring(16.5, 0.84)?), swell: (after, self.spring(16.5, 0.84)?), show: (self.time(120.0), self.time(130.0)) })
    }
    /// And goes back: first it draws itself together.
    pub fn drain(&self) -> Option<Drip> {
        Some(Drip {
            fall: (self.time(55.0), self.spring(23.0, 1.0)?),
            spread: (Duration::ZERO, self.spring(27.0, 1.0)?),
            swell: (Duration::ZERO, self.spring(27.0, 1.0)?),
            show: (Duration::ZERO, self.time(70.0)),
        })
    }
    pub fn content_in(&self) -> Duration {
        self.time(150.0)
    }
    pub fn content_out(&self) -> Duration {
        self.time(80.0)
    }
    pub fn popover(&self) -> Duration {
        self.time(140.0)
    }
    /// Coming over the edge of the screen. `near` is 1 at the pointer and falls to 0 far from it:
    /// what is close swings the most, so the bar looks fullest where the pointer is.
    pub fn emerge(&self, near: f32) -> Option<Spring> {
        self.spring(23.0 + 4.0 * near, 0.78 - 0.24 * near)
    }
    /// Going back over it.
    pub fn sink(&self) -> Option<Spring> {
        self.spring(24.0, 1.0)
    }
    /// When the wave that starts at the pointer gets `far` away from it.
    pub fn wave(&self, far: f32) -> Duration {
        self.time((far / 8.0).clamp(0.0, 120.0))
    }
    /// Something small that was let go, or has just appeared.
    pub fn bounce(&self) -> Option<Spring> {
        self.spring(25.0, 0.42)
    }
    /// What hangs on the pointer swings back.
    pub fn swing(&self) -> Option<Spring> {
        self.spring(13.0, 0.5)
    }
    /// One hop of an icon, from the ground to the ground.
    pub fn hop(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(520.0)
        }
    }
    /// A ring that fills up, slow enough to be seen.
    pub fn fill(&self) -> Duration {
        self.time(900.0)
    }
    /// One picture turning into another behind everything else.
    pub fn scenery(&self) -> Duration {
        self.time(700.0)
    }
    /// Two cards changing places, one going behind the other; for those who like it calm they do not leave the pile.
    pub fn shuffle(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(560.0)
        }
    }
    /// May something behind the words move for as long as music plays?
    pub fn drifts(&self) -> bool {
        !self.reduced && self.style != Style::Calm
    }
    /// Light spreading from a click.
    pub fn bloom(&self) -> Duration {
        self.time(420.0)
    }
    /// A picture on its way across the screen; not at all for those who like it calm.
    pub fn flight(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(560.0)
        }
    }
    /// Hover and press feedback drawn by the app itself.
    pub fn feedback(&self) -> Option<Spring> {
        self.spring(32.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_and_overshoots_as_configured() {
        let s = Spring::new(15.0, 0.7);
        let peak = (0..2000).map(|i| s.sample(0.0, 0.0, 1.0, i as f32 / 1000.0).0).fold(0.0, f32::max);
        assert!((peak - 1.0 - s.overshoot()).abs() < 1e-3);
        assert!((s.sample(0.0, 0.0, 1.0, 3.0).0 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn it_is_there_when_it_says_so() {
        let t0 = Instant::now();
        for z in [0.5, 0.78, 1.0, 1.6] {
            let mut a = Animated::new(0.0);
            assert_eq!(a.left(t0, 1.0), Duration::ZERO);
            a.go(t0, 300.0, Some(Spring::new(21.0, z)));
            let there = a.left(t0, 1.0);
            assert!((a.value(t0 + there - Duration::from_millis(4)) - 300.0).abs() > 1.0, "{z}: not sooner");
            for ms in (0..1000).step_by(5) {
                assert!((a.value(t0 + there + Duration::from_millis(ms)) - 300.0).abs() <= 1.0, "{z}: and it stays");
            }
            let later = a.left(t0 + there / 2, 1.0);
            assert!(later.abs_diff(there / 2) <= Duration::from_millis(5), "{z}: {later:?} of {there:?}");
        }
    }
    #[test]
    fn velocity_is_the_derivative() {
        for z in [0.5, 0.8, 1.0, 1.6] {
            let s = Spring::new(12.0, z);
            let h = 1e-3;
            for t in [0.05f32, 0.2, 0.5] {
                let d = (s.sample(3.0, -4.0, 8.0, t + h).0 - s.sample(3.0, -4.0, 8.0, t - h).0) / (2.0 * h);
                assert!((d - s.sample(3.0, -4.0, 8.0, t).1).abs() < 0.05, "zeta {z} t {t}");
            }
        }
    }

    #[test]
    fn interrupting_does_not_jump() {
        let t0 = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(t0, 100.0, Some(Spring::new(15.0, 0.75)));
        let mid = t0 + Duration::from_millis(90);
        let (x, v) = a.at(mid);
        a.go(mid, 20.0, Some(Spring::new(19.0, 1.0)));
        let (x2, v2) = a.at(mid);
        assert!((x - x2).abs() < 1e-3 && (v - v2).abs() < 1e-2 && v > 0.0);
    }

    #[test]
    fn reduced_motion_is_instant() {
        let m = Motion { reduced: true, ..Default::default() };
        assert!(m.panel().is_none() && m.content_in().is_zero());
        let mut a = Animated::new(0.0);
        a.go(Instant::now(), 5.0, m.panel());
        assert_eq!(a.value(Instant::now()), 5.0);
    }

    #[test]
    fn the_wave_starts_at_the_pointer() {
        let m = Motion::default();
        assert!(m.wave(0.0).is_zero() && m.wave(-5.0).is_zero());
        assert!(m.wave(100.0) < m.wave(300.0) && m.wave(1e6) <= Duration::from_millis(121));
        assert!(m.emerge(1.0).unwrap().overshoot() > m.emerge(0.0).unwrap().overshoot());
    }

    #[test]
    fn a_knob_gets_longer_on_its_way_and_stays_in_its_track() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            for style in [Style::Springy, Style::Calm] {
                let (ahead, behind) = Motion { style, speed, reduced: false }.knob().unwrap();
                let at = |s: Spring, ms: i32| s.sample(0.0, 0.0, 18.0, ms as f32 / 1000.0).0;
                let longer = (0..800).map(|t| at(ahead, t) - at(behind, t)).fold(0.0, f32::max);
                assert!((2.5..9.0).contains(&longer), "{longer}");
                // There are three and a half units between the knob and the end of the track.
                assert!((0..800).all(|t| at(ahead, t) < 18.0 + 3.0 && at(behind, t) < 18.0 + 0.5));
                assert!((at(behind, 700) - 18.0).abs() < 0.2);
            }
        }
        assert!(Motion { reduced: true, ..Default::default() }.knob().is_none());
    }

    #[test]
    fn what_waits_is_not_there_sooner() {
        let t0 = Instant::now();
        let (mut a, mut b) = (Animated::new(0.0), Animated::new(0.0));
        let late = Duration::from_millis(120);
        for x in [&mut a, &mut b] {
            x.go(t0, 100.0, Some(Spring::new(16.0, 0.7)));
        }
        b.wait(late);
        assert_eq!(b.at(t0 + late / 2), (0.0, 0.0));
        assert!((b.value(t0 + late * 2) - a.value(t0 + late)).abs() < 0.1);
        assert!((b.left(t0, 1.0) - late).abs_diff(a.left(t0, 1.0)) < Duration::from_millis(5));
        assert!(!b.settled(t0 + late / 2));
        // Turned around before it has set out, it just stays.
        b.go(t0 + late / 2, 0.0, Some(Spring::new(16.0, 0.7)));
        assert_eq!(b.value(t0 + late), 0.0);
    }

    #[test]
    fn a_drop_is_free_before_it_is_wider_than_what_it_comes_from() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            for style in [Style::Springy, Style::Calm] {
                let m = Motion { style, speed, reduced: false };
                let at = |(after, s): (Duration, Spring), from: f32, to: f32, ms: i32| s.sample(from, 0.0, to, ms as f32 / 1000.0 - after.as_secs_f32()).0;
                // In the pill at first: 29 units below its upper edge, and 14 above it in the end.
                let (out, back) = (m.drip().unwrap(), m.drain().unwrap());
                for (how, edge, wide) in [(out, (29.0, -14.0), (115.0, 640.0)), (back, (-14.0, 40.0), (640.0, 115.0))] {
                    for t in 0..1200 {
                        let inside = at(how.fall, edge.0, edge.1, t) > 0.5;
                        assert!(!inside || at(how.spread, wide.0, wide.1, t) < 382.0, "{speed:?} {style:?} {t}");
                    }
                    assert!((at(how.fall, edge.0, edge.1, 1200) - edge.1).abs() < 0.5);
                }
                // A panel is not wider either, and opens up only when the bead has set out.
                let pour = m.pour().unwrap();
                for t in 0..1200 {
                    let gap = at(pour.fall, 29.0, -14.0, t);
                    assert!(gap <= 0.5 || at(pour.spread, 68.0, 456.0, t) < 250.0, "{speed:?} {style:?} {t}");
                    // What rides on it leaves its far end only at the end of the way.
                    let (far, near) = (at(pour.riding().fall, 0.0, 650.0 + 14.0, t), at(pour.swell, 26.0, 650.0, t));
                    assert!(far - near < 14.5 && (far - near < 9.0 || at(pour.swell, 0.0, 1.0, t) > 0.8), "{speed:?} {style:?} {t}");
                }
                // It swings, but never back into the pill.
                assert!((400..1500).all(|t| at(out.fall, 29.0, -14.0, t) < -4.0 || speed == Speed::Relaxed && t < 600));
            }
        }
        assert!(Motion { reduced: true, ..Default::default() }.drip().is_none());
    }

    #[test]
    fn calm_never_overshoots() {
        let m = Motion { style: Style::Calm, ..Default::default() };
        assert_eq!(m.panel().unwrap().overshoot(), 0.0);
        assert_eq!(m.emerge(1.0).unwrap().overshoot(), 0.0);
        assert!(m.hop().is_zero());
    }
}
