//! Where a frame of the engine's begins, for Anti-Lag 2, Reflex and frame generation ([`crate::render::reflex`]), and for a change of DLSS.
use larp_game::hooks::Hooks;

use crate::render::{antilag, dlss, reflex, streamline};

/// # Safety
/// See [`super::install`].
pub(super) unsafe fn install(base: usize, hooks: &Hooks) -> Result<(), String> {
    if !streamline::reflex_ready() && !dlss::there() && !antilag::there() {
        return Ok(());
    }
    // SAFETY: the caller's; both have these signatures.
    unsafe {
        if streamline::reflex_ready() || antilag::there() {
            let tick = super::known(hooks.ingame_tick, "the game's tick")?;
            super::before(base, &tick, reflex::tick as *const () as usize, &reflex::TICKS, "the game's tick")?;
        }
        if streamline::reflex_ready() || dlss::there() {
            let post = super::known(hooks.post_frame_token, "the render thread's beginning of a frame")?;
            super::before(base, &post, reflex::posted as *const () as usize, &reflex::POSTS, "the beginning of a frame")?;
        }
        Ok(())
    }
}
