//! A list longer than its page: it glides to its place with the PoP2 port's
//! critically damped spring, and has a bar the pointer can take hold of.
use crate::ui::{self, Canvas, Rect};
use std::time::Instant;

/// How quickly the spring settles, as in the PoP2 port: on its way, pushed
/// past an end, and on its way back from there.
const FREQUENCY: f32 = 24.0;
const PUSHED: f32 = 14.0;
const RETURNING: f32 = 10.0;
/// The farthest past an end, and the farthest one turn of the wheel aims.
const PAST: f32 = 40.0;
const AIM: f32 = 28.0;
/// How fast the wheel sends off a list already at its end.
const KICK: f32 = 110.0;
/// The bar is never shorter than this.
const SHORTEST: f32 = 16.0;
/// How far from the bar the pointer still takes hold of it.
const REACH: i32 = 4;

/// Every place is in the page's units from the top of the list.
#[derive(Clone, Debug, Default)]
pub struct Scroll {
    at: f32,
    target: f32,
    velocity: f32,
    /// The length of the whole list, and of the part that shows.
    length: i32,
    shown: i32,
    /// When it last moved, while it moves.
    moved: Option<Instant>,
    /// How far down the bar the pointer holds it.
    grip: Option<f32>,
    /// Whether it goes a little past its ends and bounces back, and how far
    /// past one it is being pushed.
    bounces: bool,
    edge: f32,
}

impl Scroll {
    /// A list that bounces at its ends, as Change keys in the PoP2 port.
    pub fn bouncing(length: i32, shown: i32) -> Self {
        Self {
            length,
            shown,
            bounces: true,
            ..Self::default()
        }
    }

    /// The farthest the list goes.
    fn most(&self) -> f32 {
        (self.length - self.shown).max(0) as f32
    }

    /// Tell it how long the list is and how much of it shows.
    pub fn measure(&mut self, length: i32, shown: i32) {
        (self.length, self.shown) = (length, shown);
        self.at = self.at.min(self.most());
        self.target = self.target.min(self.most());
    }

    /// How far down the list the page starts.
    pub fn offset(&self) -> i32 {
        self.at.round() as i32
    }

    /// Where it is going.
    pub fn target(&self) -> i32 {
        self.target.round() as i32
    }

    /// Whether it is on its way somewhere or follows the pointer.
    pub fn moving(&self) -> bool {
        self.target() != self.offset() || self.edge != 0.0 || self.held()
    }

    /// Glide this much farther down, or up.
    pub fn by(&mut self, distance: f32) {
        let wanted = self.target + distance;
        self.target = wanted.clamp(0.0, self.most());
        self.edge = 0.0;
        if self.bounces && wanted != self.target && self.most() > 0.0 {
            let way = distance.signum();
            if (self.at - self.target).abs() < 0.5 {
                self.velocity = way * KICK.max(way * self.velocity);
            }
            self.edge = way * distance.abs().min(AIM);
        }
    }

    /// Glide as little as brings `top..bottom` into the part that shows.
    pub fn reveal(&mut self, top: i32, bottom: i32) {
        let (top, bottom) = (top as f32, (bottom - self.shown) as f32);
        let target = if top < self.target {
            top
        } else {
            self.target.max(bottom)
        };
        let target = target.clamp(0.0, self.most());
        if target != self.target {
            self.edge = 0.0;
        }
        self.target = target;
    }

    /// Glide to one end.
    pub fn glide_to_end(&mut self, last: bool) {
        self.edge = 0.0;
        self.target = if last { self.most() } else { 0.0 };
    }

    /// Be where it was going, at once.
    pub fn settle(&mut self) {
        self.at = self.target;
        self.edge = 0.0;
        self.velocity = 0.0;
        self.moved = None;
    }

    /// Move straight by `distance`, as a save held at the list's edge asks.
    pub fn push(&mut self, distance: f32) {
        self.target = (self.at + distance).clamp(0.0, self.most());
        self.settle();
    }

