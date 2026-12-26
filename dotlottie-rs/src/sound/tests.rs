//! What a script hears of its sounds, and what the output is told.

use std::rc::Rc;

use super::file::{Format, Info};
use super::*;

const TONE: &[u8] = include_bytes!("../../assets/audio/tone.wav");
const TONE_MP3: &[u8] = include_bytes!("../../assets/audio/tone.mp3");
/// A fifth of a second in stereo, by an encoder that says what it added: 440 Hz at the left
/// and 660 at the right, from zero on.
const TWO_TONES: &[u8] = include_bytes!("../../assets/audio/two_tones.mp3");

fn sounds() -> Sounds {
    let user = |name: &str| match name {
        "tone.wav" => Some(TONE.to_vec()),
        "two.mp3" => Some(TWO_TONES.to_vec()),
        "words" => Some(b"neither of the two".to_vec()),
        // Five minutes each.
        "vast 1" | "vast 2" | "vast 3" => {
            let mut vast = TONE[..TONE.len() / 2 * 2].to_vec();
            let (data, rate) = (Info::of(TONE)?.data.start, Info::of(TONE)?.rate);
            vast[data - 4..data].copy_from_slice(&u32::MAX.to_le_bytes());
            vast.resize(data + 300 * 2 * rate as usize, 0);
            Some(vast)
        }
        _ => None,
    };
    let assets = Assets {
        user: Some(Rc::new(user)),
        ..Assets::default()
    };

    Sounds::new(assets, Output::new(1.0))
}

/// Silence of so many seconds.
fn silence(sounds: &mut Sounds, seconds: usize) -> u16 {
    sounds
        .make(8_000, false, &vec![0.0; 8_000 * seconds])
        .unwrap()
}

/// What the output is told at the end of a frame.
fn told(sounds: &mut Sounds) -> Vec<Record> {
    sounds.flush();
    sounds.output.told.pop().unwrap_or_default()
}

fn load(sounds: &mut Sounds, name: &str) -> Option<u16> {
    sounds.load(name, |_| Ok(())).unwrap()
}

#[test]
fn a_playback_goes_on_until_it_is_over() {
    let mut sounds = sounds();
    let sound = silence(&mut sounds, 1);
    assert_eq!(sounds.seconds(sound), 1.0);
    let tag = sounds.play(sound, 0.0);
    assert_eq!(sounds.position(tag), Some(0.0));
    for _ in 0..3 {
        sounds.go_on(0.25);
    }
    assert_eq!(sounds.position(tag), Some(0.75));
    // As long as that no frame is.
    sounds.go_on(0.2);
    assert!((sounds.position(tag).unwrap() - 0.95).abs() < 1e-6);
    sounds.go_on(100.0);
    assert_eq!(sounds.position(tag), None);
    // Whatever is asked of it then does nothing.
    sounds.set_volume(tag, 0.5, 0.0);
    sounds.set_looping(tag, true);
    sounds.stop(tag, 1.0);
    assert_eq!((sounds.playing, sounds.position(tag)), (0, None));
}

#[test]
fn a_playback_waits_and_pauses_and_loops() {
    let mut sounds = sounds();
    let sound = silence(&mut sounds, 1);
    let late = sounds.play(sound, 0.3);
    sounds.set_volume(late, 0.0, 0.1);
    sounds.go_on(0.2);
    assert_eq!(sounds.position(late), Some(0.0));
    let volume = |sounds: &Sounds, tag: u32| sounds.voices[tag as usize % MAX_PLAYING].volume.now;
    assert_eq!(volume(&sounds, late), 1.0);
    sounds.go_on(0.15);
    assert!((sounds.position(late).unwrap() - 0.05).abs() < 1e-6);
    assert!((volume(&sounds, late) - 0.5).abs() < 1e-5);

    sounds.set_paused(late, true);
    sounds.go_on(0.25);
    assert!((sounds.position(late).unwrap() - 0.05).abs() < 1e-6);
    sounds.set_paused(late, false);
    sounds.set_looping(late, true);
    sounds.set_speed(late, 4.0, 0.0);
    sounds.go_on(0.25);
    assert!((sounds.position(late).unwrap() - 0.05).abs() < 1e-5);
    // Half way from one speed to another, it has gone as far as with the one between.
    sounds.set_speed(late, 2.0, 0.2);
    sounds.go_on(0.1);
    let position = sounds.position(late).unwrap();
    assert!((position - 0.4).abs() < 1e-5, "{position}");
}

