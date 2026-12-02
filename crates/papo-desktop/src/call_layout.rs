//! Where a call's pictures go (`docs/design.md` §17.2; Christian, 2026-12-01: a tile takes its
//! picture's shape): tiles in rows, in the order given, 8 pt apart, every row at one height and
//! each tile as wide as its aspect at that height, the whole as large as the room allows. A tile
//! without a picture (camera off, or no frame yet) is square, as the avatar it shows (Christian,
//! 2026-12-01). With only 16 : 9 pictures this is the grid the mock draws: one tile, two side by
//! side, two by two, then three a row.
//!
//! Every presentation of a call's videos lays them out here (the stage's grid; spotlight, the
//! floating video and the call viewer as they come), so a picture keeps its shape everywhere.
//! Pure: what each tile shows, and whose it is, is the caller's.

use std::ops::Range;

use crate::design::TILE_GAP_PT;

/// A tile without a picture (camera off, or no frame yet): square, as its avatar.
pub(crate) const NO_PICTURE_ASPECT: f32 = 1.0;
/// The narrowest a tile gets: a portrait phone's 9 : 16.
const NARROWEST: f32 = 9.0 / 16.0;
/// The widest a tile gets: 21 : 9. A picture past either end is fitted inside, with bars.
const WIDEST: f32 = 21.0 / 9.0;
/// Aspects are kept to this many steps a unit, so a frame a pixel narrower (an odd side packed
/// even, a step of the sender's ladder) never moves the layout.
const ASPECT_STEPS: f32 = 32.0;

/// The room tiles are laid out in, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    pub(crate) width_pt: f32,
    pub(crate) height_pt: f32,
}

/// Tiles laid out: each row's tiles (indices into the aspects given) and the rows' one height.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub(crate) rows: Vec<Range<usize>>,
    pub(crate) height_pt: f32,
}

impl Layout {
    /// The width of a tile of `aspect` in this layout.
    pub(crate) fn width_pt(&self, aspect: f32) -> f32 {
        (self.height_pt * aspect).floor()
    }

    /// Where each tile goes in `room`, in the order of `aspects` (the ones it was laid out for):
    /// `[x, y, width, height]` from the room's top left, the rows centred in it and each row's
    /// tiles centred on it.
    pub(crate) fn places(&self, aspects: &[f32], room: Room) -> Vec<[f32; 4]> {
        let mut places = vec![[0.0; 4]; aspects.len()];
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let row_count = self.rows.len() as f32;
        let total_pt = row_count * self.height_pt + (row_count - 1.0).max(0.0) * TILE_GAP_PT;
        let mut y = ((room.height_pt - total_pt) / 2.0).floor();
        for row in &self.rows {
            let widths: Vec<f32> = aspects[row.clone()]
                .iter()
                .map(|&aspect| self.width_pt(aspect))
                .collect();
            #[expect(clippy::cast_precision_loss, reason = "a few tiles")]
            let gaps = (row.len().max(1) - 1) as f32 * TILE_GAP_PT;
            let row_pt: f32 = widths.iter().sum::<f32>() + gaps;
            let mut x = ((room.width_pt - row_pt) / 2.0).floor();
            for (index, width) in row.clone().zip(widths) {
                places[index] = [x, y, width, self.height_pt];
                x += width + TILE_GAP_PT;
            }
            y += self.height_pt + TILE_GAP_PT;
        }
        places
    }
}

/// The aspect a tile takes for a picture `width / height`: kept between 9 : 16 and 21 : 9, in
/// steps of 1/32.
pub(crate) fn tile_aspect(picture: Option<f32>) -> f32 {
    let Some(aspect) = picture.filter(|aspect| aspect.is_finite() && *aspect > 0.0) else {
        return NO_PICTURE_ASPECT;
    };
    (aspect.clamp(NARROWEST, WIDEST) * ASPECT_STEPS).round() / ASPECT_STEPS
}

/// Tiles of `aspects` laid out in `room`: the number of rows that makes them largest (the fewest
/// on a tie), each row's tiles kept in order and as even in width as they can be.
pub(crate) fn layout(aspects: &[f32], room: Room) -> Layout {
    let mut best = Layout {
        rows: std::iter::once(0..aspects.len()).collect(),
        height_pt: 0.0,
    };
    for count in 1..=aspects.len() {
        let rows = balanced_rows(aspects, count);
        let height_pt = height_for(aspects, &rows, room);
        if height_pt > best.height_pt {
            best = Layout { rows, height_pt };
        }
    }
    best
}

/// The tallest the rows can be in `room`: each row fits its width, and all fit its height.
fn height_for(aspects: &[f32], rows: &[Range<usize>], room: Room) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a few rows and tiles")]
    let row_count = rows.len() as f32;
    let by_height = (room.height_pt - (row_count - 1.0) * TILE_GAP_PT) / row_count;
    rows.iter()
        .map(|row| {
            let width: f32 = aspects[row.clone()].iter().sum();
            #[expect(clippy::cast_precision_loss, reason = "a few tiles")]
            let gaps = (row.len() - 1) as f32 * TILE_GAP_PT;
            (room.width_pt - gaps) / width
        })
        .fold(by_height, f32::min)
        .max(0.0)
        .floor()
}

