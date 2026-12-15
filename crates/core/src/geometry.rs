//! Rectangles, directions, and split ratios. All arithmetic is in whole points.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::ParseError;

/// A rectangle in screen points with a top-left origin (the AX coordinate space).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Rect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Rect {
    /// Builds a rectangle from its top-left corner and its size.
    #[must_use]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// The x coordinate just past the right edge.
    #[must_use]
    pub const fn right(self) -> i32 {
        self.x.saturating_add(self.w)
    }

    /// The y coordinate just past the bottom edge.
    #[must_use]
    pub const fn bottom(self) -> i32 {
        self.y.saturating_add(self.h)
    }

    /// The area. Zero when a side is not positive.
    #[must_use]
    pub fn area(self) -> i64 {
        i64::from(self.w.max(0)) * i64::from(self.h.max(0))
    }

    /// The rectangle shrunk by `by` on every side. Sizes never go below zero.
    #[must_use]
    pub fn inset(self, by: i32) -> Self {
        let by = by.max(0);
        let dx = by.min(self.w.max(0) / 2);
        let dy = by.min(self.h.max(0) / 2);
        Self::new(
            self.x + dx,
            self.y + dy,
            (self.w - 2 * dx).max(0),
            (self.h - 2 * dy).max(0),
        )
    }

    /// Whether the two rectangles share an area larger than zero.
    #[must_use]
    pub fn intersects(self, other: Self) -> bool {
        let overlap_w = self.right().min(other.right()) - self.x.max(other.x);
        let overlap_h = self.bottom().min(other.bottom()) - self.y.max(other.y);
        overlap_w > 0 && overlap_h > 0
    }

    /// Whether `other` lies fully inside this rectangle.
    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    /// The start and end of the rectangle along `orientation`.
    #[must_use]
    pub fn span(self, orientation: Orientation) -> (i32, i32) {
        match orientation {
            Orientation::Horizontal => (self.x, self.right()),
            Orientation::Vertical => (self.y, self.bottom()),
        }
    }

    /// Cuts the rectangle in two along `orientation`, leaving `gap` points between the
    /// parts. The first part gets `ratio` of the usable length. A rectangle shorter than
    /// the gap yields two empty parts.
    #[must_use]
    pub fn split(self, orientation: Orientation, ratio: Ratio, gap: i32) -> (Self, Self) {
        self.split_at_least(orientation, ratio, gap, (0, 0))
    }

    /// Like [`split`](Self::split), with a minimum length along `orientation` for each
    /// part. When both minimums fit in the usable length the divider moves just as far
    /// as needed to meet them; when they do not, the ratio decides alone.
    #[must_use]
    pub fn split_at_least(
        self,
        orientation: Orientation,
        ratio: Ratio,
        gap: i32,
        minimums: (i32, i32),
    ) -> (Self, Self) {
        match orientation {
            Orientation::Horizontal => {
                let (first, offset, second) = split_length(self.w, ratio, gap, minimums);
                (
                    Self { w: first, ..self },
                    Self {
                        x: self.x + offset,
                        w: second,
                        ..self
                    },
                )
            }
            Orientation::Vertical => {
                let (first, offset, second) = split_length(self.h, ratio, gap, minimums);
                (
                    Self { h: first, ..self },
                    Self {
                        y: self.y + offset,
                        h: second,
                        ..self
                    },
                )
            }
        }
    }
}

/// Returns the first length, the offset of the second part, and the second length.
fn split_length(length: i32, ratio: Ratio, gap: i32, minimums: (i32, i32)) -> (i32, i32, i32) {
    let length = length.max(0);
    let gap = gap.clamp(0, length);
    let usable = length - gap;
    let mut first = ratio.of(usable);
    let (least_first, least_second) = (minimums.0.max(0), minimums.1.max(0));
    if least_first.saturating_add(least_second) <= usable {
        first = first.clamp(least_first, usable - least_second);
    }
    (first, first + gap, usable - first)
}

