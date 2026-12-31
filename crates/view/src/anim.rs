//! Elements that change with time: from one value to another in a while, or
//! towards a place as if a spring pulled.

use crate::element::{AnyElement, ElementId, IntoElement, later};
use crate::window::Window;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Animation {
    duration: Duration,
    repeats: bool,
    together: bool,
    decorates: bool,
    easing: Rc<dyn Fn(f32) -> f32>,
}

impl Animation {
    pub fn new(duration: Duration) -> Self {
        Self { duration, repeats: false, together: false, decorates: false, easing: Rc::new(linear) }
    }
    /// It starts again when it ends.
    pub fn repeat(mut self) -> Self {
        self.repeats = true;
        self
    }
    /// The same, all of them at the same point.
    pub fn repeat_synced(mut self) -> Self {
        (self.repeats, self.together) = (true, true);
        self
    }
    /// It says nothing, so while another window is in use it stays where it is:
    /// something that never stops costs the same as a program that works.
    pub fn while_active(mut self) -> Self {
        self.decorates = true;
        self
    }
    pub fn with_easing(mut self, f: impl Fn(f32) -> f32 + 'static) -> Self {
        self.easing = Rc::new(f);
        self
    }
}

pub fn linear(v: f32) -> f32 {
    v
}
/// Slow at both ends.
pub fn ease_in_out(v: f32) -> f32 {
    if v < 0.5 { 2.0 * v * v } else { 1.0 - 2.0 * (1.0 - v) * (1.0 - v) }
}
/// It leaves at once and slows down all the way.
pub fn ease_out_quint() -> impl Fn(f32) -> f32 {
    |v| 1.0 - (1.0 - v).powi(5)
}

/// What a spring is like.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpringConfig {
    stiffness: f32,
    damping: f32,
    mass: f32,
}

impl SpringConfig {
    pub const fn new(stiffness: f32, damping: f32, mass: f32) -> Self {
        Self { stiffness, damping, mass }
    }

    /// How far from its place something is, and how fast it goes, after so many
    /// seconds.
    fn after(&self, [far, speed]: [f64; 2], t: f64) -> [f64; 2] {
        let half = f64::from(self.damping / self.mass) / 2.0;
        let pull = f64::from(self.stiffness / self.mass);
        if half * t > 60.0 {
            return [0.0; 2];
        }
        // Whether it goes past its place (less than zero) or never does.
        let kind = half * half - pull;
        let (c, s) = if kind.abs() < 1e-6 * pull {
            (1.0, t)
        } else if kind < 0.0 {
            let w = (-kind).sqrt();
            ((w * t).cos(), (w * t).sin() / w)
        } else {
            // By hand: the library's cosh and sinh tie a program to a new
            // glibc (axiokyn_base's maths).
            let w = kind.sqrt();
            let (more, less) = ((w * t).exp(), (-w * t).exp());
            ((more + less) / 2.0, (more - less) / (2.0 * w))
        };
        let decay = (-half * t).exp();
        let start = speed + half * far;
        let next = decay * (far * c + start * s);
        [next, decay * (far * kind * s + start * c) - half * next]
    }

    fn rests(&self, [far, speed]: [f64; 2], epsilon: f64) -> bool {
        far.abs() <= epsilon && speed.abs() <= epsilon * f64::from(self.stiffness / self.mass).sqrt()
    }
}

/// A value that goes where it is told, and if it is told another place on the
/// way it goes on from there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpringAnimation<T = f32> {
    config: SpringConfig,
    to: T,
    from: Option<T>,
    epsilon: f32,
}

impl SpringAnimation<f32> {
    pub fn new(config: SpringConfig) -> Self {
        Self { config, to: 0.0, from: None, epsilon: 0.001 }
    }
    pub fn to(mut self, to: f32) -> Self {
        self.to = to;
        self
    }
    /// Where it is the first time; if not said, it is there already.
    pub fn from(mut self, from: f32) -> Self {
        self.from = Some(from);
        self
    }
    /// It stops when it is this close.
    pub fn with_epsilon(mut self, e: f32) -> Self {
        self.epsilon = e;
        self
    }
}

pub struct AnimationElement<E> {
    element: E,
    id: ElementId,
    steps: Vec<Animation>,
    change: Box<dyn FnOnce(E, usize, f32) -> E>,
}

pub struct SpringAnimationElement<E> {
    element: E,
    id: ElementId,
    spring: SpringAnimation<f32>,
    change: Box<dyn FnOnce(E, f32) -> E>,
}

pub trait AnimationExt: IntoElement + 'static {
    /// `change` gets how much of it is done, from 0 to 1.
    fn with_animation(
        self,
        id: impl Into<ElementId>,
        a: Animation,
        change: impl FnOnce(Self, f32) -> Self + 'static,
    ) -> AnimationElement<Self> {
        self.with_animations(id, vec![a], |e, _, v| change(e, v))
    }
    /// One after another; `change` gets which one.
    fn with_animations(
        self,
        id: impl Into<ElementId>,
        steps: Vec<Animation>,
        change: impl FnOnce(Self, usize, f32) -> Self + 'static,
    ) -> AnimationElement<Self> {
        AnimationElement { element: self, id: id.into(), steps, change: Box::new(change) }
    }
    fn with_spring(
        self,
        id: impl Into<ElementId>,
        spring: SpringAnimation<f32>,
        change: impl FnOnce(Self, f32) -> Self + 'static,
    ) -> SpringAnimationElement<Self> {
        SpringAnimationElement { element: self, id: id.into(), spring, change: Box::new(change) }
    }
}
impl<E: IntoElement + 'static> AnimationExt for E {}

struct Playing {
    since: Instant,
    step: usize,
    /// How much of a turn it had done when it was stopped.
    held: Option<f32>,
}

