//! Slide math, free of any window calls.
use crate::glass::Rect;

const IN_MS: f64 = 250.0;
const OUT_MS: f64 = 180.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Left,
    Center,
    Right,
    /// Centered at the top edge.
    Top,
}

pub fn shown(side: Side, size: (i32, i32), area: Rect, gap: i32) -> (i32, i32) {
    let x = match side {
        Side::Left => area.x + gap,
        Side::Center | Side::Top => area.x + (area.w - size.0) / 2,
        Side::Right => area.x + area.w - size.0 - gap,
    };
    let y = if side == Side::Top { area.y + gap } else { area.y + area.h - size.1 - gap };
    (x, y)
}

pub fn hidden(side: Side, size: (i32, i32), area: Rect, gap: i32) -> (i32, i32) {
    let (x, y) = shown(side, size, area, gap);
    match side {
        Side::Left => (area.x - size.0, y),
        Side::Center => (x, area.y + area.h),
        Side::Right => (area.x + area.w, y),
        Side::Top => (x, area.y - size.1),
    }
}

/// 0 is hidden, 1 is shown. Time moves it evenly; `position` adds the easing.
pub struct Slide {
    pub progress: f64,
}

impl Slide {
    pub fn step(&mut self, want_shown: bool, dt_ms: f64, animate: bool) {
        let change = match (animate, want_shown) {
            (false, true) => 1.0,
            (false, false) => -1.0,
            (true, true) => dt_ms / IN_MS,
            (true, false) => -dt_ms / OUT_MS,
        };
        self.progress = (self.progress + change).clamp(0.0, 1.0);
        // Sums of small steps land a hair short of the ends.
        if self.progress < 1e-9 {
            self.progress = 0.0;
        } else if self.progress > 1.0 - 1e-9 {
            self.progress = 1.0;
        }
    }

    pub fn position(&self, shown: (i32, i32), hidden: (i32, i32)) -> (i32, i32) {
        let p = self.progress;
        let eased = p * p * (3.0 - 2.0 * p);
        let mix = |from: i32, to: i32| from + ((to - from) as f64 * eased).round() as i32;
        (mix(hidden.0, shown.0), mix(hidden.1, shown.1))
    }
}

/// Farther than any pill reaches past an edge.
const OFF: i32 = 10_000;

/// `area`, stretched outward on every side unless another monitor is there.
pub fn open_sides(area: Rect, screen: Rect, monitors: &[Rect]) -> Rect {
    let (right, bottom) = (screen.x + screen.w, screen.y + screen.h);
    let beside = |m: &Rect| m.y < bottom && m.y + m.h > screen.y;
    let left_free = !monitors.iter().any(|m| beside(m) && m.x < screen.x);
    let right_free = !monitors.iter().any(|m| beside(m) && m.x + m.w > right);
    let below_free =
        !monitors.iter().any(|m| m.x < right && m.x + m.w > screen.x && m.y + m.h > bottom);
    let above_free =
        !monitors.iter().any(|m| m.x < right && m.x + m.w > screen.x && m.y < screen.y);
    let grow = |free: bool| if free { OFF } else { 0 };
    Rect {
        x: area.x - grow(left_free),
        y: area.y - grow(above_free),
        w: area.w + grow(left_free) + grow(right_free),
        h: area.h + grow(above_free) + grow(below_free),
    }
}

/// How far above the bottom edge the mouse counts as near: a thin line while the pills
/// are hidden, their whole height while any part of them is out.
pub fn trigger_zone(want_shown: bool, progress: f64) -> f64 {
    if want_shown || progress > 0.0 { 90.0 } else { 4.0 }
}

/// Where a flyout goes: centered over its button, clear of the pill, inside the screen.
pub fn above(size: (i32, i32), button_x: i32, area: Rect, pill_top: i32, gap: i32) -> (i32, i32) {
    let last = area.x + area.w - size.0 - gap;
    ((button_x - size.0 / 2).min(last).max(area.x + gap), pill_top - gap - size.1)
}

