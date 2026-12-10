use crate::player::Mode;
use crate::renderer::Segment;

/// The clock of one animation: which frame it is on, and how time moves it.
pub(super) struct Playback {
    last_frame: f32,
    frames_per_ms: f32,
    segment: Option<Segment>,
    frame: f32,
    playing: bool,
    complete: bool,
    // Nothing has moved the clock since it was created or stopped.
    fresh: bool,
    mode: Mode,
    looping: bool,
    loop_count: u32,
    speed: f32,
    forward: bool,
    // Frames travelled in the current pass.
    elapsed: f32,
    loops: u32,
}

impl Playback {
    /// `duration` in milliseconds.
    pub(super) fn new(total_frames: f32, duration: f32) -> Self {
        Self {
            last_frame: (total_frames - 1.0).max(0.0),
            frames_per_ms: if duration > 0.0 {
                total_frames / duration
            } else {
                0.0
            },
            segment: None,
            frame: 0.0,
            playing: false,
            complete: false,
            fresh: true,
            mode: Mode::Forward,
            looping: false,
            loop_count: 0,
            speed: 1.0,
            forward: true,
            elapsed: 0.0,
            loops: 0,
        }
    }

    pub(super) fn frame(&self) -> f32 {
        self.frame
    }

    pub(super) fn last_frame(&self) -> f32 {
        self.last_frame
    }

    pub(super) fn is_playing(&self) -> bool {
        self.playing
    }

    pub(super) fn is_complete(&self) -> bool {
        self.complete
    }

    #[cfg(feature = "audio")]
    pub(super) fn is_forward(&self) -> bool {
        self.forward
    }

    #[cfg(feature = "audio")]
    pub(super) fn speed(&self) -> f32 {
        self.speed
    }

    /// The current frame's time in seconds.
    #[cfg(feature = "audio")]
    pub(super) fn seconds(&self) -> f32 {
        if self.frames_per_ms > 0.0 {
            self.frame / (self.frames_per_ms * 1000.0)
        } else {
            0.0
        }
    }

    pub(super) fn loops(&self) -> u32 {
        self.loops
    }

    fn range(&self) -> (f32, f32) {
        self.segment.map_or((0.0, self.last_frame), |segment| {
            (segment.start, segment.end)
        })
    }

    fn starts_forward(&self) -> bool {
        matches!(self.mode, Mode::Forward | Mode::Bounce)
    }

    fn sync(&mut self) {
        let (start, end) = self.range();
        self.elapsed = if self.forward {
            self.frame - start
        } else {
            end - self.frame
        };
    }

    fn rewind(&mut self) {
        let (start, end) = self.range();
        self.forward = self.starts_forward();
        self.frame = if self.forward { start } else { end };
        self.elapsed = 0.0;
        self.loops = 0;
        self.complete = false;
    }

    fn on_last_leg(&self) -> bool {
        let bounces = matches!(self.mode, Mode::Bounce | Mode::ReverseBounce);
        !bounces || self.forward != self.starts_forward()
    }

    /// Resumes from the current frame, or from the beginning when nothing is left to play.
    pub(super) fn play(&mut self) {
        if self.playing {
            return;
        }
        let (start, end) = self.range();
        if self.complete || (self.on_last_leg() && self.elapsed >= end - start) {
            self.rewind();
        }
        self.playing = true;
        self.fresh = false;
    }

    pub(super) fn pause(&mut self) {
        self.playing = false;
    }

    pub(super) fn stop(&mut self) {
        self.playing = false;
        self.fresh = true;
        self.rewind();
    }

    pub(super) fn seek(&mut self, frame: f32) {
        self.fresh = false;
        self.place(frame);
    }

    fn place(&mut self, frame: f32) {
        let (start, end) = self.range();
        self.frame = frame.clamp(start, end);
        self.complete = false;
        self.sync();
    }

    // A clock nobody has moved shows the frame playback will start from.
    fn settle(&mut self) {
        if self.fresh {
            self.rewind();
        } else {
            self.place(self.frame);
        }
    }

