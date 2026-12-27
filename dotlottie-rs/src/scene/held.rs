use super::sprite::Lottie;
use super::{Refused, Scene};

pub(super) const MAX_HELD: usize = 1 << 28;
const POINT: usize = 16;
const DASH: usize = 4;
const LETTER: usize = 384;
const READ: usize = 4;

const TOO_MUCH_HELD: Refused =
    "more pictures, paths, texts and files than the 256 MiB that a script may have of them";

#[derive(Clone, Copy, Default)]
pub(super) struct Length {
    points: u32,
    most: u32,
    dashes: u32,
}

impl Length {
    fn bytes(&self) -> usize {
        POINT * self.most as usize + DASH * self.dashes as usize
    }
}

pub(super) fn bytes_of_text(len: usize) -> usize {
    LETTER.saturating_mul(len)
}

impl Lottie {
    pub(super) fn bytes(&self) -> usize {
        READ.saturating_mul(self.data.len())
            .saturating_add(self.images)
    }
}

impl Scene {
    #[inline(always)]
    pub(super) fn hold(&mut self, bytes: usize) -> Result<(), Refused> {
        let held = self.held.saturating_add(bytes);
        if held > MAX_HELD {
            return self.make_room(bytes);
        }
        self.held = held;

        Ok(())
    }

    #[cold]
    fn make_room(&mut self, bytes: usize) -> Result<(), Refused> {
        let most = MAX_HELD.checked_sub(bytes).ok_or(TOO_MUCH_HELD)?;
        self.held = self.count()?;
        if self.held > most {
            self.let_go();
            self.held = self.count()?;
        }
        if self.held > most {
            return Err(TOO_MUCH_HELD);
        }
        self.held += bytes;

        Ok(())
    }

    pub(super) fn count(&mut self) -> Result<usize, Refused> {
        let rows = self.texts.len() + self.pictures.len() + self.sprites.len();
        self.spend(self.lengths.len() + rows + self.files.len() + self.lotties.len())?;
        let paths = self.lengths.iter().map(Length::bytes);
        let texts = self.texts.iter().map(|text| text.bytes());
        let fonts = self.fonts.iter().map(|font| font.bytes);
        let files = self.files.iter().map(|file| file.bytes());
        let pictures = self.pictures.iter().map(|picture| picture.bytes());
        let lotties = self.lotties.iter().map(|lottie| lottie.data.len());
        let sprites = self.sprites.iter().filter(|sprite| !sprite.is_empty());
        let sprites = sprites.map(|sprite| {
            let filled = sprite.filled.as_ref().map_or(0, |filled| filled.bytes());
            let shown = self.lotties[usize::from(sprite.lottie)].bytes();
            shown.saturating_add(filled)
        });
        let all = paths.chain(texts).chain(fonts).chain(files);
        let all = all.chain(pictures).chain(lotties).chain(sprites);

        Ok(all.fold(0, usize::saturating_add))
    }

    pub(super) fn let_go(&mut self) {
        let mut are_shown = vec![false; self.files.len()];
        for file in self.pictures.iter().filter_map(|picture| picture.file) {
            are_shown[file] = true;
        }
        for (file, is_shown) in self.files.iter_mut().zip(are_shown) {
            if !is_shown {
                unsafe { file.end() };
            }
        }
    }

    #[inline(always)]
    pub(super) fn lengthen(
        &mut self,
        slot: usize,
        points: usize,
        is_more: bool,
    ) -> Result<(), Refused> {
        let length = &mut self.lengths[slot];
        let points = if is_more {
            points + length.points as usize
        } else {
            points
        };
        length.points = points as u32;
        if points as u32 > length.most {
            return self.lengthen_to(slot, points);
        }

        Ok(())
    }

    fn lengthen_to(&mut self, slot: usize, points: usize) -> Result<(), Refused> {
        let more = points - self.lengths[slot].most as usize;
        self.hold(POINT.saturating_mul(more))?;
        self.lengths[slot].most = points as u32;

        Ok(())
    }

    pub(super) fn lengthen_dashes(&mut self, slot: usize, len: usize) -> Result<(), Refused> {
        let more = len.saturating_sub(self.lengths[slot].dashes as usize);
        self.hold(DASH.saturating_mul(more))?;
        self.lengths[slot].dashes = len as u32;

        Ok(())
    }

    pub(super) fn lengthen_as(&mut self, slot: usize, from: usize) -> Result<(), Refused> {
        let Length { points, dashes, .. } = self.lengths[from];
        let length = Length {
            points,
            most: points,
            dashes,
        };
        self.hold(length.bytes())?;
        self.lengths[slot] = length;

        Ok(())
    }
}
