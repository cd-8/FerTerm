//! Which pixels a draw painted.

use super::layout::Rect;

/// How many rectangles are kept apart. Past that, one rectangle around all
/// of them is kept in their place: a list without end is of no use to
/// whoever has to put each of them on the screen.
const MOST: usize = 16;

/// The parts of the picture that a draw painted, as rectangles of pixels:
/// what has to be put on the screen for the draw to show there.
///
/// Every pixel that was painted is in one of them. A pixel that was not may
/// be in one too, since rectangles are joined to keep them few.
pub struct Painted {
    /// The size of the picture, which no rectangle reaches beyond.
    width: u32,
    height: u32,
    rects: Vec<Rect>,
}

impl Painted {
    /// Nothing painted, in a picture of no size.
    pub fn new() -> Painted {
        Painted {
            width: 0,
            height: 0,
            rects: Vec::with_capacity(MOST),
        }
    }

    /// Forgets what was painted, for a draw of a picture of `width` by
    /// `height` pixels.
    pub fn start(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.rects.clear();
    }

    /// Notes that the pixels of `rect` were painted. What of it lies outside
    /// the picture is left out, as it was when it was painted.
    pub fn add(&mut self, rect: Rect) {
        let Some(rect) = self.within(rect) else {
            return;
        };
        if self.rects.iter().any(|kept| holds(kept, &rect)) {
            return;
        }
        // The rows of a pane are painted from the top down, and those that
        // follow one another make one rectangle.
        if let Some(last) = self.rects.last_mut()
            && (last.left, last.width) == (rect.left, rect.width)
            && last.top.saturating_add_unsigned(last.height) == rect.top
        {
            last.height += rect.height;
            return;
        }
        if self.rects.len() == MOST {
            let all = self.rects.drain(..).fold(rect, around);
            self.rects.push(all);
            return;
        }
        self.rects.push(rect);
    }

    /// The rectangles that were painted. None of them is empty and all of
    /// them lie within the picture, so none starts left of it or above it.
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    /// The part of `rect` that is in the picture, or `None` if no pixel of
    /// it is.
    fn within(&self, rect: Rect) -> Option<Rect> {
        let (left, top) = (i64::from(rect.left), i64::from(rect.top));
        let right = (left + i64::from(rect.width)).min(i64::from(self.width));
        let bottom = (top + i64::from(rect.height)).min(i64::from(self.height));
        let (left, top) = (left.max(0), top.max(0));
        (left < right && top < bottom).then(|| Rect {
            // All four are within the picture, whose sizes are `u32`.
            left: i32::try_from(left).unwrap_or(i32::MAX),
            top: i32::try_from(top).unwrap_or(i32::MAX),
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        })
    }
}

/// Whether every pixel of `inner` is in `outer`. Both lie within a picture.
fn holds(outer: &Rect, inner: &Rect) -> bool {
    let (right, bottom) = edges(outer);
    let (inner_right, inner_bottom) = edges(inner);
    let starts_within = outer.left <= inner.left && outer.top <= inner.top;
    starts_within && inner_right <= right && inner_bottom <= bottom
}

/// The smallest rectangle that both `one` and `other` are in. Both lie
/// within a picture.
fn around(one: Rect, other: Rect) -> Rect {
    let (left, top) = (one.left.min(other.left), one.top.min(other.top));
    let ((right, bottom), (other_right, other_bottom)) = (edges(&one), edges(&other));
    Rect {
        left,
        top,
        width: (right.max(other_right) - i64::from(left)) as u32,
        height: (bottom.max(other_bottom) - i64::from(top)) as u32,
    }
}

