//! Where what is not in an animation itself comes from: the `.lottie` it is in, or the
//! app.

use std::rc::Rc;

#[cfg(feature = "dotlottie")]
use crate::dotlottie::AssetStore;
use crate::renderer::AssetResolver;

/// User-provided resolver for assets outside the dotLottie container.
pub(crate) type UserAssetResolver = Rc<dyn Fn(&str) -> Option<Vec<u8>>>;

#[derive(Clone, Default)]
pub(crate) struct Assets {
    #[cfg(feature = "dotlottie")]
    pub(crate) container: Option<AssetStore>,
    pub(crate) user: Option<UserAssetResolver>,
}

impl Assets {
    /// A picture, a font or the like, by the name it is asked for.
    pub(crate) fn get(&self, src: &str) -> Option<Vec<u8>> {
        #[cfg(feature = "dotlottie")]
        if let Some(bytes) = self.container.as_ref().and_then(|store| store.get(src)) {
            return Some(bytes);
        }
        self.user.as_ref().and_then(|resolver| resolver(src))
    }

    /// An animation, by its id in the `.lottie`, or else by what the app knows it as.
    #[cfg(feature = "script")]
    pub(crate) fn animation(&self, id: &str) -> Option<Vec<u8>> {
        #[cfg(feature = "dotlottie")]
        if let Some(bytes) = self
            .container
            .as_ref()
            .and_then(|store| store.animation(id))
        {
            return Some(bytes);
        }
        self.user.as_ref().and_then(|resolver| resolver(id))
    }

    /// The same, for ThorVG to ask. `None` if there is nowhere to look.
    pub(crate) fn resolver(self) -> Option<AssetResolver> {
        #[cfg(feature = "dotlottie")]
        let has_container = self.container.is_some();
        #[cfg(not(feature = "dotlottie"))]
        let has_container = false;

        (has_container || self.user.is_some())
            .then(|| Box::new(move |src: &str| self.get(src)) as AssetResolver)
    }
}