#[test]
fn stopping_fades_out() {
    let mut sounds = sounds();
    let sound = silence(&mut sounds, 10);
    let tag = sounds.play(sound, 0.0);
    sounds.set_volume(tag, 0.8, 0.0);
    told(&mut sounds);
    sounds.stop(tag, 0.4);
    // It fades all the same.
    sounds.set_volume(tag, 1.0, 0.0);
    let record = told(&mut sounds)[0];
    assert!(record.is(STOPPING) && !record.is(STARTED));
    let fades = Glide {
        now: 0.8,
        to: 0.0,
        left: 0.4,
    };
    assert_eq!(record.volume, fades);
    sounds.go_on(0.2);
    assert!(sounds.position(tag).is_some());
    sounds.go_on(0.2);
    assert_eq!(sounds.position(tag), None);

    // At once, or as no one would hear it.
    for (delay, is_paused, seconds) in [(0.0, false, 0.0), (1.0, false, 1.0), (0.0, true, 1.0)] {
        let tag = sounds.play(sound, delay);
        sounds.set_paused(tag, is_paused);
        told(&mut sounds);
        sounds.stop(tag, seconds);
        assert_eq!(sounds.position(tag), None);
        let records = told(&mut sounds);
        assert!(records.len() == 1 && records[0].is(STOPPING), "{records:?}");
    }
    // What was never told of needs no end.
    let tag = sounds.play(sound, 0.0);
    sounds.stop(tag, 0.0);
    assert_eq!(told(&mut sounds), []);
}

#[test]
fn the_oldest_that_does_not_loop_ends_for_another() {
    let mut sounds = sounds();
    let sound = silence(&mut sounds, 10);
    let mut tags: Vec<_> = (0..MAX_PLAYING).map(|_| sounds.play(sound, 0.0)).collect();
    sounds.set_looping(tags[0], true);
    let next = sounds.play(sound, 0.0);
    assert_eq!(sounds.position(tags[1]), None);
    assert!(sounds.position(tags[0]).is_some() && sounds.position(next).is_some());
    tags[1] = next;
    assert_eq!(told(&mut sounds).len(), MAX_PLAYING);

    for tag in &tags {
        sounds.set_looping(*tag, true);
    }
    told(&mut sounds);
    let none = sounds.play(sound, 0.0);
    assert_eq!(sounds.position(none), None);
    assert!(tags.iter().all(|tag| sounds.position(*tag).is_some()));
    assert_eq!(told(&mut sounds), []);
}

#[test]
fn the_output_is_told_only_what_is_new() {
    let mut sounds = sounds();
    let sound = silence(&mut sounds, 2);
    sounds.flush();
    assert!(sounds.output.told.is_empty());
    let tag = sounds.play(sound, 0.5);
    sounds.set_looping(tag, true);
    let record = told(&mut sounds)[0];
    assert!(record.is(STARTED) && record.is(LOOPING));
    assert_eq!((record.tag, record.slot(), record.delay), (tag, 0, 0.5));
    // That time goes on it is told in each frame.
    sounds.go_on(0.1);
    sounds.flush();
    assert_eq!(sounds.output.told.pop(), Some(vec![]));
    sounds.set_speed(tag, 9.0, 0.0);
    let record = told(&mut sounds)[0];
    assert!(record.is(FASTER) && !record.is(STARTED | LOUDER));
    assert_eq!(record.speed.now, 4.0);

    // While it has no room what is new is kept, and once it has it is told of all.
    sounds.output.is_full = true;
    sounds.set_volume(tag, 0.5, 0.0);
    sounds.flush();
    assert!(sounds.output.told.is_empty());
    sounds.output.is_full = false;
    assert!(told(&mut sounds)[0].is(LOUDER));

    // One that missed something hears all of it, as it is by then.
    sounds.go_on(0.25);
    sounds.go_on(0.25);
    sounds.output.is_behind = true;
    assert_eq!(told(&mut sounds), []);
    let record = told(&mut sounds)[0];
    assert!(record.is(STARTED));
    assert!((record.position - 0.4).abs() < 1e-5, "{record:?}");
    assert_eq!(size_of::<Record>(), 4 * Record::WORDS);
}