/// Where `rect` ends: the column after its last and the row after its last.
fn edges(rect: &Rect) -> (i64, i64) {
    let right = i64::from(rect.left) + i64::from(rect.width);
    let bottom = i64::from(rect.top) + i64::from(rect.height);
    (right, bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, width: u32, height: u32) -> Rect {
        Rect {
            left,
            top,
            width,
            height,
        }
    }

    /// What is noted as painted in a picture of 100 by 80 pixels after each
    /// of `rects` was.
    fn painted(rects: &[Rect]) -> Vec<Rect> {
        let mut painted = Painted::new();
        painted.start(100, 80);
        rects.iter().for_each(|&rect| painted.add(rect));
        painted.rects().to_vec()
    }

    #[test]
    fn nothing_is_painted_until_something_is() {
        assert_eq!(painted(&[]), []);
        let mut painted = Painted::new();
        painted.start(100, 80);
        painted.add(rect(1, 2, 3, 4));
        painted.start(100, 80);
        assert_eq!(painted.rects(), []);
    }

    #[test]
    fn rectangles_apart_are_kept_apart() {
        let rects = [rect(10, 0, 20, 5), rect(10, 20, 20, 5), rect(50, 0, 5, 80)];
        assert_eq!(painted(&rects), rects);
    }

    #[test]
    fn rows_that_follow_one_another_make_one_rectangle() {
        let rows = [rect(8, 10, 60, 5), rect(8, 15, 60, 5), rect(8, 20, 60, 5)];
        assert_eq!(painted(&rows), [rect(8, 10, 60, 15)]);

        // Not a row of another width, nor one that leaves a row out.
        let other = [rect(8, 10, 60, 5), rect(8, 15, 61, 5), rect(8, 25, 61, 5)];
        assert_eq!(painted(&other), other);
    }

    #[test]
    fn what_is_in_a_rectangle_already_is_not_noted_again() {
        let everything = rect(0, 0, 100, 80);
        let inside = [rect(8, 10, 60, 5), rect(0, 0, 100, 80), rect(99, 79, 1, 1)];
        let rects = [&[everything], inside.as_slice()].concat();
        assert_eq!(painted(&rects), [everything]);
    }

    #[test]
    fn what_lies_outside_the_picture_is_left_out() {
        let rects = [
            rect(-5, -5, 10, 10),
            rect(95, 70, 50, 50),
            // Outside it on every side, far from it, and of no size.
            rect(100, 0, 5, 5),
            rect(0, 80, 5, 5),
            rect(-5, 0, 5, 5),
            rect(0, -5, 5, 5),
            rect(i32::MAX, i32::MAX, u32::MAX, u32::MAX),
            rect(i32::MIN, i32::MIN, 10, 10),
            rect(20, 20, 0, 9),
            rect(20, 20, 9, 0),
        ];
        assert_eq!(painted(&rects), [rect(0, 0, 5, 5), rect(95, 70, 5, 10)]);
        // One that reaches across all of it is all of it.
        for across in [
            rect(-10, -10, u32::MAX, u32::MAX),
            rect(i32::MIN, i32::MIN, u32::MAX, u32::MAX),
        ] {
            assert_eq!(painted(&[across]), [rect(0, 0, 100, 80)]);
        }

        // Nothing is in a picture of no size.
        let mut none = Painted::new();
        none.start(0, 80);
        none.add(rect(0, 0, 10, 10));
        assert_eq!(none.rects(), []);
    }

    #[test]
    fn more_rectangles_than_are_kept_apart_become_the_one_around_them() {
        // Single pixels down a diagonal, from (3, 2) on.
        let pixel = |index: usize| rect(3 + 2 * index as i32, 2 + 3 * index as i32, 1, 1);
        let most: Vec<Rect> = (0..MOST).map(pixel).collect();
        assert_eq!(painted(&most), most);

        let more: Vec<Rect> = (0..=MOST).map(pixel).collect();
        let last = pixel(MOST);
        let all = rect(3, 2, last.left as u32 - 2, last.top as u32 - 1);
        assert_eq!(painted(&more), [all]);

        // From there on the list grows again, and holds every pixel still.
        let apart = [rect(90, 0, 4, 4), rect(1, 1, 3, 3)];
        let further = [more.as_slice(), &apart].concat();
        assert_eq!(painted(&further), [all, apart[0], apart[1]]);
    }
}