/// `aspects` cut into `count` rows in order, making the widest row as narrow as it can be (the
/// linear partition: a few dozen tiles at most, so it is solved exactly).
fn balanced_rows(aspects: &[f32], count: usize) -> Vec<Range<usize>> {
    let n = aspects.len();
    let count = count.clamp(1, n.max(1));
    if n == 0 {
        return std::iter::once(0..0).collect();
    }
    let prefix: Vec<f32> = std::iter::once(0.0)
        .chain(aspects.iter().scan(0.0, |sum, aspect| {
            *sum += aspect;
            Some(*sum)
        }))
        .collect();
    // widest[rows][end]: the widest row of the best cut of the first `end` tiles into `rows`.
    let mut widest = vec![vec![f32::INFINITY; n + 1]; count + 1];
    let mut cut = vec![vec![0usize; n + 1]; count + 1];
    widest[0][0] = 0.0;
    for rows in 1..=count {
        for end in rows..=n {
            for start in (rows - 1)..end {
                let candidate = widest[rows - 1][start].max(prefix[end] - prefix[start]);
                if candidate < widest[rows][end] {
                    widest[rows][end] = candidate;
                    cut[rows][end] = start;
                }
            }
        }
    }
    let mut ranges = Vec::with_capacity(count);
    let mut end = n;
    for rows in (1..=count).rev() {
        let start = cut[rows][end];
        ranges.push(start..end);
        end = start;
    }
    ranges.reverse();
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f32 = 16.0 / 9.0;

    fn room(width_pt: f32, height_pt: f32) -> Room {
        Room {
            width_pt,
            height_pt,
        }
    }

    #[test]
    fn sixteen_by_nine_pictures_go_one_two_two_by_two_then_three_a_row() {
        let rows = |count: usize| {
            layout(&vec![WIDE; count], room(1200.0, 520.0))
                .rows
                .iter()
                .map(ExactSizeIterator::len)
                .collect::<Vec<_>>()
        };
        assert_eq!(rows(1), [1]);
        assert_eq!(rows(2), [2]);
        assert_eq!(rows(4), [2, 2]);
        assert_eq!(rows(6), [3, 3]);
    }

    #[test]
    fn tiles_are_as_large_as_the_room_allows() {
        // Wide and short: the height decides.
        assert_eq!(layout(&[WIDE], room(1000.0, 180.0)).height_pt, 180.0);
        // Narrow and tall: two stack, as large as the width allows.
        let two = layout(&[WIDE, WIDE], room(328.0, 600.0));
        assert_eq!((two.rows.len(), two.height_pt), (2, 184.0));
        // Wide: side by side, one gap between them.
        let two = layout(&[WIDE, WIDE], room(1000.0, 240.0));
        assert_eq!((two.rows.len(), two.height_pt), (1, 240.0));
        // Four in a short room: two rows of two.
        let four = layout(&[WIDE; 4], room(800.0, 260.0));
        assert_eq!(four.rows, [0..2, 2..4]);
        assert_eq!(four.height_pt, 126.0);
        // No room: no tile, never a negative one.
        assert_eq!(layout(&[WIDE; 3], room(0.0, 0.0)).height_pt, 0.0);
    }

    #[test]
    fn a_portrait_picture_is_a_narrow_tile_beside_wide_ones_never_cropped_to_them() {
        let portrait = 9.0 / 16.0;
        let laid = layout(&[WIDE, portrait, WIDE], room(1200.0, 300.0));
        assert_eq!(
            laid.rows,
            std::iter::once(0..3).collect::<Vec<_>>(),
            "one row: the portrait tile takes little width"
        );
        // (1200 - 2 gaps) / (16/9 + 9/16 + 16/9) = 287.9…
        assert_eq!(laid.height_pt, 287.0);
        assert_eq!(laid.width_pt(portrait), 161.0);
        assert_eq!(laid.width_pt(WIDE), 510.0);
    }

    #[test]
    fn a_tile_s_aspect_is_its_picture_s_within_bounds_and_steady() {
        assert_eq!(tile_aspect(None), NO_PICTURE_ASPECT);
        assert_eq!(tile_aspect(Some(4.0 / 3.0)), 43.0 / 32.0);
        assert_eq!(tile_aspect(Some(0.1)), (NARROWEST * 32.0).round() / 32.0);
        assert_eq!(tile_aspect(Some(10.0)), (WIDEST * 32.0).round() / 32.0);
        // An odd side packed even doesn't move it.
        assert_eq!(
            tile_aspect(Some(1280.0 / 720.0)),
            tile_aspect(Some(1279.0 / 720.0))
        );
        assert_eq!(tile_aspect(Some(f32::NAN)), NO_PICTURE_ASPECT);
    }

    #[test]
    fn places_centre_the_rows_in_the_room_and_the_tiles_on_their_row() {
        let room = Room {
            width_pt: 400.0,
            height_pt: 300.0,
        };
        let aspects = [16.0 / 9.0, 16.0 / 9.0, 1.0];
        let laid = layout(&aspects, room);
        let places = laid.places(&aspects, room);
        for (place, aspect) in places.iter().zip(aspects) {
            let [x, y, width, height] = *place;
            assert!(x >= 0.0 && y >= 0.0, "{place:?}");
            assert!(x + width <= room.width_pt && y + height <= room.height_pt);
            assert!((width - laid.width_pt(aspect)).abs() < f32::EPSILON);
        }
        // Each row is centred: its left margin is its right one, to a point.
        for row in &laid.rows {
            let first = places[row.start];
            let last = places[row.end - 1];
            let right = room.width_pt - (last[0] + last[2]);
            assert!((first[0] - right).abs() <= 1.0, "{places:?}");
        }
    }
}
