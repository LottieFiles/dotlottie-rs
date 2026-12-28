use super::mailbox;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InputEvent {
    pub kind: u8,
    pub modifiers: u8,
    pub pointer: u16,
    pub code: u32,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub pressure: f32,
    pub age: f32,
}

impl InputEvent {
    pub const POINTER_MOVE: u8 = 1;
    pub const POINTER_DOWN: u8 = 2;
    pub const POINTER_UP: u8 = 3;
    pub const POINTER_LEAVE: u8 = 4;
    pub const POINTER_CANCEL: u8 = 5;
    pub const WHEEL: u8 = 6;
    pub const KEY_DOWN: u8 = 7;
    pub const KEY_UP: u8 = 8;
    pub const TEXT: u8 = 9;
    pub const BLUR: u8 = 10;

    pub(crate) fn is_valid(&self) -> bool {
        let numbers = [self.x, self.y, self.dx, self.dy, self.pressure, self.age];

        (Self::POINTER_MOVE..=Self::BLUR).contains(&self.kind)
            && numbers.iter().all(|number| number.is_finite())
            && (self.kind != Self::TEXT || char::from_u32(self.code).is_some())
    }

    fn row(&self) -> Row {
        let mut event = *self;
        match self.kind {
            Self::POINTER_MOVE..=Self::WHEEL => {
                if !matches!(self.kind, Self::POINTER_DOWN | Self::POINTER_UP) {
                    event.code = 0;
                }
            }
            kind => {
                event = Self {
                    kind,
                    modifiers: self.modifiers,
                    code: if kind == Self::BLUR { 0 } else { self.code },
                    age: self.age,
                    ..Self::default()
                }
            }
        }

        [
            u32::from_le_bytes([event.kind, event.modifiers, 0, 0])
                | u32::from(event.pointer) << 16,
            event.code,
            event.x.to_bits(),
            event.y.to_bits(),
            event.dx.to_bits(),
            event.dy.to_bits(),
            event.pressure.clamp(0.0, 1.0).to_bits(),
            event.age.max(0.0).to_bits(),
        ]
    }
}

type Row = [u32; mailbox::EVENT_LEN as usize / 4];

const MOST: usize = mailbox::MAX_EVENTS as usize;
const CROWDED: usize = MOST * 3 / 4;
const FURTHEST: f32 = 1_000_000.0;

pub(super) struct Device {
    rows: Vec<Row>,
    fingers: [u16; 16],
    fitted: [f32; 9],
    canvas: [f32; 2],
    back: [[f32; 3]; 2],
    told: usize,
}

fn inverse(&[a, b, tx, c, d, ty, ..]: &[f32; 9]) -> [[f32; 3]; 2] {
    let one = 1.0 / (a * d - b * c);
    let back = [
        [d * one, -b * one, (b * ty - d * tx) * one],
        [-c * one, a * one, (c * tx - a * ty) * one],
    ];

    if back.as_flattened().iter().all(|number| number.is_finite()) {
        back
    } else {
        [[0.0; 3]; 2]
    }
}

const fn kind_of(row: &Row) -> u8 {
    row[0] as u8
}

fn is_step(row: &Row) -> bool {
    matches!(kind_of(row), InputEvent::POINTER_MOVE | InputEvent::WHEEL)
}

impl Device {
    pub(super) fn new() -> Self {
        let mut rows = Vec::with_capacity(1 + MOST);
        rows.push([0; 8]);

        Self {
            rows,
            fingers: [0; 16],
            fitted: [0.0; 9],
            canvas: [-1.0; 2],
            back: [[0.0; 3]; 2],
            told: 0,
        }
    }

    pub(super) fn push(&mut self, event: &InputEvent) {
        let mut event = *event;
        if event.kind <= InputEvent::WHEEL {
            let Some(pointer) = self.pointer(event.kind, event.pointer) else {
                return;
            };
            event.pointer = pointer;
        }
        if event.kind == InputEvent::BLUR {
            self.fingers = [0; 16];
        }

        let row = event.row();
        if is_step(&row) && self.rows.len() > CROWDED && self.merge(&row) {
            return;
        }
        if self.rows.len() > MOST {
            if is_step(&row) {
                return;
            }
            self.rows.truncate(1);
            for (nth, finger) in self.fingers.iter_mut().enumerate() {
                if nth as u16 + 1 != event.pointer {
                    *finger = 0;
                }
            }
            let blur = InputEvent {
                kind: InputEvent::BLUR,
                ..InputEvent::default()
            };
            self.rows.push(blur.row());
        }
        self.rows.push(row);
    }

    fn pointer(&mut self, kind: u8, of_app: u16) -> Option<u16> {
        if of_app == 0 {
            return Some(0);
        }
        let find = |wanted: u16| self.fingers.iter().position(|finger| *finger == wanted);
        let nth = match find(of_app) {
            None if kind == InputEvent::POINTER_DOWN => find(0)?,
            found => found?,
        };
        let is_gone = matches!(kind, InputEvent::POINTER_UP | InputEvent::POINTER_CANCEL);
        self.fingers[nth] = if is_gone { 0 } else { of_app };

        Some(nth as u16 + 1)
    }