    /// Glide on to `now`. True while it moves.
    pub fn animate(&mut self, now: Instant) -> bool {
        if self.held() {
            return false;
        }
        let distance = self.target - self.at;
        if self.edge == 0.0 && distance.abs() < 0.025 && self.velocity.abs() < 0.1 {
            let moving = self.moved.is_some();
            self.settle();
            return moving;
        }
        let distance = distance + self.edge;
        let frequency = if self.edge != 0.0 {
            PUSHED
        } else if (0.0..=self.most()).contains(&self.at) {
            FREQUENCY
        } else {
            RETURNING
        };
        // The first picture already moves.
        let seconds = self.moved.map_or(1.0 / 60.0, |before| {
            now.saturating_duration_since(before).as_secs_f32()
        });
        self.moved = Some(now);
        // Exact motion keeps its speed when the wheel turns back and
        // whatever the time between two pictures.
        let decay = (-frequency * seconds).exp();
        let change = (self.velocity - frequency * distance) * seconds;
        let at = self.target + self.edge + (change - distance) * decay;
        self.velocity = (self.velocity - frequency * change) * decay;
        // Most of the way there it turns back.
        if self.edge != 0.0 && (at - self.target) / self.edge >= 0.6 {
            self.edge = 0.0;
        }
        let past = if self.bounces { PAST } else { 0.0 };
        self.at = at.clamp(-past, self.most() + past);
        if self.at != at {
            self.velocity = 0.0;
        }
        true
    }

    /// The part of `track` the bar fills, if the list is longer than it shows.
    fn bar(&self, track: Rect) -> Option<(f32, f32)> {
        let most = self.most();
        if most == 0.0 {
            return None;
        }
        let height = (track.bottom - track.top + 1) as f32;
        let bar = (height * self.shown as f32 / self.length as f32).max(SHORTEST);
        let at = self.at.clamp(0.0, most);
        Some((track.top as f32 + (height - bar) * at / most, bar))
    }

    /// Whether the pointer is on the bar's track or near enough to take it.
    pub fn near(&self, track: Rect, x: i32, y: i32) -> bool {
        self.most() > 0.0
            && (track.left - REACH..=track.right + REACH).contains(&x)
            && (track.top..=track.bottom).contains(&y)
    }

    /// Whether `y` is on the bar itself, not above or below it.
    pub fn on_bar(&self, track: Rect, y: i32) -> bool {
        self.bar(track)
            .is_some_and(|(top, bar)| (top..=top + bar).contains(&(y as f32)))
    }

    /// Take hold of the bar, or bring its middle to the pointer first.
    pub fn grab(&mut self, track: Rect, y: i32) {
        let Some((top, bar)) = self.bar(track) else {
            return;
        };
        let down = y as f32 - top;
        self.grip = Some(if (0.0..=bar).contains(&down) {
            down
        } else {
            bar / 2.0
        });
        self.drag(track, y);
    }

    /// The pointer, holding the bar, is at `y`.
    pub fn drag(&mut self, track: Rect, y: i32) {
        let (Some(grip), Some((_, bar))) = (self.grip, self.bar(track)) else {
            return;
        };
        let room = ((track.bottom - track.top + 1) as f32 - bar).max(1.0);
        let down = (y - track.top) as f32 - grip;
        let wanted = down / room * self.most();
        self.target = wanted.clamp(0.0, self.most());
        self.settle();
        if self.bounces {
            // Past an end it follows the pointer less and less.
            let past = wanted - self.target;
            self.at += past * 0.4 / (1.0 + past.abs() / (2.5 * PAST));
        }
    }

    /// Whether the pointer holds the bar.
    pub fn held(&self) -> bool {
        self.grip.is_some()
    }

    pub fn let_go(&mut self) {
        self.grip = None;
    }

    /// Let go of the bar, and glide to the nearest of the rows.
    pub fn let_go_on(&mut self, row: i32) {
        if self.grip.take().is_some() {
            let row = row as f32;
            self.target = ((self.target / row).round() * row).clamp(0.0, self.most());
        }
    }

