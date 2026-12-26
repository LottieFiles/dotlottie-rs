//! A script whose last job goes as many KiB deep into its stack as the stage is wide.

use dotlottie_script::*;

struct Deep {
    kib: u32,
    items: [u32; 32],
}

#[inline(never)]
fn down(kib: u32) -> u32 {
    let used = std::hint::black_box([kib as u8; 1024]);
    let below = if kib > 1 { down(kib - 1) } else { 0 };

    below + u32::from(used[kib as usize & 1023] == kib as u8)
}

impl Script for Deep {
    fn init(stage: Size) -> Self {
        Self {
            kib: stage.width as u32,
            items: [0; 32],
        }
    }

    fn update(&mut self, _: f32) {
        let kib = self.kib;
        jobs::run(&mut self.items, |nth, item| {
            // The others take a while, so that the last is any thread's.
            *item = (0..20_000).fold(0, |sum, n| std::hint::black_box(sum ^ n));
            if nth == 31 {
                *item = down(kib);
            }
        });
        assert_eq!(self.items[31], kib);
    }
}

export!(Deep);
