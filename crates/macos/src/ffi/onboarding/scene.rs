//! The pixel-art scenes from the landing page, cropped for the onboarding's header band
//! at twice its size and built into the binary.

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSCompositingOperation, NSImage};
use objc2_foundation::{NSData, NSRect};

use super::ns_rect;
use crate::onboarding::art::Box2;

/// A scene the header band shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scene {
    /// Hills, a house, and wide sky.
    Meadow,
    /// The house and the tree, closer.
    Hill,
    /// A mountain lake with a canoe.
    Lake,
    /// A thin strip of the lake.
    LakeStrip,
    /// The house at dusk.
    Dusk,
}

impl Scene {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Meadow => include_bytes!("../../../assets/onboarding/meadow.webp"),
            Self::Hill => include_bytes!("../../../assets/onboarding/hill.webp"),
            Self::Lake => include_bytes!("../../../assets/onboarding/lake.webp"),
            Self::LakeStrip => include_bytes!("../../../assets/onboarding/lake-strip.webp"),
            Self::Dusk => include_bytes!("../../../assets/onboarding/dusk.webp"),
        }
    }
}

thread_local! {
    static IMAGES: RefCell<HashMap<Scene, Option<Retained<NSImage>>>> =
        RefCell::new(HashMap::new());
}

fn image(scene: Scene) -> Option<Retained<NSImage>> {
    IMAGES.with(|images| {
        images
            .borrow_mut()
            .entry(scene)
            .or_insert_with(|| {
                let data = NSData::with_bytes(scene.bytes());
                NSImage::initWithData(NSImage::alloc(), &data)
            })
            .clone()
    })
}

/// Draws `scene` filling `rect` at `alpha`, upright in a flipped view. Draws nothing when the
/// image does not decode; the band then shows the page's background.
pub(super) fn draw(scene: Scene, rect: Box2, alpha: f64) {
    let Some(image) = image(scene) else {
        return;
    };
    // SAFETY: called while a canvas draws, so a graphics context is current; a zero
    // source rectangle means the whole image, and no hints are passed.
    unsafe {
        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
            ns_rect(rect),
            NSRect::ZERO,
            NSCompositingOperation::SourceOver,
            alpha,
            true,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_decodes() {
        for scene in [
            Scene::Meadow,
            Scene::Hill,
            Scene::Lake,
            Scene::LakeStrip,
            Scene::Dusk,
        ] {
            let decoded = image(scene).is_some_and(|image| {
                let size = image.size();
                size.width > 0.0 && size.height > 0.0
            });
            assert!(decoded, "{scene:?}");
        }
    }
}