#[test]
fn a_sound_stays_while_something_has_it() {
    let mut sounds = sounds();
    let sound = silence(&mut sounds, 1);
    sounds.play(sound, 0.0);
    sounds.release(sound);
    sounds.flush();
    assert_eq!((sounds.output.sounds.len(), sounds.samples), (1, 8_000));
    for _ in 0..4 {
        sounds.go_on(0.25);
    }
    sounds.flush();
    assert_eq!((sounds.output.sounds.len(), sounds.samples), (0, 0));
    // Another in its place is another.
    let first = sounds.sounds[sound].number;
    let again = silence(&mut sounds, 1);
    assert_eq!(again, sound);
    assert_ne!(sounds.sounds[again].number, first);
}

#[test]
fn a_file_is_read_once() {
    let mut sounds = sounds();
    let tone = load(&mut sounds, "tone.wav").unwrap();
    assert_eq!(load(&mut sounds, "tone.wav"), Some(tone));
    assert_eq!(sounds.output.sounds.len(), 1);
    sounds.release(tone);
    sounds.release(tone);
    sounds.flush();
    // It is asked for again as a rule.
    assert_eq!(sounds.output.sounds.len(), 1);
    assert_eq!(load(&mut sounds, "tone.wav"), Some(tone));
    for name in ["words", "nothing", "", "words"] {
        assert_eq!(load(&mut sounds, name), None);
    }
    let seconds = load(&mut sounds, "two.mp3").map(|sound| sounds.seconds(sound));
    assert_eq!(seconds, Some(0.2));
    // The script pays for what is read.
    assert_eq!(sounds.load("other", |_| Err("spent")), Err("spent"));
    let mut paid = 0;
    let _ = super::tests::sounds().load("tone.wav", |steps| {
        paid += steps;
        Ok(())
    });
    assert_eq!(paid, LOOK_WORK + TONE.len());
}

#[test]
fn files_have_a_limit_together() {
    let mut sounds = sounds();
    let mut load = |name: &str| sounds.load(name, |_| Ok(()));
    for name in ["vast 1", "vast 2", "vast 1", "tone.wav"] {
        assert!(matches!(load(name), Ok(Some(_))), "{name}");
    }
    assert!(load("vast 3").is_err());
}

/// Browsers go by the sound that they find, so that is what counts, and all they are given.
#[test]
fn a_file_counts_for_the_sound_it_has() {
    let most = |file: &[u8]| Info::of(file).unwrap().most;
    let said = TWO_TONES.windows(4).position(|of| of == b"Info").unwrap();
    // A tag, and nine frames of 1,152 samples.
    let honest = most(TWO_TONES);
    assert!(
        (honest - 10.0 * 1_152.0 / 44_100.0).abs() < 1e-9,
        "{honest}"
    );

    let mut liar = TWO_TONES.to_vec();
    liar[said + 8..said + 12].copy_from_slice(&3_u32.to_be_bytes());
    assert!(Info::of(&liar).unwrap().seconds() < 0.05);
    assert_eq!(most(&liar), honest);
    // It ends at what is no frame, or one of another sound, and starts at the first.
    let other = [0xFF, 0xF3, 0x14, 0, 0, 0, 0, 0];
    for after in [&[0; 7][..], &other, b"TAG"] {
        let file = [&[0; 5], TWO_TONES, after, TWO_TONES].concat();
        let info = Info::of(&file).unwrap();
        assert_eq!((info.frames, info.most), (8_820, honest));
        assert_eq!(info.alone(file), TWO_TONES);
    }
    // One that says more than it has is as long as it is.
    let mut short = TWO_TONES[..TWO_TONES.len() / 2].to_vec();
    short[said + 8..said + 12].copy_from_slice(&9_000_u32.to_be_bytes());
    let info = Info::of(&short).unwrap();
    assert!(info.seconds() <= info.most && info.most < honest);

    // A WAV is written anew: of two that say what it is, the one that counts here is left.
    let info = Info::of(TONE).unwrap();
    let mut format = TONE[12..36].to_vec();
    format[12..16].copy_from_slice(&8_000_u32.to_le_bytes());
    let two = [&TONE[..12], &format, &TONE[12..]].concat();
    let alone = Info::of(&two).unwrap().alone(two.clone());
    let again = Info::of(&alone).unwrap();
    assert_eq!(
        (again.rate, again.data.clone()),
        (info.rate, 44..alone.len())
    );
    assert_eq!(alone[44..], TONE[info.data.clone()]);
    assert_eq!(again.alone(alone.clone()), alone);
    // At a rate that none has it would take a browser more than there is, or less.
    for (rate, is_one) in [
        (100, false),
        (8_000, true),
        (192_000, true),
        (u32::MAX, false),
    ] {
        let mut wav = TONE.to_vec();
        wav[24..28].copy_from_slice(&u32::to_le_bytes(rate));
        let info = Info::of(&wav);
        assert_eq!(info.is_some(), is_one, "{rate}");
        assert!(info.is_none_or(|of| of.most >= f64::from(of.frames) / 48_000.0));
    }
}

