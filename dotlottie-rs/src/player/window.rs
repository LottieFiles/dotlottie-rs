use super::*;

const MAX_LOST: u32 = 3;
const IS_FINE: f32 = 60_000.0;
const REST: f32 = 1000.0;

#[derive(Default)]
pub(super) struct Losses {
    pub(super) count: u32,
    since: f32,
    is_away: bool,
}

impl Losses {
    #[cfg(feature = "experimental-scripting")]
    pub(super) fn are_too_many(&self) -> bool {
        self.count >= MAX_LOST
    }
}

impl Player {
    pub(super) fn recover(&mut self, dt: f32) -> bool {
        self.losses.since += dt;
        let Losses {
            count,
            since,
            is_away,
        } = self.losses;
        if !self.renderer.is_lost() {
            if since > IS_FINE {
                self.losses.count = 0;
            }
            return true;
        }
        if since < REST && (is_away || count >= MAX_LOST) {
            return false;
        }
        self.losses.since = 0.0;

        #[cfg(feature = "experimental-scripting")]
        let had_script = self.is_script_running();
        #[cfg(feature = "experimental-scripting")]
        let scripting = &mut self.scripting;
        let mut is_gone = false;
        let renewed = self.renderer.renew(&mut || {
            is_gone = true;
            #[cfg(feature = "experimental-scripting")]
            scripting.let_go();
        });
        self.losses.is_away = !is_gone;
        if !is_gone {
            return false;
        }
        self.losses.count += 1;
        if renewed.is_ok() {
            #[cfg(feature = "audio")]
            self.attach_audio_resolver();
            if let State::Tweening { tween, .. } = &self.state {
                let _ = self.renderer.set_frame(tween.from);
                let _ = self.renderer.tween_to(tween.to);
            }
        }
        #[cfg(feature = "experimental-scripting")]
        if had_script {
            self.restart_script();
        }

        true
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(crate) fn lose_gpu(&mut self) {
        crate::webgpu::native::bench::lose(unsafe { &*self.renderer.wg_device().cast() });
    }
}
