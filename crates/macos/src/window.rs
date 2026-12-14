//! Reading and writing one window through its Accessibility element.
//!
//! Everything here messages the owning app and so runs on that app's thread.

use micwm_core::{NativeState, Rect};

use crate::ax_error::{AxError, AxFailure, AxResult};
use crate::classify::{AxAttributes, Button};
use crate::ffi::ax::Element;
use crate::ffi::cg;
use crate::geometry::{FloatRect, round_rect};
use crate::names;

fn button(window: &Element, attribute: &'static str) -> AxResult<Button> {
    let Some(button) = window.element(attribute)? else {
        return Ok(Button::Absent);
    };
    if button.boolean(names::ENABLED)? == Some(true) {
        Ok(Button::Enabled)
    } else {
        Ok(Button::Disabled)
    }
}

/// Reads what classification needs.
pub fn read_attributes(window: &Element, id: u32, bundle_id: &str) -> AxResult<AxAttributes> {
    Ok(AxAttributes {
        bundle_id: bundle_id.to_owned(),
        role: window.string(names::ROLE)?,
        subrole: window.string(names::SUBROLE)?,
        identifier: window.string(names::IDENTIFIER)?,
        close_button: button(window, names::CLOSE_BUTTON)?,
        fullscreen_button: button(window, names::FULLSCREEN_BUTTON)?,
        minimize_button: button(window, names::MINIMIZE_BUTTON)?,
        zoom_button: button(window, names::ZOOM_BUTTON)?,
        layer: cg::window_layer(id),
    })
}

/// Reads the frame, rounded to whole points.
pub fn read_frame(window: &Element) -> AxResult<Rect> {
    let unsupported = AxError::Failed(AxFailure::Unsupported);
    let (x, y) = window.point(names::POSITION)?.ok_or(unsupported)?;
    let (w, h) = window.size(names::SIZE)?.ok_or(unsupported)?;
    Ok(round_rect(FloatRect { x, y, w, h }))
}

/// Reads whether the window is minimized or in native fullscreen.
pub fn read_native(window: &Element) -> AxResult<NativeState> {
    if window.boolean(names::MINIMIZED)? == Some(true) {
        return Ok(NativeState::Minimized);
    }
    if window.boolean(names::FULLSCREEN)? == Some(true) {
        return Ok(NativeState::Fullscreen);
    }
    Ok(NativeState::Normal)
}

/// Whether a failed step of a frame write makes the remaining steps pointless.
fn is_fatal(error: AxError) -> bool {
    match error {
        AxError::TimedOut | AxError::Failed(AxFailure::InvalidElement | AxFailure::ApiDisabled) => {
            true
        }
        AxError::Failed(AxFailure::Unsupported | AxFailure::Other(_)) => false,
    }
}

fn tolerate(result: AxResult<()>) -> AxResult<()> {
    match result {
        Err(error) if is_fatal(error) => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

/// Writes a frame as size, position, size.
///
/// The first size lets the window fit where it is going (macOS clamps a window that
/// would leave its screen); the second corrects a size that was clamped before the
/// move. A window that refuses one step (a fixed size, say) still gets the others.
pub fn write_frame(window: &Element, frame: Rect) -> AxResult<()> {
    let (x, y) = (f64::from(frame.x), f64::from(frame.y));
    let (w, h) = (f64::from(frame.w), f64::from(frame.h));
    tolerate(window.set_size(names::SIZE, w, h))?;
    tolerate(window.set_point(names::POSITION, x, y))?;
    tolerate(window.set_size(names::SIZE, w, h))
}

/// Makes the window its app's main window and raises it.
pub fn raise(window: &Element) -> AxResult<()> {
    tolerate(window.set_boolean(names::MAIN, true))?;
    tolerate(window.perform(names::RAISE))
}

/// Presses the close button.
pub fn close(window: &Element) -> AxResult<()> {
    let Some(button) = window.element(names::CLOSE_BUTTON)? else {
        return Err(AxError::Failed(AxFailure::Unsupported));
    };
    button.perform(names::PRESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeout_or_a_dead_element_stops_a_frame_write() {
        assert_eq!(tolerate(Err(AxError::TimedOut)), Err(AxError::TimedOut));
        let gone = AxError::Failed(AxFailure::InvalidElement);
        assert_eq!(tolerate(Err(gone)), Err(gone));
        let disabled = AxError::Failed(AxFailure::ApiDisabled);
        assert_eq!(tolerate(Err(disabled)), Err(disabled));
    }

    #[test]
    fn a_refused_step_does_not_stop_a_frame_write() {
        assert_eq!(tolerate(Ok(())), Ok(()));
        assert_eq!(
            tolerate(Err(AxError::Failed(AxFailure::Unsupported))),
            Ok(())
        );
        assert_eq!(
            tolerate(Err(AxError::Failed(AxFailure::Other(-25200)))),
            Ok(())
        );
    }
}