    fn merge(&mut self, step: &Row) -> bool {
        const MODIFIERS: u32 = 0xFF00;

        let steps = self.rows[1..]
            .iter_mut()
            .rev()
            .take_while(|row| is_step(row));
        let same = |row: &&mut Row| row[0] | MODIFIERS == step[0] | MODIFIERS;
        let Some(row) = { steps }.find(same) else {
            return false;
        };
        let sum = |nth: usize| (f32::from_bits(row[nth]) + f32::from_bits(step[nth])).to_bits();
        let (dx, dy) = (sum(4), sum(5));
        *row = *step;
        (row[4], row[5]) = (dx, dy);

        true
    }

    pub(super) fn tell<R>(
        &mut self,
        fitted: &[f32; 9],
        canvas: [f32; 2],
        post: impl FnOnce(&[u32]) -> R,
    ) -> Option<R> {
        let count = self.rows.len() - 1;
        let is_seen = self.fitted == *fitted && self.canvas == canvas;
        if is_seen && count == 0 && self.told == 0 {
            return None;
        }
        if !is_seen {
            (self.fitted, self.canvas) = (*fitted, canvas);
            self.back = inverse(fitted);
            let viewport = self.viewport().map(f32::to_bits);
            self.rows[0][1..5].copy_from_slice(&viewport);
            self.rows[0][5..7].copy_from_slice(&canvas.map(f32::to_bits));
        }

        let back = self.back;
        for row in &mut self.rows[1..] {
            let [x, y, dx, dy] = [row[2], row[3], row[4], row[5]].map(f32::from_bits);
            let [along, down] = back.map(|[a, b, more]| {
                let near = |place: f32| place.clamp(-FURTHEST, FURTHEST).to_bits();
                [near(a * x + b * y + more), near(a * dx + b * dy)]
            });
            if (InputEvent::POINTER_MOVE..=InputEvent::WHEEL).contains(&kind_of(row)) {
                row[2..6].copy_from_slice(&[along[0], down[0], along[1], down[1]]);
            }
        }
        self.rows[0][0] = count as u32;
        let posted = post(self.rows.as_flattened());
        self.rows.truncate(1);
        self.told = count;

        Some(posted)
    }

