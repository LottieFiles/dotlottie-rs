//! Puts a script, with what it draws and plays, into one .lottie file.
//!
//! ```text
//! dotlottie-pack game.wasm -o game.lottie --stage 600x600 sounds/catch.mp3 Inter-Bold.ttf
//! dotlottie-pack reel.wasm -o reel.lottie --into emojis.lottie
//! dotlottie-pack game.wasm -o game.lottie art/stage.json art/hero.json sounds/*.mp3
//! ```

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const USAGE: &str = "\
usage: dotlottie-pack <script.wasm> -o <out.lottie> [options] [assets...]

  --stage <W>x<H>     the size of the stage of a file made from nothing (default 512x512)
  --into <in.lottie>  add the script to this .lottie instead, keeping all it holds
  --id <name>         the script's id (default: its file name)
  assets              images, sounds and fonts the script loads by file name, and
                      Lottie animations (.json) it loads by their names without
                      the extension; one named stage.json is the stage
";

struct Options {
    script: PathBuf,
    out: PathBuf,
    stage: (u32, u32),
    into: Option<PathBuf>,
    id: Option<String>,
    assets: Vec<PathBuf>,
}

fn parse() -> Result<Options, String> {
    let mut args = std::env::args().skip(1);
    let (mut script, mut out, mut into, mut id) = (None, None, None, None);
    let (mut stage, mut assets) = ((512, 512), Vec::new());
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "-o" | "--out" => out = Some(PathBuf::from(value()?)),
            "--into" => into = Some(PathBuf::from(value()?)),
            "--id" => id = Some(value()?),
            "--stage" => {
                let value = value()?;
                stage = value
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .filter(|&(w, h)| w > 0 && h > 0)
                    .ok_or(format!("{value} is not a size like 600x400"))?;
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}")),
            _ if script.is_none() => script = Some(PathBuf::from(arg)),
            _ => assets.push(PathBuf::from(arg)),
        }
    }
    Ok(Options {
        script: script.ok_or("no script given")?,
        out: out.ok_or("no output given: -o <out.lottie>")?,
        stage,
        into,
        id,
        assets,
    })
}

fn name_of(path: &Path) -> Result<&str, String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or(format!("{} has no usable file name", path.display()))
}

/// The folder of a .lottie an asset belongs in.
fn folder_of(path: &Path) -> Result<&'static str, String> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" => Ok("i"),
        "mp3" | "wav" | "ogg" | "flac" | "m4a" => Ok("u"),
        "ttf" | "otf" => Ok("f"),
        "json" => Ok("a"),
        _ => Err(format!(
            "{}: not an image, a sound, a font or an animation",
            path.display()
        )),
    }
}

/// The ids of the animations among the assets: their file names without `.json`.
fn animations_of(assets: &[PathBuf]) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    for asset in assets {
        if folder_of(asset)? == "a" {
            ids.push(name_of(&asset.with_extension(""))?.to_owned());
        }
    }
    Ok(ids)
}

fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Adds the script to a manifest, which is one JSON object.
fn with_script(manifest: &str, id: &str) -> Result<String, String> {
    if manifest.contains("\"scripts\"") {
        return Err("the .lottie already has scripts".into());
    }
    let body = manifest
        .trim()
        .strip_suffix('}')
        .ok_or("the manifest is not a JSON object")?;
    let id = quoted(id);
    let mut out = format!("{body},\"scripts\":[{{\"id\":{id}}}]");
    match out.find("\"initial\"") {
        Some(at) => {
            let open = at
                + out[at..]
                    .find('{')
                    .ok_or("the manifest's initial is not an object")?;
            let empty = out[open + 1..].trim_start().starts_with('}');
            let comma = if empty { "" } else { "," };
            out.insert_str(open + 1, &format!("\"script\":{id}{comma}"));
        }
        None => out.push_str(&format!(",\"initial\":{{\"script\":{id}}}")),
    }
    out.push('}');
    Ok(out)
}

