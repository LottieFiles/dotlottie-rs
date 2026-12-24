//! Writes what is heard as files, to listen to.

use emberline_art::sound::{heard, ALL, MUSIC, RATE};

pub fn all(folder: &str) {
    std::fs::create_dir_all(folder).expect("there is a folder");
    for (what, (name, count, _)) in ALL.into_iter().enumerate() {
        for nth in 0..count {
            let name = if count == 1 { name.to_string() } else { format!("{name}-{nth}") };
            save(&format!("{folder}/{name}.wav"), &heard(what, nth), if what == MUSIC { 2 } else { 1 });
        }
    }
}

/// 16 bits.
fn save(path: &str, samples: &[f32], sides: u32) {
    let bytes = samples.len() as u32 * 2;
    let rate = RATE as u32;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((sides as u16).to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * sides * 2).to_le_bytes());
    out.extend((sides as u16 * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    out.extend(samples.iter().flat_map(|part| ((part * 32767.0) as i16).to_le_bytes()));
    std::fs::write(path, out).expect("it is written");
}