#[test]
fn samples_that_are_none_are_refused() {
    let mut sounds = sounds();
    assert!(sounds.make(7_999, false, &[0.0]).is_err());
    assert!(sounds.make(96_001, false, &[0.0]).is_err());
    assert!(sounds.make(44_100, false, &[0.0, f32::NAN]).is_err());
    // Of a frame that is not whole nothing is left, and what is empty is over at once.
    let sound = sounds.make(44_100, true, &[0.5]).unwrap();
    assert_eq!(sounds.seconds(sound), 0.0);
    let tag = sounds.play(sound, 0.0);
    sounds.set_looping(tag, true);
    sounds.go_on(0.1);
    assert_eq!(sounds.position(tag), None);

    let minute = vec![0.0; 96_000 * 60];
    let sound = sounds.make(96_000, false, &minute).unwrap();
    assert!(sounds.make(96_000, false, &minute).is_ok());
    assert!(sounds.make(96_000, false, &minute).is_err());
    // One that is let go is in the way until the output no longer has it.
    sounds.release(sound);
    assert!(sounds.make(96_000, false, &minute).is_err());
    sounds.flush();
    assert!(sounds.make(96_000, false, &minute).is_ok());
    let mut many = super::tests::sounds();
    let made = (0..2_000).take_while(|_| many.make(8_000, false, &[0.0]).is_ok());
    assert_eq!(made.count(), MAX_SOUNDS);
}

#[test]
fn a_file_says_how_long_it_is() {
    let info = Info::of(TONE).unwrap();
    assert_eq!((info.format, info.channels), (Format::Whole(2), 1));
    assert_eq!(info.data.len(), info.frames as usize * 2);
    let info = Info::of(TWO_TONES).unwrap();
    assert_eq!((info.rate, info.channels, info.frames), (44_100, 2, 8_820));
    assert_eq!(info.format, Format::Mp3);
    assert!(Info::of(TONE_MP3).is_some());

    // With words about the music before it.
    let mut tagged = b"ID3\x04\0\0\0\0\x01\x02".to_vec();
    tagged.resize(10 + 130, 0xFF);
    tagged.extend(TWO_TONES);
    let (info, plain) = (Info::of(&tagged).unwrap(), Info::of(TWO_TONES).unwrap());
    assert_eq!((info.frames, info.most), (plain.frames, plain.most));
    assert_eq!(info.data, 140..tagged.len());

    // Whatever is cut or changed, it answers something.
    for file in [TONE, TWO_TONES, TONE_MP3, &tagged] {
        for len in 0..file.len().min(600) {
            let _ = Info::of(&file[..len]);
            for bits in [0xFF, 0x80, 0x01] {
                let mut other = file.to_vec();
                other[len] ^= bits;
                if let Some(info) = Info::of(&other) {
                    assert!(info.frames > 0 && info.data.end <= other.len());
                }
            }
        }
    }
    assert_eq!(Info::of(b""), None);
}
