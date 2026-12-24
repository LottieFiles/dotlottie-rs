//! Packs a `.lottie` as small as it gets. It takes a while longer than `zip`, and saves some
//! twentieth part of a script.

use std::{fs, fs::File, io::Write, path::Path};

use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

/// Rounds of looking for shorter ways to say the same.
const ROUNDS: i64 = 30;

fn add(zip: &mut ZipWriter<File>, folder: &Path, within: &str) {
    let mut files: Vec<_> = fs::read_dir(folder).expect("the folder is there").map(|file| file.expect("it can be read").path()).collect();
    // The same files give the same bytes.
    files.sort();
    for path in files {
        let name = format!("{within}{}", path.file_name().expect("it has a name").to_string_lossy());
        if path.is_dir() {
            add(zip, &path, &format!("{name}/"));
            continue;
        }
        let options = SimpleFileOptions::default();
        // A picture is as small as it gets.
        let options = if name.ends_with(".webp") {
            options.compression_method(CompressionMethod::Stored)
        } else {
            options.compression_method(CompressionMethod::Deflated).compression_level(Some(ROUNDS))
        };
        zip.start_file(name, options).expect("it takes a file");
        zip.write_all(&fs::read(&path).expect("it can be read")).expect("it is written");
    }
}

pub fn all(folder: &str, out: &str) {
    let mut zip = ZipWriter::new(File::create(out).expect("it can be written"));
    add(&mut zip, Path::new(folder), "");
    let len = zip.finish().expect("it is written").metadata().expect("it is there").len();
    println!("{out}: {len} bytes");
}
