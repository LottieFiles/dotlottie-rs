use core::arch::wasm32::*;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

wit_bindgen::generate!({
    path: "../../../wit",
    inline: "package script:guest;
        world crew {
            include dotlottie:script/script@0.1.0;
            include dotlottie:script/with-jobs@0.1.0;
            include dotlottie:script/with-workers@0.1.0;
        }",
    world: "script:guest/crew",
    generate_all,
});

use dotlottie::script::{jobs, system::log, types::Size, workers};
use exports::dotlottie::script::{inbox, lifecycle, work};

const COUNT: usize = 4096;
const LONG: usize = 300_000;

static DONE: [AtomicI32; COUNT] = [const { AtomicI32::new(0) }; COUNT];

thread_local! {
    static WORKER: RefCell<Option<workers::Worker>> = const { RefCell::new(None) };
    static ASKED: Cell<u32> = const { Cell::new(0) };
}

fn add_up(numbers: &[i32]) -> i32 {
    let lanes = numbers.as_chunks::<4>().0.iter();
    let sum = lanes.fold(i32x4_splat(0), |sum, four| {
        i32x4_add(sum, i32x4(four[0], four[1], four[2], four[3]))
    });

    i32x4_extract_lane::<0>(sum)
        + i32x4_extract_lane::<1>(sum)
        + i32x4_extract_lane::<2>(sum)
        + i32x4_extract_lane::<3>(sum)
}

struct Crew;

impl lifecycle::Guest for Crew {
    fn init(_: Size) {
        let worker = workers::Worker::new();
        worker.post(&[1; LONG]);
        worker.post(&[2; LONG]);
        WORKER.set(Some(worker));

        jobs::run(COUNT as u32);
        let sum: i64 = DONE.iter().map(|done| i64::from(done.load(Relaxed))).sum();
        log(&format!("jobs {sum}"));
    }

    fn update(_: f32) {
        let answer = WORKER.with_borrow(|worker| worker.as_ref().and_then(|it| it.poll()));
        if let Some(answer) = answer {
            log(&format!("worker {}", String::from_utf8_lossy(&answer)));
        }
    }
}

impl work::Guest for Crew {
    fn job(index: u32) {
        let index = index as i32;
        let numbers: [i32; 64] = std::array::from_fn(|nth| index + nth as i32);
        DONE[index as usize].store(add_up(&numbers), Relaxed);
    }
}

impl inbox::Guest for Crew {
    fn message(message: Vec<u8>) {
        ASKED.set(ASKED.get() + 1);
        let numbers: Vec<_> = message.iter().map(|byte| i32::from(*byte)).collect();
        let answer = format!("{} {}", ASKED.get(), add_up(&numbers));
        workers::answer(answer.as_bytes());
    }
}

export!(Crew);