/// What decides whether the pills are out right now.
#[derive(Clone, Copy)]
pub struct Mood {
    pub always_open: bool,
    /// The mouse is close, or only just left.
    pub near: bool,
    pub menu_open: bool,
    pub full_screen: bool,
}

impl Mood {
    pub fn want_shown(self) -> bool {
        self.near || self.menu_open || (self.always_open && !self.full_screen)
    }
}

/// What decides whether the music island is out.
#[derive(Clone, Copy)]
pub struct Island {
    pub enabled: bool,
    pub full_screen: bool,
    /// `None` without a player.
    pub playing: Option<bool>,
    /// Seconds since something last played, if anything did.
    pub quiet_for: Option<f64>,
    pub hovered: bool,
}

impl Island {
    pub fn want_shown(self) -> bool {
        const LINGER: f64 = 10.0;
        let lingers = self.quiet_for.is_some_and(|quiet| quiet < LINGER || self.hovered);
        self.enabled && !self.full_screen && self.playing.is_some_and(|playing| playing || lingers)
    }
}

/// How the island comes and goes: a dot drops in and opens up once it has landed, and
/// closes back into a dot before it leaves. Gives whether it should be down, and open.
pub fn island_moves(wanted: bool, progress: f64, is_dot: bool) -> (bool, bool) {
    (wanted || (progress > 0.0 && !is_dot), wanted && progress == 1.0)
}

/// The island's shapes: a dot while it travels, a line at the very top edge that leaves
/// what is under it visible, a pill with the song, a card with the controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Dot,
    Line,
    Pill,
    Card,
}

/// `covering` is whether a window is under the island, `news` the seconds since it
/// opened or the song changed.
pub fn island_shape(open: bool, hovered: bool, covering: bool, news: f64) -> Shape {
    const NEWS_LASTS: f64 = 3.0;
    match (open, hovered) {
        (false, _) => Shape::Dot,
        (true, true) => Shape::Card,
        (true, false) if covering && news >= NEWS_LASTS => Shape::Line,
        (true, false) => Shape::Pill,
    }
}

/// Whether a mouse that has been on the island for `rested` seconds means it. The line
/// sits where people reach for tabs, so there it must rest a moment.
pub fn island_hovered(shape: Shape, rested: Option<f64>) -> bool {
    let needed = if shape == Shape::Line { 0.25 } else { 0.0 };
    rested.is_some_and(|rested| rested >= needed)
}

/// Whether a window fills the whole screen like a game or video. Ordinary windows keep
/// a frame even when stretched over everything, and not all of them report "maximized".
pub fn fills(window: Rect, framed: bool, screen: Rect) -> bool {
    !framed && window.intersect(screen) == screen
}

/// A size that eases to each new value from wherever it is.
pub struct Glide {
    from: f64,
    to: f64,
    progress: f64,
}

impl Glide {
    pub fn at(value: f64) -> Self {
        Self { from: value, to: value, progress: 1.0 }
    }

    pub fn aim(&mut self, to: f64) {
        if to != self.to {
            *self = Self { from: self.now(), to, progress: 0.0 };
        }
    }

    pub fn step(&mut self, dt_ms: f64, animate: bool) {
        const MS: f64 = 180.0;
        self.progress = if animate { (self.progress + dt_ms / MS).min(1.0) } else { 1.0 };
    }

    pub fn now(&self) -> f64 {
        let p = self.progress;
        self.from + (self.to - self.from) * p * p * (3.0 - 2.0 * p)
    }

    pub fn done(&self) -> bool {
        self.progress == 1.0
    }
}