fn run() -> Result<(PathBuf, usize), String> {
    let options = parse()?;
    let read = |path: &Path| fs::read(path).map_err(|error| format!("{}: {error}", path.display()));
    let wasm = read(&options.script)?;
    if !wasm.starts_with(b"\0asm") {
        return Err(format!(
            "{} is not a WebAssembly module",
            options.script.display()
        ));
    }
    let id = match &options.id {
        Some(id) => id.clone(),
        None => name_of(&options.script.with_extension(""))?.to_owned(),
    };

    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let packed = SimpleFileOptions::default();
    let failed = |error: zip::result::ZipError| error.to_string();
    let add = |zip: &mut ZipWriter<_>, name: String, data: &[u8]| -> Result<(), String> {
        zip.start_file(name, packed).map_err(failed)?;
        zip.write_all(data).map_err(|error| error.to_string())
    };

    match &options.into {
        Some(source) => {
            let mut archive = ZipArchive::new(Cursor::new(read(source)?)).map_err(failed)?;
            for index in 0..archive.len() {
                let mut entry = archive.by_index(index).map_err(failed)?;
                if entry.is_dir() {
                    continue;
                }
                let name = entry.name().map_err(failed)?.into_owned();
                let mut data = Vec::new();
                entry
                    .read_to_end(&mut data)
                    .map_err(|error| error.to_string())?;
                if name == "manifest.json" {
                    let manifest = String::from_utf8(data).map_err(|error| error.to_string())?;
                    data = with_script(&manifest, &id)?.into_bytes();
                }
                add(&mut zip, name, &data)?;
            }
        }
        None => {
            let mut animations = String::from(r#"{"id":"stage"}"#);
            for name in &animations_of(&options.assets)? {
                if name != "stage" {
                    animations.push_str(&format!(r#",{{"id":{}}}"#, quoted(name)));
                }
            }
            let manifest = with_script(
                &format!(
                    r#"{{"version":"2","generator":"dotlottie-pack","animations":[{animations}]}}"#
                ),
                &id,
            )?;
            add(&mut zip, "manifest.json".into(), manifest.as_bytes())?;
            if !animations_of(&options.assets)?.iter().any(|name| name == "stage") {
                let (width, height) = options.stage;
                let stage = format!(
                    r#"{{"v":"5.7.0","fr":60,"ip":0,"op":60,"w":{width},"h":{height},"layers":[]}}"#
                );
                add(&mut zip, "a/stage.json".into(), stage.as_bytes())?;
            }
        }
    }
    if options.into.is_some() && !animations_of(&options.assets)?.is_empty() {
        return Err("animations join a new file only: leave out --into".into());
    }
    add(&mut zip, format!("w/{id}.wasm"), &wasm)?;
    for asset in &options.assets {
        let name = format!("{}/{}", folder_of(asset)?, name_of(asset)?);
        add(&mut zip, name, &read(asset)?)?;
    }

    let bytes = zip.finish().map_err(failed)?.into_inner();
    fs::write(&options.out, &bytes)
        .map_err(|error| format!("{}: {error}", options.out.display()))?;
    Ok((options.out, bytes.len()))
}

fn main() -> ExitCode {
    match run() {
        Ok((out, size)) => {
            println!("{} ({size} bytes)", out.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("dotlottie-pack: {error}\n\n{USAGE}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::with_script;

    #[test]
    fn a_script_joins_a_manifest() {
        assert_eq!(
            with_script(r#"{"version":"2","animations":[{"id":"a"}]}"#, "game").unwrap(),
            r#"{"version":"2","animations":[{"id":"a"}],"scripts":[{"id":"game"}],"initial":{"script":"game"}}"#
        );
        assert_eq!(
            with_script(r#"{"version":"2","initial":{"animation":"a"}}"#, "g").unwrap(),
            r#"{"version":"2","initial":{"script":"g","animation":"a"},"scripts":[{"id":"g"}]}"#
        );
        assert_eq!(
            with_script(r#"{"initial":{}}"#, "g").unwrap(),
            r#"{"initial":{"script":"g"},"scripts":[{"id":"g"}]}"#
        );
        assert!(with_script(r#"{"scripts":[]}"#, "g").is_err());
    }
}
