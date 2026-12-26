mod archive;
mod errors;
mod manifest;

#[cfg(any(test, feature = "script-bench"))]
pub use archive::test_util::build_zip;
pub use errors::*;
pub use manifest::*;

use archive::{Archive, ArchiveError};

#[cfg(feature = "theming")]
use crate::theme::Theme;
use std::borrow::Cow;
use std::sync::Arc;

/// Which folders the files of an archive are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Folders {
    /// Those of version 1: `animations/`, `images/`.
    Long,
    /// Those of version 2, and of any after it: `a/`, `i/`.
    Short,
}

impl Folders {
    /// The one of the version a manifest names. Only the number before the first dot counts,
    /// and none, or what is no number, is version 1.
    fn of(version: Option<&str>) -> Self {
        let major = version.and_then(|version| version.split('.').next()?.parse().ok());
        match major {
            Some(2_u32..) => Self::Short,
            _ => Self::Long,
        }
    }
}

/// Whether there are shaders in a .lottie. No if it is none.
#[cfg(feature = "script-gpu")]
pub fn has_shaders(dotlottie: &[u8]) -> bool {
    Archive::has_any_in(dotlottie, "x/")
}

pub struct DotLottieManager {
    active_animation_id: Option<Box<str>>,
    manifest: Manifest,
    folders: Folders,
    archive: Arc<Archive>,
}

impl DotLottieManager {
    pub fn new(dotlottie: &[u8]) -> Result<Self, Error> {
        let archive = Archive::shared(dotlottie).map_err(|_| Error::ArchiveOpenError)?;

        let manifest = Self::read_file(&archive, "manifest.json")?;
        let manifest_str = std::str::from_utf8(&manifest).map_err(|_| Error::ReadContentError)?;
        let manifest = Manifest::from_json(manifest_str).ok_or(Error::ReadContentError)?;

        let id = Self::initial_animation(&manifest)?.map(Box::from);

        Ok(DotLottieManager {
            active_animation_id: id,
            folders: Folders::of(manifest.version.as_deref()),
            manifest,
            archive,
        })
    }

    /// The animation that starts with the file: the one it names, or else its first. None
    /// if what starts is a script alone, or if there are only scripts. A player without
    /// scripts plays the first animation of such a file.
    fn initial_animation(manifest: &Manifest) -> Result<Option<&str>, Error> {
        let initial = manifest.initial.as_ref();
        if let Some(id) = initial.and_then(|initial| initial.animation.as_deref()) {
            return Ok(Some(id));
        }
        let has_scripts = cfg!(feature = "script");
        let starts_script = has_scripts && initial.is_some_and(|initial| initial.script.is_some());
        let first = manifest.animations.first().map(|first| first.id.as_str());
        if starts_script {
            Ok(None)
        } else if first.is_some() {
            Ok(first)
        } else if has_scripts && manifest.scripts.as_ref().is_some_and(|all| !all.is_empty()) {
            Ok(None)
        } else {
            Err(Error::AnimationsNotFound)
        }
    }

    #[inline]
    pub fn get_active_animation(&self) -> Result<String, Error> {
        let id = self.active_animation_id();
        self.get_animation(id.ok_or(Error::AnimationsNotFound)?)
    }

    pub fn get_animation(&self, animation_id: &str) -> Result<String, Error> {
        let file_data = Self::read_animation(&self.archive, self.folders, animation_id)?;

        String::from_utf8(file_data.into_owned()).map_err(|_| Error::ReadContentError)
    }

    fn read_animation<'a>(
        archive: &'a Archive,
        folders: Folders,
        animation_id: &str,
    ) -> Result<Cow<'a, [u8]>, Error> {
        let folder = match folders {
            Folders::Short => "a",
            Folders::Long => "animations",
        };

        Self::read_file(archive, &format!("{folder}/{animation_id}.json"))
            .or_else(|_| Self::read_file(archive, &format!("{folder}/{animation_id}.lot")))
    }

    #[inline]
    #[cfg(feature = "state-machines")]
    pub fn get_state_machine(&self, state_machine_id: &str) -> Result<String, Error> {
        let path = format!("s/{state_machine_id}.json");
        let content = Self::read_file(&self.archive, &path)?;
        String::from_utf8(content.into_owned()).map_err(|_| Error::InvalidUtf8Error)
    }

    #[inline]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// The animation that starts with the file, or none if only a script does.
    #[inline]
    pub fn active_animation_id(&self) -> Option<&str> {
        self.active_animation_id.as_deref()
    }

    #[inline]
    pub fn assets(&self) -> AssetStore {
        AssetStore {
            archive: Arc::clone(&self.archive),
            folders: self.folders,
        }
    }

    #[inline]
    #[cfg(feature = "theming")]
    pub fn get_theme(&self, theme_id: &str) -> Result<Theme, Error> {
        let path = format!("t/{theme_id}.json");
        let content = Self::read_file(&self.archive, &path)?;
        let theme_str = std::str::from_utf8(&content).map_err(|_| Error::InvalidUtf8Error)?;
        theme_str
            .parse::<Theme>()
            .map_err(|_| Error::ReadContentError)
    }

    #[inline]
    fn read_file<'a>(archive: &'a Archive, path: &str) -> Result<Cow<'a, [u8]>, Error> {
        archive.by_name(path).map_err(|e| match e {
            ArchiveError::NotFound => Error::FileFindError,
            _ => Error::ReadContentError,
        })
    }
}