/// The step it is at and how much of it is done, and whether it goes on.
fn play(steps: &[Animation], p: &mut Playing, now: Instant, start: Instant, active: bool) -> (f32, bool) {
    loop {
        let Some(a) = steps.get(p.step) else { return (1.0, false) };
        if a.repeats
            && let Some(held) = p.held
        {
            if !active {
                return ((a.easing)(held), false);
            }
            p.since = now.checked_sub(a.duration.mul_f32(held)).unwrap_or(now);
            p.held = None;
        }
        let since = if a.together { start } else { p.since };
        let done = now.saturating_duration_since(since).as_secs_f64() / a.duration.as_secs_f64().max(1e-6);
        if a.repeats {
            let done = done.fract() as f32;
            let goes_on = active || !a.decorates;
            p.held = (!goes_on).then_some(done);
            return ((a.easing)(done), goes_on);
        }
        if done < 1.0 {
            return ((a.easing)(done as f32), true);
        }
        if p.step + 1 == steps.len() {
            return ((a.easing)(1.0), false);
        }
        p.since += a.duration;
        p.step += 1;
    }
}

struct Pulled {
    at: f64,
    speed: f64,
    when: Instant,
}

impl<E: IntoElement + 'static> IntoElement for AnimationElement<E> {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        later(move |w: &mut Window, cx| {
            let Self { element, id, steps, change } = self;
            let (step, value) = if cx.reduce_motion {
                let last = steps.len().saturating_sub(1);
                let end = steps.last().map_or(1.0, |a| (a.easing)(if a.repeats { 0.0 } else { 1.0 }));
                (last, end)
            } else {
                let now = gui::timer::now();
                let mut p = w.recall::<Playing>(&id).unwrap_or(Playing { since: now, step: 0, held: None });
                let (value, goes_on) = play(&steps, &mut p, now, w.start, w.active);
                let step = p.step;
                w.remember(&id, p);
                if goes_on {
                    w.request_animation_frame();
                }
                (step, value)
            };
            change(element, step, value).into_any_element()
        })
    }
}

impl<E: IntoElement + 'static> IntoElement for SpringAnimationElement<E> {
    type Element = AnyElement;
    fn into_element(self) -> AnyElement {
        later(move |w: &mut Window, cx| {
            let Self { element, id, spring: s, change } = self;
            let (now, to) = (gui::timer::now(), f64::from(s.to));
            let first = f64::from(s.from.unwrap_or(s.to));
            let mut p = w.recall::<Pulled>(&id).unwrap_or(Pulled { at: first, speed: 0.0, when: now });
            let time = now.saturating_duration_since(p.when).as_secs_f64();
            let [far, speed] = s.config.after([p.at - to, p.speed], time);
            let rests = cx.reduce_motion || s.config.rests([far, speed], f64::from(s.epsilon));
            p = match rests {
                true => Pulled { at: to, speed: 0.0, when: now },
                false => Pulled { at: to + far, speed, when: now },
            };
            let value = p.at as f32;
            w.remember(&id, p);
            if !rests {
                w.request_animation_frame();
            }
            change(element, value).into_any_element()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_is_the_same_in_one_step_or_in_many() {
        for config in [
            SpringConfig::new(620.0, 44.0, 1.0),
            SpringConfig::new(420.0, 20.0, 1.0),
            SpringConfig::new(100.0, 20.0, 1.0),
            SpringConfig::new(100.0, 60.0, 1.0),
        ] {
            let whole = config.after([1.0, -3.0], 0.2);
            let many = (0..20).fold([1.0, -3.0], |s, _| config.after(s, 0.01));
            for i in 0..2 {
                assert!((whole[i] - many[i]).abs() < 1e-9, "{config:?} {whole:?} {many:?}");
            }
            assert!(config.rests(config.after([1.0, 0.0], 5.0), 1e-3), "{config:?}");
            // Its own law: what it speeds up is what pulls and what slows it.
            let (dt, [x, v]) = (1e-6, config.after([1.0, 0.0], 0.1));
            let [_, next] = config.after([x, v], dt);
            let force = f64::from(-config.stiffness) * x - f64::from(config.damping) * v;
            assert!(((next - v) / dt - force).abs() < 0.01 * force.abs().max(1.0), "{config:?}");
        }
    }

    #[test]
    fn one_after_another() {
        let start = gui::timer::now();
        let ms = Duration::from_millis;
        let steps = [Animation::new(ms(100)), Animation::new(ms(200)).with_easing(ease_in_out)];
        let mut p = Playing { since: start, step: 0, held: None };
        let mut at = |t| {
            let (v, goes) = play(&steps, &mut p, start + ms(t), start, false);
            (p.step, (v * 1000.0).round() / 1000.0, goes)
        };
        assert_eq!(at(50), (0, 0.5, true));
        assert_eq!(at(150), (1, 0.125, true));
        assert_eq!(at(200), (1, 0.5, true));
        assert_eq!(at(400), (1, 1.0, false));
        let turns = [Animation::new(ms(100)).repeat_synced()];
        let mut p = Playing { since: start + ms(70), step: 0, held: None };
        assert_eq!(play(&turns, &mut p, start + ms(725), start, false), (0.25, true));
        // One that decorates waits where it is for the window to be used.
        let turns = [Animation::new(ms(100)).repeat().while_active()];
        let mut p = Playing { since: start, step: 0, held: None };
        let mut at = |t, active| play(&turns, &mut p, start + ms(t), start, active);
        assert_eq!(at(125, true), (0.25, true));
        assert_eq!(at(150, false), (0.5, false));
        assert_eq!(at(980, false), (0.5, false));
        assert_eq!(at(1000, true), (0.5, true));
        assert_eq!(at(1025, true), (0.75, true));
    }
}
