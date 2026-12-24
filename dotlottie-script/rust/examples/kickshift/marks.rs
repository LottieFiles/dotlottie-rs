//! What is painted on the boards: words in letters made of thick lines, and arrows.
//!
//! A text node can be moved, turned and slanted but not be seen in perspective, so what is on a
//! wall is made of points in the arena as the wall is.

use super::v3::V3;

type Dot = (f32, f32);

/// The lines of a letter on a grid 2 wide and 4 high. One that ends where it starts is closed.
fn lines(letter: char) -> &'static [&'static [Dot]] {
    const STEM: &[Dot] = &[(0.0, 0.0), (0.0, 4.0)];

    match letter {
        'C' => &[&[(2.0, 0.0), (0.0, 0.0), (0.0, 4.0), (2.0, 4.0)]],
        'D' => &[&[
            (0.0, 0.0),
            (1.3, 0.0),
            (2.0, 0.8),
            (2.0, 3.2),
            (1.3, 4.0),
            (0.0, 4.0),
            (0.0, 0.0),
        ]],
        'F' => &[
            &[(0.0, 0.0), (0.0, 4.0), (2.0, 4.0)],
            &[(0.0, 2.0), (1.5, 2.0)],
        ],
        'H' => &[STEM, &[(2.0, 0.0), (2.0, 4.0)], &[(0.0, 2.0), (2.0, 2.0)]],
        'I' => &[STEM],
        'K' => &[STEM, &[(2.0, 4.0), (0.5, 2.0), (2.0, 0.0)]],
        'R' => &[
            &[(0.0, 0.0), (0.0, 4.0), (2.0, 4.0), (2.0, 2.0), (0.0, 2.0)],
            &[(0.8, 2.0), (2.0, 0.0)],
        ],
        'S' => &[&[
            (0.0, 0.0),
            (2.0, 0.0),
            (2.0, 2.0),
            (0.0, 2.0),
            (0.0, 4.0),
            (2.0, 4.0),
        ]],
        'T' => &[&[(1.0, 0.0), (1.0, 4.0)], &[(0.0, 4.0), (2.0, 4.0)]],
        _ => &[],
    }
}

/// How thick the lines are, and how far the letters lean.
const THICK: f32 = 0.95;
const LEAN: f32 = 0.22;

/// What is on the left and on the right of a line at one of its corners.
fn sides(line: &[Dot], nth: usize) -> [Dot; 2] {
    const HALF: f32 = THICK * 0.5;

    let last = line.len() - 1;
    // The way from a corner to the next.
    let way = |from: usize| {
        let ((x0, y0), (x1, y1)) = (line[from], line[from + 1]);
        let long = (x1 - x0).hypot(y1 - y0);

        ((x1 - x0) / long, (y1 - y0) / long)
    };
    let is_closed = line[0] == line[last];
    let is_end = !is_closed && (nth == 0 || nth == last);
    let (x, y) = line[nth];
    let (before, after) = if is_closed && (nth == 0 || nth == last) {
        (way(last - 1), way(0))
    } else {
        (way(nth.max(1) - 1), way(nth.min(last - 1)))
    };
    if !is_end {
        // Where the sides of the one meet those of the other.
        let across = (-before.1 - after.1, before.0 + after.0);
        let by = HALF / (across.1 * before.0 - across.0 * before.1);
        let (dx, dy) = (across.0 * by, across.1 * by);

        return [(x + dx, y + dy), (x - dx, y - dy)];
    }

    let (dx, dy) = before;
    let out = if nth == 0 { -HALF } else { HALF };
    if dy.abs() < 0.01 {
        [(x + dx * out, y + HALF * dx), (x + dx * out, y - HALF * dx)]
    } else {
        // Cut level, so that a slanted one ends where the others do.
        let (x, y) = (x + dx * out / dy.abs(), y + dy.signum() * out);

        [(x - HALF / dy, y), (x + HALF / dy, y)]
    }
}

/// A word in the middle of a wall that goes from `quad[0]` along to `quad[1]` and up to
/// `quad[3]`, as large as fits.
pub fn word(word: &str, quad: &[V3; 4]) -> Vec<Vec<V3>> {
    let width = |letter: char| if letter == 'I' { 0.0 } else { 2.0 };
    let total: f32 = word.chars().map(|letter| width(letter) + 1.6).sum::<f32>() - 1.6 + THICK;
    let (along, up) = (quad[1] - quad[0], quad[3] - quad[0]);
    let cell = (along.len() * 0.8 / total).min(up.len() * 0.52 / (4.0 + THICK));
    let middle = quad[0].lerp(quad[2], 0.5);
    let (along, up) = (along.norm() * cell, up.norm() * cell);

    let mut left = (THICK - total) * 0.5;
    let mut outlines = Vec::new();
    for letter in word.chars() {
        for line in lines(letter) {
            for nth in 1..line.len() {
                let ([a, b], [d, c]) = (sides(line, nth - 1), sides(line, nth));
                let at = |(x, y): Dot| {
                    let y = y - 2.0;

                    middle + along * (left + x + y * LEAN) + up * y
                };
                outlines.push([a, b, c, d].map(at).to_vec());
            }
        }
        left += width(letter) + 1.6;
    }

    outlines
}

/// A row of arrows on such a wall.
pub fn arrows(count: usize, quad: &[V3; 4]) -> Vec<Vec<V3>> {
    let (along, up) = (quad[1] - quad[0], quad[3] - quad[0]);
    let size = up.len() * 0.24;
    let middle = quad[0].lerp(quad[2], 0.5);
    let (along, up) = (along.norm() * size, up.norm() * size);
    let arrow = |nth: usize| {
        let left = (nth as f32 - (count as f32 - 1.0) * 0.5) * 1.7 - 0.9;
        let corners = [
            (0.0, -1.0),
            (0.8, -1.0),
            (1.8, 0.0),
            (0.8, 1.0),
            (0.0, 1.0),
            (1.0, 0.0),
        ];

        Vec::from(corners.map(|(x, y)| middle + along * (left + x) + up * y))
    };

    (0..count).map(arrow).collect()
}