    pub fn render(&self, canvas: &mut Canvas<'_>, track: Rect) {
        let Some((top, bar)) = self.bar(track) else {
            return;
        };
        canvas.fill(track, ui::RULE);
        let top = top.round() as i32;
        let bottom = (top + bar.round() as i32 - 1).min(track.bottom);
        let colour = if self.held() {
            ui::ACCENT
        } else {
            ui::PANEL_EDGE
        };
        canvas.fill(Rect::new(track.left, top, track.right, bottom), colour);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const TRACK: Rect = Rect::new(100, 50, 102, 249);

    fn list() -> Scroll {
        let mut list = Scroll::default();
        list.measure(1000, 200);
        list
    }

    #[test]
    fn it_glides_to_its_place_at_any_frame_rate_and_rests() {
        let mut places = Vec::new();
        for rate in [30, 60, 144] {
            let mut list = list();
            let start = Instant::now();
            list.by(84.0);
            assert!(
                list.animate(start) && list.offset() > 0,
                "it answers at once"
            );
            let mut last = list.offset();
            for frame in 1..=rate / 10 {
                list.animate(start + Duration::from_secs(frame) / rate as u32);
                assert!((last..=84).contains(&list.offset()), "it never turns back");
                last = list.offset();
            }
            places.push(last);
            assert!(list.animate(start + Duration::from_secs(2)));
            assert_eq!((list.offset(), list.velocity.abs() < 0.1), (84, true));
            // One last picture where it rests, and no more.
            list.animate(start + Duration::from_secs(3));
            assert!(!list.animate(start + Duration::from_secs(4)));
        }
        assert!(
            places.iter().all(|p| p.abs_diff(places[0]) <= 1),
            "{places:?}"
        );
    }

    #[test]
    fn it_stays_within_the_list_and_brings_a_row_into_sight() {
        let mut list = list();
        list.by(-50.0);
        assert_eq!(list.target(), 0);
        list.by(5000.0);
        assert_eq!(list.target(), 800);
        list.reveal(300, 340);
        assert_eq!(list.target(), 300);
        list.reveal(480, 520);
        assert_eq!(list.target(), 320);
        // A row already in sight moves nothing.
        list.reveal(400, 440);
        assert_eq!(list.target(), 320);
        // A list that grew shorter keeps its end at the foot.
        list.settle();
        list.measure(300, 200);
        assert_eq!((list.offset(), list.target()), (100, 100));
        list.measure(150, 200);
        assert_eq!((list.offset(), list.target()), (0, 0));
        assert!(!list.near(TRACK, 101, 100), "nothing to scroll");
    }

    #[test]
    fn the_bar_follows_the_pointer_that_holds_it() {
        let mut list = list();
        assert!(list.near(TRACK, 106, 60) && !list.near(TRACK, 107, 60));
        // The bar is a fifth of the track; held ten down, it moves with the
        // pointer, to the end of the list at the end of the track.
        list.grab(TRACK, 60);
        assert!(list.held());
        assert_eq!(list.offset(), 0);
        list.drag(TRACK, 140);
        assert_eq!(list.offset(), 400);
        list.drag(TRACK, 900);
        assert_eq!(list.offset(), 800);
        list.let_go();
        list.drag(TRACK, 60);
        assert_eq!(list.offset(), 800);
        // A press beside the bar brings its middle there.
        list.grab(TRACK, 150);
        assert_eq!(list.offset(), 400);
    }

    #[test]
    fn one_that_bounces_goes_past_its_ends_and_comes_back() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for down in [false, true] {
            let mut list = Scroll::bouncing(1000, 200);
            let (end, way) = if down { (800, 1) } else { (0, -1) };
            list.by((end * 2) as f32);
            list.settle();
            assert!(!list.moving());
            list.by((way * 24) as f32);
            assert!(list.moving() && list.target() == end);
            let mut far = 0;
            for frame in 0..120 {
                list.animate(at(frame * 16));
                let past = (list.offset() - end) * way;
                assert!((0..=PAST as i32).contains(&past), "{past}");
                far = far.max(past);
            }
            assert!((10..=28).contains(&far), "{far}");
            assert!(list.offset() == end && !list.moving());
            assert!(!list.animate(at(5000)));
        }
        // One with nothing to scroll stays put, as do the others.
        let mut short = Scroll::bouncing(100, 200);
        short.by(50.0);
        assert!(!short.moving());
        let mut other = list();
        other.by(-50.0);
        assert!(!other.moving() && !other.animate(start));
    }

    #[test]
    fn a_held_bar_pulls_past_the_end_and_settles_on_a_row() {
        let mut list = Scroll::bouncing(1000, 200);
        list.grab(TRACK, 60);
        list.drag(TRACK, 10);
        assert!((-40..0).contains(&list.offset()), "{}", list.offset());
        assert!(!list.animate(Instant::now()), "the pointer holds it");
        list.drag(TRACK, 71);
        assert_eq!(list.offset(), 55);
        list.let_go_on(24);
        assert_eq!((list.target(), list.held()), (48, false));
        assert!(list.animate(Instant::now()));
    }
}