    pub(super) fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.forward = self.starts_forward();
        self.settle();
    }

    pub(super) fn set_looping(&mut self, looping: bool) {
        if self.looping != looping {
            self.looping = looping;
            self.loops = 0;
        }
    }

    /// `0` loops forever.
    pub(super) fn set_loop_count(&mut self, count: u32) {
        if self.loop_count != count {
            self.loop_count = count;
            self.loops = 0;
        }
    }

    pub(super) fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
    }

    pub(super) fn set_segment(&mut self, segment: Option<Segment>) {
        self.segment = segment;
        self.settle();
    }

    /// Moves the clock by `dt` milliseconds. Returns whether the frame changed.
    pub(super) fn advance(&mut self, dt: f32) -> bool {
        if !self.playing {
            return false;
        }

        let (start, end) = self.range();
        self.elapsed += dt * self.speed * self.frames_per_ms;
        let frame = if self.forward {
            start + self.elapsed
        } else {
            end - self.elapsed
        };
        let frame = ((frame * 1000.0).round() / 1000.0).clamp(start, end);
        let changed = frame != self.frame;
        self.frame = frame;

        let at_edge = if self.forward {
            frame >= end
        } else {
            frame <= start
        };
        if at_edge {
            self.finish_pass();
        }
        changed
    }

    fn finish_pass(&mut self) {
        if !self.on_last_leg() {
            self.forward = !self.forward;
            self.elapsed = 0.0;
            return;
        }

        if self.looping {
            self.loops += 1;
        }
        if self.looping && (self.loop_count == 0 || self.loops < self.loop_count) {
            self.forward = self.starts_forward();
            self.elapsed = 0.0;
        } else {
            self.playing = false;
            self.complete = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 11 frames (0..=10) over one second: one frame every 100 ms.
    fn clock() -> Playback {
        Playback::new(11.0, 1100.0)
    }

    fn frames(clock: &mut Playback, ticks: usize) -> Vec<f32> {
        (0..ticks)
            .map(|_| {
                clock.advance(500.0);
                clock.frame()
            })
            .collect()
    }

    #[test]
    fn stays_put_until_played() {
        let mut clock = clock();
        assert!(!clock.advance(500.0));
        assert_eq!(clock.frame(), 0.0);
    }

    #[test]
    fn forward_stops_on_the_last_frame() {
        let mut clock = clock();
        clock.play();
        assert_eq!(frames(&mut clock, 3), [5.0, 10.0, 10.0]);
        assert!(clock.is_complete() && !clock.is_playing());

        clock.play();
        assert_eq!(clock.frame(), 0.0);
        assert!(!clock.is_complete());
    }

    #[test]
    fn looping_shows_the_last_frame_then_restarts() {
        let mut clock = clock();
        clock.set_looping(true);
        clock.play();
        assert_eq!(frames(&mut clock, 4), [5.0, 10.0, 5.0, 10.0]);
        assert_eq!(clock.loops(), 2);
        assert!(clock.is_playing());
    }

    #[test]
    fn loop_count_is_the_number_of_passes() {
        let mut clock = clock();
        clock.set_looping(true);
        clock.set_loop_count(2);
        clock.play();
        assert_eq!(frames(&mut clock, 5), [5.0, 10.0, 5.0, 10.0, 10.0]);
        assert!(clock.is_complete());
        assert_eq!(clock.loops(), 2);
    }

    #[test]
    fn reverse_runs_from_the_last_frame() {
        let mut clock = clock();
        clock.set_mode(Mode::Reverse);
        clock.play();
        assert_eq!(frames(&mut clock, 3), [5.0, 0.0, 0.0]);
        assert!(clock.is_complete());
    }

    #[test]
    fn bounce_goes_there_and_back() {
        let mut clock = clock();
        clock.set_mode(Mode::Bounce);
        clock.play();
        assert_eq!(frames(&mut clock, 5), [5.0, 10.0, 5.0, 0.0, 0.0]);
        assert!(clock.is_complete());

        let mut clock = self::clock();
        clock.set_mode(Mode::ReverseBounce);
        clock.set_looping(true);
        clock.play();
        assert_eq!(frames(&mut clock, 6), [5.0, 0.0, 5.0, 10.0, 5.0, 0.0]);
        assert_eq!(clock.loops(), 1);
    }

    #[test]
    fn a_fresh_clock_shows_where_its_mode_starts() {
        let mut clock = clock();
        clock.set_mode(Mode::Reverse);
        assert_eq!(clock.frame(), 10.0);

        clock.play();
        clock.advance(300.0);
        clock.stop();
        assert_eq!(clock.frame(), 10.0);
        clock.set_mode(Mode::Forward);
        assert_eq!(clock.frame(), 0.0);
    }

    #[test]
    fn play_at_the_end_restarts() {
        let mut clock = clock();
        clock.seek(10.0);
        clock.play();
        assert_eq!(clock.frame(), 0.0);
    }

    #[test]
    fn pause_keeps_the_loop_position() {
        let mut clock = clock();
        clock.set_looping(true);
        clock.set_loop_count(2);
        clock.play();
        assert_eq!(frames(&mut clock, 2), [5.0, 10.0]);
        clock.pause();
        clock.play();
        assert_eq!(frames(&mut clock, 3), [5.0, 10.0, 10.0]);
        assert!(clock.is_complete());
    }

    #[test]
    fn speed_scales_time() {
        let mut clock = clock();
        clock.set_speed(0.5);
        clock.play();
        clock.advance(400.0);
        assert_eq!(clock.frame(), 2.0);
    }

    #[test]
    fn segment_bounds_playback() {
        let mut clock = clock();
        clock.set_segment(Some(Segment {
            start: 2.0,
            end: 6.0,
        }));
        assert_eq!(clock.frame(), 2.0);
        clock.set_looping(true);
        clock.play();
        let shown = [200.0, 200.0, 100.0].map(|dt| {
            clock.advance(dt);
            clock.frame()
        });
        assert_eq!(shown, [4.0, 6.0, 3.0]);

        clock.set_segment(None);
        clock.seek(20.0);
        assert_eq!(clock.frame(), 10.0);
    }

    #[test]
    fn seek_and_mode_change_continue_from_the_current_frame() {
        let mut clock = clock();
        clock.play();
        clock.seek(4.0);
        clock.advance(200.0);
        assert_eq!(clock.frame(), 6.0);

        clock.set_mode(Mode::Reverse);
        clock.advance(300.0);
        assert_eq!(clock.frame(), 3.0);
    }
}