/// The centered pill may grow until it is one gap away from the wider side pill.
pub fn fit_width(want: i32, area_w: i32, left_w: i32, right_w: i32, gap: i32) -> i32 {
    want.min(area_w - 2 * (left_w.max(right_w) + 2 * gap))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 0, y: 0, w: 1920, h: 1040 };
    const SIZE: (i32, i32) = (200, 60);

    #[test]
    fn the_island_travels_as_a_dot() {
        assert_eq!(island_moves(true, 0.0, true), (true, false), "starts to drop");
        assert_eq!(island_moves(true, 0.5, true), (true, false), "dropping");
        assert_eq!(island_moves(true, 1.0, true), (true, true), "landed");
        assert_eq!(island_moves(true, 1.0, false), (true, true), "open");
        assert_eq!(island_moves(false, 1.0, false), (true, false), "closes before it leaves");
        assert_eq!(island_moves(false, 1.0, true), (false, false), "leaves");
        assert_eq!(island_moves(false, 0.0, true), (false, false), "gone");
    }

    #[test]
    fn the_island_tucks_in_over_a_window_once_the_news_is_old() {
        assert_eq!(island_shape(true, false, true, 1.0), Shape::Pill);
        assert_eq!(island_shape(true, false, true, 3.0), Shape::Line);
        assert_eq!(island_shape(true, false, false, 60.0), Shape::Pill, "nothing under it");
        assert_eq!(island_shape(true, true, true, 60.0), Shape::Card);
        assert_eq!(island_shape(false, true, true, 1.0), Shape::Dot);
    }

    #[test]
    fn reaching_past_the_line_does_not_open_it() {
        assert!(!island_hovered(Shape::Line, Some(0.1)));
        assert!(island_hovered(Shape::Line, Some(0.3)));
        assert!(island_hovered(Shape::Pill, Some(0.0)));
        assert!(!island_hovered(Shape::Pill, None));
    }

    #[test]
    fn shown_positions_sit_inside_the_gap() {
        assert_eq!(shown(Side::Left, SIZE, AREA, 8), (8, 972));
        assert_eq!(shown(Side::Center, SIZE, AREA, 8), (860, 972));
        assert_eq!(shown(Side::Right, SIZE, AREA, 8), (1712, 972));
        assert_eq!(shown(Side::Top, SIZE, AREA, 8), (860, 8));
    }

    #[test]
    fn each_pill_hides_past_its_own_edge() {
        assert_eq!(hidden(Side::Left, SIZE, AREA, 8), (-200, 972));
        assert_eq!(hidden(Side::Center, SIZE, AREA, 8), (860, 1040));
        assert_eq!(hidden(Side::Right, SIZE, AREA, 8), (1920, 972));
        assert_eq!(hidden(Side::Top, SIZE, AREA, 8), (860, -60));
    }

    #[test]
    fn slide_takes_250_ms_in_and_180_ms_out() {
        let mut s = Slide { progress: 0.0 };
        s.step(true, 249.0, true);
        assert!(s.progress < 1.0);
        s.step(true, 1.0, true);
        assert_eq!(s.progress, 1.0);
        s.step(false, 179.0, true);
        assert!(s.progress > 0.0);
        s.step(false, 1.0, true);
        assert_eq!(s.progress, 0.0);
    }

    #[test]
    fn reversing_midway_does_not_jump() {
        let mut s = Slide { progress: 0.0 };
        s.step(true, 100.0, true);
        let before = s.position((8, 972), (-200, 972));
        s.step(false, 1.0, true);
        let after = s.position((8, 972), (-200, 972));
        assert!((before.0 - after.0).abs() <= 5);
    }

    #[test]
    fn without_animation_it_arrives_at_once() {
        let mut s = Slide { progress: 0.0 };
        s.step(true, 1.0, false);
        assert_eq!(s.progress, 1.0);
    }

    #[test]
    fn only_sides_with_another_monitor_stay_cut() {
        let screen = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let alone = open_sides(AREA, screen, &[screen]);
        assert!(alone.x <= -OFF && alone.x + alone.w >= 1920 + OFF && alone.y + alone.h >= 1040 + OFF);

        let next = Rect { x: 1920, y: 200, w: 1920, h: 1080 };
        let right = open_sides(AREA, screen, &[screen, next]);
        assert_eq!(right.x + right.w, 1920);
        assert!(right.x <= -OFF);

        assert!(alone.y <= -OFF);
        let over = Rect { x: 0, y: -1080, w: 1920, h: 1080 };
        assert_eq!(open_sides(AREA, screen, &[screen, over]).y, 0);

        let below = Rect { x: 0, y: 1080, w: 1920, h: 1080 };
        let bottom = open_sides(AREA, screen, &[screen, below]);
        assert_eq!(bottom.y + bottom.h, 1040);
        assert!(bottom.x + bottom.w >= 1920 + OFF);
    }

    #[test]
    fn a_leaving_pill_can_be_caught_until_it_is_gone() {
        assert_eq!(trigger_zone(true, 1.0), 90.0);
        assert_eq!(trigger_zone(false, 0.4), 90.0);
        assert_eq!(trigger_zone(true, 0.0), 90.0);
        assert_eq!(trigger_zone(false, 0.0), 4.0);
    }

    #[test]
    fn a_flyout_sits_above_its_button_and_on_screen() {
        // 300 wide, button centered at 1704, pill top at 966
        assert_eq!(above((300, 200), 1704, AREA, 966, 8), (1554, 758));
        assert_eq!(above((300, 200), 1900, AREA, 966, 8), (1612, 758));
    }

    #[test]
    fn auto_hide_follows_the_mouse_and_an_open_menu() {
        let auto = Mood { always_open: false, near: false, menu_open: false, full_screen: false };
        assert!(!auto.want_shown());
        assert!(Mood { near: true, ..auto }.want_shown());
        assert!(Mood { menu_open: true, ..auto }.want_shown());
    }

    #[test]
    fn always_open_gives_way_only_to_a_full_screen_app() {
        let open = Mood { always_open: true, near: false, menu_open: false, full_screen: false };
        assert!(open.want_shown());
        assert!(!Mood { full_screen: true, ..open }.want_shown());
        assert!(Mood { full_screen: true, near: true, ..open }.want_shown());
    }

    #[test]
    fn full_screen_means_covering_the_screen_without_a_frame() {
        let screen = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        assert!(fills(screen, false, screen));
        // A maximized window hangs over every edge when no taskbar takes space.
        assert!(!fills(Rect { x: -8, y: -8, w: 1936, h: 1096 }, true, screen));
        // VS Code covers the screen exactly.
        assert!(!fills(screen, true, screen));
        assert!(!fills(Rect { x: 0, y: 0, w: 1920, h: 1032 }, false, screen));
    }

    #[test]
    fn a_size_change_glides_and_can_be_redirected_without_a_jump() {
        let mut g = Glide::at(300.0);
        assert!(g.done());
        g.aim(560.0);
        g.step(90.0, true);
        let midway = g.now();
        assert!(midway > 300.0 && midway < 560.0 && !g.done());
        g.aim(300.0);
        assert_eq!(g.now(), midway);
        g.step(180.0, true);
        assert_eq!((g.now(), g.done()), (300.0, true));
        g.aim(560.0);
        g.step(1.0, false);
        assert_eq!(g.now(), 560.0);
    }

    #[test]
    fn the_island_follows_the_music() {
        let playing = Island { enabled: true, full_screen: false, playing: Some(true), quiet_for: None, hovered: false };
        assert!(playing.want_shown());
        assert!(!Island { enabled: false, ..playing }.want_shown());
        assert!(!Island { full_screen: true, ..playing }.want_shown());

        let paused = Island { playing: Some(false), quiet_for: Some(9.0), ..playing };
        assert!(paused.want_shown());
        assert!(!Island { quiet_for: Some(10.5), ..paused }.want_shown());
        assert!(Island { quiet_for: Some(10.5), hovered: true, ..paused }.want_shown());
        // Paused since before we started, and a closed player.
        assert!(!Island { quiet_for: None, ..paused }.want_shown());
        assert!(!Island { playing: None, quiet_for: Some(1.0), hovered: true, ..paused }.want_shown());
    }

    #[test]
    fn center_pill_stops_before_the_side_pills() {
        assert_eq!(fit_width(400, 1920, 142, 252, 8), 400);
        assert_eq!(fit_width(3000, 1920, 142, 252, 8), 1384);
    }
}