/// A width and a height in screen points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Size {
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Size {
    /// Builds a size.
    #[must_use]
    pub const fn new(w: i32, h: i32) -> Self {
        Self { w, h }
    }

    /// The length along `orientation`: the width for horizontal, the height for
    /// vertical.
    #[must_use]
    pub const fn along(self, orientation: Orientation) -> i32 {
        match orientation {
            Orientation::Horizontal => self.w,
            Orientation::Vertical => self.h,
        }
    }

    /// Whether both sides are zero or less, so the size constrains nothing.
    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.w <= 0 && self.h <= 0
    }
}

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}+{}+{}", self.w, self.h, self.x, self.y)
    }
}

/// How the two children of a split are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Orientation {
    /// Side by side: first child on the left, second on the right.
    Horizontal,
    /// Stacked: first child on top, second below.
    Vertical,
}

/// A direction on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Toward smaller x.
    Left,
    /// Toward larger x.
    Right,
    /// Toward smaller y.
    Up,
    /// Toward larger y.
    Down,
}

impl Direction {
    /// All four directions.
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Up, Self::Down];

    /// The axis this direction moves along.
    #[must_use]
    pub const fn orientation(self) -> Orientation {
        match self {
            Self::Left | Self::Right => Orientation::Horizontal,
            Self::Up | Self::Down => Orientation::Vertical,
        }
    }

    /// Whether the direction points toward larger coordinates.
    #[must_use]
    pub const fn is_forward(self) -> bool {
        match self {
            Self::Right | Self::Down => true,
            Self::Left | Self::Up => false,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Direction {
    type Err = ParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        for direction in Self::ALL {
            if direction.name() == s {
                return Ok(direction);
            }
        }
        Err(ParseError::InvalidDirection(s.to_owned()))
    }
}

/// The share of a split that goes to its first child, in thousandths. Serialized as
/// that number; one outside [`Ratio::MIN`]..=[`Ratio::MAX`] does not deserialize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct Ratio(u16);

/// A ratio outside [`Ratio::MIN`]..=[`Ratio::MAX`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("ratio {0} is outside 100..=900 thousandths")]
pub struct RatioOutOfRange(pub u16);

impl TryFrom<u16> for Ratio {
    type Error = RatioOutOfRange;

    fn try_from(permille: u16) -> Result<Self, Self::Error> {
        if (Self::MIN.0..=Self::MAX.0).contains(&permille) {
            Ok(Self(permille))
        } else {
            Err(RatioOutOfRange(permille))
        }
    }
}

impl From<Ratio> for u16 {
    fn from(ratio: Ratio) -> Self {
        ratio.0
    }
}

impl Ratio {
    /// The smallest share a child can have (10%).
    pub const MIN: Self = Self(100);
    /// The largest share a child can have (90%).
    pub const MAX: Self = Self(900);
    /// An even split.
    pub const HALF: Self = Self(500);

    /// Builds a ratio from thousandths, clamped to [`Ratio::MIN`]..=[`Ratio::MAX`].
    #[must_use]
    pub fn from_permille(permille: i32) -> Self {
        let clamped = permille.clamp(i32::from(Self::MIN.0), i32::from(Self::MAX.0));
        Self(u16::try_from(clamped).unwrap_or(Self::HALF.0))
    }

    /// The ratio in thousandths.
    #[must_use]
    pub const fn permille(self) -> u16 {
        self.0
    }

    /// The ratio moved by `percent` points of the split, clamped.
    #[must_use]
    pub fn adjusted(self, percent: i32) -> Self {
        Self::from_permille(i32::from(self.0).saturating_add(percent.saturating_mul(10)))
    }

    /// This share of `length`, rounded down.
    #[must_use]
    pub fn of(self, length: i32) -> i32 {
        let part = i64::from(length) * i64::from(self.0) / 1000;
        i32::try_from(part).unwrap_or(length)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_leaves_the_gap_between_parts() {
        let (a, b) = Rect::new(0, 0, 110, 50).split(Orientation::Horizontal, Ratio::HALF, 10);
        assert_eq!(a, Rect::new(0, 0, 50, 50));
        assert_eq!(b, Rect::new(60, 0, 50, 50));
        let (a, b) = Rect::new(5, 5, 40, 100).split(Orientation::Vertical, Ratio::MIN, 0);
        assert_eq!(a, Rect::new(5, 5, 40, 10));
        assert_eq!(b, Rect::new(5, 15, 40, 90));
    }

    #[test]
    fn split_of_a_rect_shorter_than_the_gap_is_empty() {
        let (a, b) = Rect::new(0, 0, 4, 50).split(Orientation::Horizontal, Ratio::HALF, 10);
        assert_eq!((a.w, b.w), (0, 0));
        assert!(Rect::new(0, 0, 4, 50).contains(a) && Rect::new(0, 0, 4, 50).contains(b));
    }

    #[test]
    fn split_at_least_moves_the_divider_only_as_far_as_needed() {
        let rect = Rect::new(0, 0, 100, 50);
        let (a, b) = rect.split_at_least(Orientation::Horizontal, Ratio::HALF, 0, (0, 70));
        assert_eq!((a.w, b.x, b.w), (30, 30, 70));
        let (a, b) = rect.split_at_least(Orientation::Horizontal, Ratio::HALF, 10, (60, 0));
        assert_eq!((a.w, b.x, b.w), (60, 70, 30));
        // Both cannot fit: the ratio decides.
        let (a, b) = rect.split_at_least(Orientation::Horizontal, Ratio::HALF, 0, (60, 60));
        assert_eq!((a.w, b.w), (50, 50));
        // Already met: nothing moves.
        let (a, _) = rect.split_at_least(Orientation::Vertical, Ratio::HALF, 0, (10, 10));
        assert_eq!(a.h, 25);
    }

    #[test]
    fn inset_never_inverts() {
        assert_eq!(
            Rect::new(0, 0, 100, 60).inset(10),
            Rect::new(10, 10, 80, 40)
        );
        assert_eq!(Rect::new(0, 0, 10, 60).inset(8), Rect::new(5, 8, 0, 44));
        assert_eq!(Rect::new(0, 0, 10, 10).inset(-3), Rect::new(0, 0, 10, 10));
    }

    #[test]
    fn intersects_needs_positive_area() {
        let a = Rect::new(0, 0, 10, 10);
        assert!(a.intersects(Rect::new(9, 9, 5, 5)));
        assert!(!a.intersects(Rect::new(10, 0, 5, 5)));
        assert!(!a.intersects(Rect::new(3, 3, 0, 5)));
    }

    #[test]
    fn direction_parses_and_prints() {
        for direction in Direction::ALL {
            assert_eq!(direction.to_string().parse(), Ok(direction));
        }
        assert_eq!(
            "north".parse::<Direction>(),
            Err(ParseError::InvalidDirection("north".to_owned()))
        );
    }

    #[test]
    fn ratio_is_clamped() {
        assert_eq!(Ratio::HALF.adjusted(5).permille(), 550);
        assert_eq!(Ratio::HALF.adjusted(-80), Ratio::MIN);
        assert_eq!(Ratio::HALF.adjusted(i32::MAX), Ratio::MAX);
        assert_eq!(Ratio::from_permille(250).of(200), 50);
    }

    #[test]
    fn ratio_converts_only_within_its_range() {
        assert_eq!(Ratio::try_from(250).map(Ratio::permille), Ok(250));
        assert_eq!(Ratio::try_from(99), Err(RatioOutOfRange(99)));
        assert_eq!(Ratio::try_from(901), Err(RatioOutOfRange(901)));
        assert_eq!(u16::from(Ratio::HALF), 500);
    }

    #[test]
    fn rect_prints_as_geometry() {
        assert_eq!(Rect::new(1, 2, 30, 40).to_string(), "30x40+1+2");
        assert_eq!(Rect::new(1, 2, 30, 40).area(), 1200);
        assert_eq!(Rect::new(1, 2, 30, 40).span(Orientation::Vertical), (2, 42));
    }
}
