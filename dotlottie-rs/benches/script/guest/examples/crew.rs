//! A script that has workers: the width of its stage is what they do, and once they did as
//! they should it turns green.

use dotlottie_script::*;

/// Of how many bytes the messages are.
const LENGTHS: [usize; 5] = [0, 1, 1000, 300_000, 600_000];
const WORKERS: usize = 9;

message! {
    struct Ask { does: u32, nth: u32, bytes: Vec<u8> }
}

#[derive(Default)]
struct Echo {
    asked: u32,
}

impl Work for Echo {
    type Message = Ask;
    type Answer = (u32, u32, Vec<u8>);

    fn message(&mut self, ask: Ask) -> Self::Answer {
        self.asked += 1;
        match ask.does {
            2 => panic!("as it was asked to"),
            3 => loop {
                std::hint::black_box(());
            },
            4 => {
                Shape::new();
            }
            // Of ten there are more than may wait.
            6 => return (self.asked, ask.nth, vec![0; 8 << 20]),
            5 => jobs::run(&mut [0; 9], |nth, it| *it = nth),
            _ => {}
        }

        (self.asked, ask.nth, ask.bytes)
    }
}

struct Crew {
    does: u32,
    shape: Shape,
    workers: Vec<Worker<Echo>>,
    answered: usize,
}

fn bytes(nth: usize, worker: usize) -> Vec<u8> {
    let mut bytes = vec![(nth * 16 + worker) as u8; LENGTHS[nth % LENGTHS.len()]];
    if let Some(last) = bytes.last_mut() {
        *last = 255;
    }

    bytes
}

impl Script for Crew {
    fn init(stage: Size) -> Self {
        let shape = Shape::new();
        shape
            .rect(0.0, 0.0, stage.width, stage.height, 0.0)
            .fill(0xFF0000FF);
        root().add(&shape);
        let does = stage.width as u32;
        let count = if does == 6 { 1 } else { WORKERS };
        let workers: Vec<Worker<Echo>> = (0..count).map(|_| Worker::new()).collect();
        for (at, worker) in workers.iter().enumerate() {
            for nth in 0..2 * LENGTHS.len() {
                worker.post(&Ask {
                    does,
                    nth: nth as u32,
                    bytes: bytes(nth, at),
                });
            }
        }

        Self {
            does,
            shape,
            workers,
            answered: 0,
        }
    }

    fn update(&mut self, _: f32) {
        for (at, worker) in self.workers.iter().enumerate() {
            // One a frame: to look at every byte of all would take it too long.
            if let Some((asked, nth, got)) = worker.poll() {
                // In order, each counted by a worker that is still the one it was.
                assert!(asked == nth + 1 && got == bytes(nth as usize, at));
                self.answered += 1;
            }
        }
        if self.does == 1 && self.answered == WORKERS * 2 * LENGTHS.len() {
            assert!(self.workers.iter().all(|worker| !worker.is_busy()));
            self.shape.fill(0x00FF00FF);
            // They go, and others come, which are to answer too.
            self.workers.clear();
            self.workers.push(Worker::new());
            self.answered = 0;
            self.workers[0].post(&Ask {
                does: 1,
                nth: 0,
                bytes: bytes(0, 0),
            });
        }
    }
}

export!(Crew);
