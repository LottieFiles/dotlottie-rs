//! The outlines of some letters, as a script cannot ask a font for them.
//!
//! They are of Cantarell, Copyright 2009-2016 The Cantarell Authors, under the SIL Open
//! Font License 1.1 (<https://openfontlicense.org>).

use super::kit::Vec2;

pub enum Segment {
    Move(Vec2),
    Line(Vec2),
    Cubic(Vec2, Vec2, Vec2),
    Close,
}

/// Each letter, how far it is to the next, and its outline, in thousandths of its size.
#[rustfmt::skip]
const LETTERS: [(char, i32, &str); 8] = [
    ('F', 551, "M 173 -621 L 173 -394 L 462 -394 L 462 -321 L 173 -321 L 173 0 L 90 0 L 90 -694 L 491 -694 L 491 -621 Z"),
    ('L', 537, "M 128 -694 L 211 -694 L 211 -73 L 522 -73 L 522 0 L 128 0 Z"),
    ('e', 523, "M 471 -218 L 143 -218 C 146 -173 161 -135 189 -105 C 217 -75 262 -60 324 -60 C 367 -60 411 -67 457 -82 L 457 -17 C 407 0 355 9 302 9 C 183 9 107 -37 75 -130 C 64 -160 59 -194 59 -233 C 59 -304 78 -364 115 -415 C 154 -465 208 -490 278 -490 C 376 -490 438 -446 464 -358 C 472 -332 476 -303 476 -270 L 476 -226 Z M 145 -281 L 394 -281 C 394 -324 385 -360 366 -386 C 347 -412 320 -425 285 -425 C 251 -425 224 -417 204 -400 C 171 -373 151 -334 145 -281 Z"),
    ('i', 202, "M 60 -483 L 142 -483 L 142 0 L 60 0 Z M 60 -669 L 142 -669 L 142 -586 L 60 -586 Z"),
    ('l', 263, "M 162 -70 C 171 -67 183 -65 198 -65 C 213 -65 232 -69 256 -76 L 256 -14 C 254 -13 249 -11 240 -8 C 231 -5 224 -2 218 0 C 199 7 177 10 151 10 C 125 10 103 -1 84 -22 C 65 -43 55 -70 55 -105 L 55 -671 L 135 -671 L 135 -134 C 134 -98 143 -77 162 -70 Z"),
    ('o', 569, "M 427 -240 C 427 -297 414 -342 387 -376 C 360 -410 323 -426 278 -426 C 233 -426 197 -409 170 -375 C 143 -341 129 -295 129 -240 C 129 -185 143 -140 170 -106 C 197 -72 233 -55 279 -55 C 325 -55 360 -72 387 -105 C 414 -138 427 -183 427 -240 Z M 108 -56 C 67 -100 46 -162 46 -240 C 46 -318 67 -380 109 -424 C 151 -468 208 -490 280 -490 C 352 -490 408 -469 449 -425 C 490 -381 510 -320 510 -242 C 510 -164 490 -102 448 -57 C 406 -12 349 10 277 10 C 205 10 149 -12 108 -56 Z"),
    ('s', 497, "M 249 -58 C 278 -58 303 -64 324 -75 C 345 -86 355 -102 355 -123 C 355 -144 345 -161 325 -175 C 305 -188 284 -198 262 -205 L 190 -227 C 159 -239 140 -248 133 -255 C 125 -261 118 -266 113 -271 C 98 -285 88 -305 84 -332 C 83 -338 83 -344 83 -350 C 83 -370 88 -390 98 -409 C 111 -434 136 -454 174 -469 C 206 -481 241 -487 279 -487 C 320 -487 365 -480 414 -466 L 414 -399 C 365 -412 325 -419 294 -419 C 263 -419 240 -417 225 -414 C 209 -411 195 -404 184 -393 C 172 -382 166 -371 166 -359 C 166 -347 168 -338 173 -332 C 184 -317 206 -304 239 -291 L 282 -275 C 353 -250 395 -229 408 -214 C 428 -193 439 -167 441 -136 C 441 -133 441 -130 441 -127 C 441 -100 433 -75 416 -54 C 383 -11 329 10 255 10 C 181 10 122 1 79 -18 L 79 -91 C 136 -69 192 -58 249 -58 Z"),
    ('t', 387, "M 25 -415 L 25 -483 L 106 -483 L 106 -603 L 187 -607 L 187 -483 L 347 -483 L 347 -415 L 187 -415 L 187 -156 C 186 -121 192 -96 204 -81 C 216 -66 236 -59 264 -59 C 292 -59 320 -63 347 -70 L 347 -9 C 310 3 275 9 241 9 C 192 9 158 -4 137 -31 C 116 -58 106 -97 106 -150 L 106 -415 Z"),
];

/// The outlines of a line of text with the middle of its baseline at a point.
pub fn outlines(text: &str, at: Vec2, size: f32) -> Vec<Segment> {
    let letters = || {
        text.chars()
            .filter_map(|it| LETTERS.iter().find(|of| of.0 == it))
    };
    let scale = size / 1000.0;
    let left = at.x - letters().map(|letter| letter.1).sum::<i32>() as f32 * scale / 2.0;
    let mut segments = Vec::new();
    let mut pen = 0;
    for (_, wide, outline) in letters() {
        let mut parts = outline.split(' ');
        while let Some(verb) = parts.next().filter(|verb| !verb.is_empty()) {
            let mut point = || {
                let [x, y] = [(); 2].map(|()| parts.next().and_then(|part| part.parse().ok()));
                let (x, y) = (x.unwrap_or(0) + pen, y.unwrap_or(0));

                Vec2::new(left + x as f32 * scale, at.y + y as f32 * scale)
            };
            segments.push(match verb {
                "M" => Segment::Move(point()),
                "L" => Segment::Line(point()),
                "C" => Segment::Cubic(point(), point(), point()),
                _ => Segment::Close,
            });
        }
        pen += wide;
    }

    segments
}