/// Cheap cloneable handle for resolving container assets from resolver closures.
#[derive(Clone)]
pub struct AssetStore {
    archive: Arc<Archive>,
    folders: Folders,
}

impl AssetStore {
    /// An animation of the container, by its id.
    #[cfg(feature = "script")]
    pub(crate) fn animation(&self, id: &str) -> Option<Vec<u8>> {
        DotLottieManager::read_animation(&self.archive, self.folders, id)
            .ok()
            .map(Cow::into_owned)
    }

    /// A script of the container, by its id.
    #[cfg(feature = "script")]
    pub(crate) fn script(&self, id: &str) -> Option<Cow<'_, [u8]>> {
        DotLottieManager::read_file(&self.archive, &format!("w/{id}.wasm")).ok()
    }

    /// Resolve a ThorVG resolver `src` to container bytes.
    /// Probes: exact key (slashes trimmed), conventional prefix + key,
    /// conventional prefix + basename.
    pub fn get(&self, src: &str) -> Option<Vec<u8>> {
        let key = src.trim_start_matches('/');
        if key.is_empty() {
            return None;
        }
        if let Ok(content) = self.archive.by_name(key) {
            return Some(content.into_owned());
        }
        // v2 containers spec images, fonts, and audio; v1 specs images only.
        let prefixes: &[&str] = if self.folders == Folders::Short {
            &["i/", "f/", "u/"]
        } else {
            &["images/"]
        };
        for prefix in prefixes {
            if let Ok(content) = self.archive.by_name(&format!("{prefix}{key}")) {
                return Some(content.into_owned());
            }
        }
        let base = key.rsplit('/').next().unwrap_or(key);
        if base != key {
            for prefix in prefixes {
                if let Ok(content) = self.archive.by_name(&format!("{prefix}{base}")) {
                    return Some(content.into_owned());
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Read;

    const IMAGE_LOTTIE: &[u8] = include_bytes!("../../assets/animations/dotlottie/v2/image.lottie");
    const FONT_LOTTIE: &[u8] =
        include_bytes!("../../assets/animations/dotlottie/v2/elapsed_time.lottie");

    #[test]
    fn asset_store_resolves_exact_key_after_slash_trim() {
        let manager = DotLottieManager::new(IMAGE_LOTTIE).expect("create manager");
        let store = manager.assets();
        let bytes = store.get("//images/image_0.png").expect("exact probe");
        assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']), "PNG magic");
    }

    #[test]
    fn asset_store_resolves_prefix_and_basename_probes() {
        let manager = DotLottieManager::new(IMAGE_LOTTIE).expect("create manager");
        let store = manager.assets();
        assert!(store.get("image_0.png").is_some(), "prefix+key probe");
        assert!(
            store.get("/wrong/dir/image_0.png").is_some(),
            "prefix+basename probe"
        );
        assert!(store.get("missing.png").is_none());
    }

    #[test]
    fn asset_store_resolves_fonts_by_verbatim_fpath() {
        let manager = DotLottieManager::new(FONT_LOTTIE).expect("create manager");
        let store = manager.assets();
        assert!(store.get("f/Bebas-Regular.ttf").is_some());
        assert!(
            store.get("/f/Bebas-Regular.ttf").is_some(),
            "leading slash trimmed"
        );
    }

    #[test]
    fn asset_store_is_send_and_sync() {
        fn assert_sync<T: Sync>() {}
        fn assert_send<T: Send>() {}
        assert_sync::<AssetStore>();
        assert_send::<AssetStore>();
    }

    #[test]
    fn test_dotlottie_manager_creation() {
        let file_path = format!(
            "{}{}",
            env!("CARGO_MANIFEST_DIR"),
            "/assets/animations/dotlottie/v1/emojis.lottie"
        );

        let mut buffer = Vec::new();
        File::open(&file_path)
            .expect("fixture must exist")
            .read_to_end(&mut buffer)
            .expect("fixture must be readable");

        let manager = DotLottieManager::new(&buffer).expect("manager creation");
        assert!(manager.active_animation_id().is_some());
        assert!(!manager.manifest().animations.is_empty());
    }

    #[test]
    fn managers_of_the_same_file_share_one_archive() {
        let first = DotLottieManager::new(IMAGE_LOTTIE).expect("create manager");
        let copy = IMAGE_LOTTIE.to_vec();
        let second = DotLottieManager::new(&copy).expect("create manager");
        let other = DotLottieManager::new(FONT_LOTTIE).expect("create manager");

        assert!(Arc::ptr_eq(&first.archive, &second.archive));
        assert!(!Arc::ptr_eq(&first.archive, &other.archive));
    }

    #[test]
    fn a_later_version_has_the_folders_of_version_2() {
        let file = |version: &str| {
            let manifest = format!(r#"{{{version}"animations":[{{"id":"x"}}]}}"#);
            build_zip(&[
                ("manifest.json", manifest.as_bytes(), false),
                ("a/x.json", b"short", false),
                ("animations/x.json", b"long", false),
                ("i/p.png", b"short", false),
                ("images/p.png", b"long", false),
            ])
        };
        for (version, wanted) in [
            (r#""version":"2","#, "short"),
            (r#""version":"2.0","#, "short"),
            (r#""version":"2.1.3","#, "short"),
            (r#""version":"3","#, "short"),
            (r#""version":2,"#, "short"),
            (r#""version":2.1,"#, "short"),
            (r#""version":"1","#, "long"),
            (r#""version":"1.0.0","#, "long"),
            (r#""version":1,"#, "long"),
            (r#""version":null,"#, "long"),
            (r#""version":"beta","#, "long"),
            ("", "long"),
        ] {
            let manager = DotLottieManager::new(&file(version)).expect(version);
            assert_eq!(manager.get_active_animation().unwrap(), wanted, "{version}");
            let image = manager.assets().get("p.png").expect(version);
            assert_eq!(image, wanted.as_bytes(), "{version}");
        }
    }

    #[test]
    fn shared_archive_is_freed_with_its_last_manager() {
        let first = DotLottieManager::new(IMAGE_LOTTIE).expect("create manager");
        let second = DotLottieManager::new(IMAGE_LOTTIE).expect("create manager");
        let archive = Arc::downgrade(&first.archive);

        drop(first);
        assert!(archive.upgrade().is_some(), "still held by the second");
        drop(second);
        assert!(archive.upgrade().is_none(), "nothing keeps it alive");

        let reloaded = DotLottieManager::new(IMAGE_LOTTIE).expect("create manager");
        assert!(reloaded.assets().get("image_0.png").is_some());
    }

    #[test]
    fn manager_is_sync() {
        fn assert_sync<T: Sync>() {}
        assert_sync::<DotLottieManager>();
    }

    // happy_birthday_audio.lottie ships 3 mp3s (223190, 95712, 9613 bytes).
    #[cfg(feature = "audio")]
    const AUDIO_LOTTIE: &[u8] =
        include_bytes!("../../assets/animations/dotlottie/v2/happy_birthday_audio.lottie");

    #[test]
    #[cfg(feature = "audio")]
    fn asset_store_resolves_audio_by_packaged_path() {
        let manager = DotLottieManager::new(AUDIO_LOTTIE).expect("create manager");
        let store = manager.assets();
        let json = manager.get_active_animation().expect("get animation");
        let parsed = crate::json::Value::parse(&json).expect("valid JSON");
        let sample = match parsed.get("assets") {
            Some(crate::json::Value::Array(items)) => items
                .iter()
                .filter_map(|i| i.str_field("p"))
                .find(|p| p.ends_with(".mp3"))
                .map(str::to_owned),
            _ => None,
        }
        .expect("audio asset present");
        // src shape ThorVG produces for u:"/u/" p:"<name>.mp3"
        let bytes = store.get(&format!("//u/{sample}")).expect("audio resolves");
        assert!(!bytes.is_empty());
    }

    #[test]
    #[cfg(feature = "audio")]
    fn test_dotlottie_json_excludes_audio_payload() {
        let manager = DotLottieManager::new(AUDIO_LOTTIE).expect("create manager");
        let json = manager.get_active_animation().expect("get animation");

        assert!(
            !json.contains("data:audio/"),
            "rendered JSON should not embed base64 audio"
        );
    }

    #[test]
    fn animation_json_returned_verbatim() {
        let manager = DotLottieManager::new(IMAGE_LOTTIE).expect("create manager");
        let json = manager.get_active_animation().expect("get animation");
        assert!(!json.contains("data:image/"), "no inlined images");
        assert!(
            json.contains("\"p\":\"image_0.png\""),
            "original asset path intact"
        );
    }
}