    fn viewport(&self) -> [f32; 4] {
        let [width, height] = self.canvas;
        let [[x, w], [y, h]] = self.back.map(|[a, b, more]| {
            let (across, down) = (a * width, b * height);
            [
                more + across.min(0.0) + down.min(0.0),
                across.abs() + down.abs(),
            ]
        });

        [x, y, w, h]
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    const PLAIN: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

    fn event(kind: u8, pointer: u16, x: f32) -> InputEvent {
        InputEvent {
            kind,
            pointer,
            x,
            dx: 1.0,
            ..InputEvent::default()
        }
    }

    fn told(device: &mut Device, fitted: &[f32; 9]) -> Vec<(u8, u32, f32, f32)> {
        let read = |words: &[u32]| {
            let (rows, _) = words.as_chunks::<8>();
            assert_eq!(rows[0][0] as usize, rows.len() - 1);
            let of = |row: &Row| {
                let [x, dx] = [row[2], row[4]].map(f32::from_bits);
                (kind_of(row), row[0] >> 16, x, dx)
            };
            rows[1..].iter().map(of).collect()
        };
        device
            .tell(fitted, [100.0, 50.0], read)
            .expect("there is something to tell")
    }

    #[test]
    fn a_finger_has_a_small_number_until_it_is_lifted() {
        const DOWN: u8 = InputEvent::POINTER_DOWN;
        const MOVE: u8 = InputEvent::POINTER_MOVE;
        const UP: u8 = InputEvent::POINTER_UP;

        let mut device = Device::new();
        for (kind, of_app) in [
            (MOVE, 900),
            (DOWN, 900),
            (DOWN, 901),
            (MOVE, 0),
            (UP, 900),
            (MOVE, 900),
            (DOWN, 902),
            (MOVE, 901),
            (InputEvent::POINTER_CANCEL, 901),
            (UP, 901),
        ] {
            device.push(&event(kind, of_app, 0.0));
        }
        let seen: Vec<_> = told(&mut device, &PLAIN)
            .into_iter()
            .map(|(kind, pointer, ..)| (kind, pointer))
            .collect();
        assert_eq!(
            seen,
            [
                (DOWN, 1),
                (DOWN, 2),
                (MOVE, 0),
                (UP, 1),
                (DOWN, 1),
                (MOVE, 2),
                (InputEvent::POINTER_CANCEL, 2)
            ]
        );
    }

    #[test]
    fn a_blur_lifts_all_fingers_and_more_than_there_are_is_ignored() {
        let mut device = Device::new();
        for of_app in 1..=20 {
            device.push(&event(InputEvent::POINTER_DOWN, of_app, 0.0));
        }
        assert_eq!(told(&mut device, &PLAIN).len(), 16);
        device.push(&event(InputEvent::BLUR, 0, 0.0));
        device.push(&event(InputEvent::POINTER_MOVE, 3, 0.0));
        device.push(&event(InputEvent::POINTER_DOWN, 20, 0.0));
        let seen = told(&mut device, &PLAIN);
        assert_eq!(seen[0], (InputEvent::BLUR, 0, 0.0, 0.0));
        assert_eq!((seen.len(), seen[1].1), (2, 1));
    }

    #[test]
    fn moves_are_added_up_when_there_are_too_many() {
        let mut device = Device::new();
        device.push(&event(InputEvent::POINTER_DOWN, 7, 0.0));
        for nth in 0..5_000 {
            device.push(&event(
                InputEvent::POINTER_MOVE,
                7 * (nth % 2),
                f32::from(nth),
            ));
        }
        device.push(&event(InputEvent::POINTER_UP, 7, 5_000.0));
        let seen = told(&mut device, &PLAIN);
        assert!(seen.len() <= CROWDED + 4, "{}", seen.len());
        for (pointer, last) in [(0, 4_998.0), (1, 4_999.0)] {
            let mut moves = seen
                .iter()
                .filter(|(kind, of, ..)| (*kind, *of) == (InputEvent::POINTER_MOVE, pointer));
            assert_eq!(moves.clone().map(|(.., dx)| dx).sum::<f32>(), 2_500.0);
            assert_eq!(moves.next_back().unwrap().2, last);
        }
        assert_eq!(seen.first().unwrap().0, InputEvent::POINTER_DOWN);
        assert_eq!(seen.last().unwrap().0, InputEvent::POINTER_UP);
    }

    #[test]
    fn presses_past_what_fits_end_in_a_blur() {
        let mut device = Device::new();
        for _ in 0..MOST {
            device.push(&event(InputEvent::KEY_DOWN, 0, 0.0));
        }
        device.push(&event(InputEvent::POINTER_MOVE, 0, 1.0));
        assert_eq!(told(&mut device, &PLAIN).len(), MOST);
        for _ in 0..=MOST {
            device.push(&event(InputEvent::KEY_UP, 0, 0.0));
        }
        let seen: Vec<_> = told(&mut device, &PLAIN).iter().map(|of| of.0).collect();
        assert_eq!(seen, [InputEvent::BLUR, InputEvent::KEY_UP]);

        device.push(&event(InputEvent::POINTER_DOWN, 900, 0.0));
        for _ in 1..MOST {
            device.push(&event(InputEvent::KEY_UP, 0, 0.0));
        }
        device.push(&event(InputEvent::POINTER_DOWN, 901, 0.0));
        device.push(&event(InputEvent::POINTER_MOVE, 900, 5.0));
        device.push(&event(InputEvent::POINTER_MOVE, 901, 6.0));
        let seen: Vec<_> = told(&mut device, &PLAIN)
            .iter()
            .map(|of| (of.0, of.1, of.2))
            .collect();
        assert_eq!(
            seen,
            [
                (InputEvent::BLUR, 0, 0.0),
                (InputEvent::POINTER_DOWN, 2, 0.0),
                (InputEvent::POINTER_MOVE, 2, 6.0),
            ]
        );
    }

    #[test]
    fn places_are_on_the_stage() {
        let turned = [0.0, -2.0, 10.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mut device = Device::new();
        device.push(&InputEvent {
            y: 6.0,
            dy: 4.0,
            ..event(InputEvent::POINTER_MOVE, 0, 30.0)
        });
        device.tell(&turned, [100.0, 50.0], |words| {
            let floats: Vec<_> = words.iter().map(|word| f32::from_bits(*word)).collect();
            assert_eq!(floats[1..5], [0.0, -45.0, 25.0, 50.0]);
            assert_eq!(floats[5..7], [100.0, 50.0]);
            assert_eq!(floats[10..14], [3.0, -10.0, 2.0, -0.5]);
        });
        device.push(&event(InputEvent::POINTER_MOVE, 0, 30.0));
        let nowhere = told(&mut device, &[0.0; 9]);
        assert_eq!(nowhere, [(InputEvent::POINTER_MOVE, 0, 0.0, 0.0)]);
    }

    #[test]
    fn what_is_no_event_is_not_valid() {
        let fine = event(InputEvent::POINTER_MOVE, 0, 1.0);
        assert!(fine.is_valid());
        for broken in [
            InputEvent { kind: 0, ..fine },
            InputEvent { kind: 11, ..fine },
            InputEvent {
                x: f32::NAN,
                ..fine
            },
            InputEvent {
                age: f32::INFINITY,
                ..fine
            },
            InputEvent {
                kind: InputEvent::TEXT,
                code: 0xD800,
                ..fine
            },
        ] {
            assert!(!broken.is_valid(), "{broken:?}");
        }
    }
}
