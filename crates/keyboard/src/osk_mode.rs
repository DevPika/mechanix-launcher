//! What the keyboard does when a text field is focused, given whether a
//! physical keyboard is attached.
//!
//! Two constants set the behaviour; change them to taste:
//!
//! - [`OSK_MODE`]: [`OskMode::Auto`] follows the compositor's list of
//!   attached input devices (`mx_input_device_manager_v1`):
//!   the full keyboard with none attached, [`ATTACHED_OSK`] with one.
//!   [`OskMode::ForceEnabled`] always shows the full keyboard,
//!   [`OskMode::ForceDisabled`] never shows it for a field.
//! - [`ATTACHED_OSK`]: what `Auto` shows with a physical keyboard attached:
//!   [`AttachedOsk::SuggestionsBar`] (just the suggestion bar, and only
//!   while the field gets suggestions, so not for passwords, numbers, ...)
//!   or [`AttachedOsk::Hidden`] (nothing).
//!
//! The user's gestures override [`OSK_MODE`] until any input device is next
//! attached or detached (not just the first keyboard or the last: a
//! receiver or a second keyboard counts too), when it applies again: showing the keyboard
//! by hand (the nav's corner swipe) forces it on, and flicking it away while
//! a physical keyboard is attached forces it off. With none attached, a
//! flick only hides it until the field is tapped again, as it always has.
//!
//! Without the protocol (another compositor, an older one), no keyboard is
//! ever attached, and `Auto` is the full keyboard, as before.

use mecha_wayland::prelude::*;

use crate::protocol::input_method::InputMethodState;
use crate::visibility::KeyboardVisibilityExt;

/// How the keyboard answers a focused field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OskMode {
    /// The full keyboard without a physical one, [`ATTACHED_OSK`] with one.
    Auto,
    /// Always the full keyboard.
    ForceEnabled,
    /// Never shown for a field (the corner swipe still shows it, and forces
    /// it on).
    ForceDisabled,
}

/// What [`OskMode::Auto`] shows while a physical keyboard is attached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachedOsk {
    /// Only the suggestion bar, while the field gets suggestions.
    SuggestionsBar,
    /// Nothing.
    Hidden,
}

/// The configured mode, which applies until the user overrides it with a
/// gesture, and again after each physical keyboard attach or detach.
pub const OSK_MODE: OskMode = OskMode::Auto;

/// What [`OskMode::Auto`] shows with a physical keyboard attached.
pub const ATTACHED_OSK: AttachedOsk = AttachedOsk::SuggestionsBar;

/// How a shown keyboard looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    /// The keys, and the bars over them.
    Full,
    /// The suggestion bar only, and only while it shows.
    Compact,
}

/// The mode in force and what it depends on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OskModeState {
    pub(crate) configured: OskMode,
    pub(crate) attached_osk: AttachedOsk,
    /// The user's gesture, until the next attach or detach.
    pub(crate) user: Option<OskMode>,
    /// A physical keyboard is attached.
    pub(crate) attached: bool,
}
impl Resource for OskModeState {}

impl Default for OskModeState {
    fn default() -> Self {
        Self {
            configured: OSK_MODE,
            attached_osk: ATTACHED_OSK,
            user: None,
            attached: false,
        }
    }
}

impl OskModeState {
    /// The mode in force: the user's, else the configured one.
    pub(crate) fn mode(&self) -> OskMode {
        self.user.unwrap_or(self.configured)
    }

    /// What a focused field shows: `None` for nothing.
    pub(crate) fn field_presentation(&self) -> Option<Presentation> {
        match self.mode() {
            OskMode::ForceEnabled => Some(Presentation::Full),
            OskMode::ForceDisabled => None,
            OskMode::Auto if !self.attached => Some(Presentation::Full),
            OskMode::Auto => match self.attached_osk {
                AttachedOsk::SuggestionsBar => Some(Presentation::Compact),
                AttachedOsk::Hidden => None,
            },
        }
    }

    /// The user showed the keyboard by hand: force it on.
    pub(crate) fn user_shown(&mut self) {
        self.user = Some(OskMode::ForceEnabled);
    }

    /// The user flicked the keyboard away: with a physical keyboard
    /// attached, force it off. Without one, the next tap on the field
    /// brings it back, as ever.
    pub(crate) fn user_hid(&mut self) {
        if self.attached {
            self.user = Some(OskMode::ForceDisabled);
        }
    }

    /// A device was attached or detached: whether a keyboard is attached
    /// now, and the user's override dropped, whether or not a keyboard
    /// stays attached.
    pub(crate) fn devices_changed(&mut self, attached: bool) {
        self.attached = attached;
        self.user = None;
    }
}

/// What a focused field shows now: the full keyboard without the state (a
/// bare test app).
pub(crate) fn field_presentation(app: &App) -> Option<Presentation> {
    if app.has_resource::<OskModeState>() {
        app.resource::<OskModeState>().field_presentation()
    } else {
        Some(Presentation::Full)
    }
}

/// Follow the compositor's list: a device attached or detached drops the
/// user's override and, with a field focused, re-applies the mode to it.
/// The signal comes only for a real change, and once when the initial list
/// is complete, before any gesture can have set an override.
fn on_input_devices_changed(app: &mut App, _: &InputDevicesChanged) {
    let attached = {
        let devices = app.resource::<InputDevices>();
        devices.is_synced() && devices.has_keyboard()
    };
    app.resource_mut::<OskModeState>().devices_changed(attached);
    tracing::info!(
        attached,
        "input devices changed; osk mode back to the configured one"
    );
    let active =
        app.has_resource::<InputMethodState>() && app.resource::<InputMethodState>().current.active;
    if active {
        let p = field_presentation(app);
        app.present_keyboard(p);
    }
}

/// Follow the attached input devices. Needs [`InputDevicesModule`], which
/// binds the global if the compositor offers it.
pub(crate) fn install(app: &mut App) {
    app.add_module(InputDevicesModule);
    app.system(on_input_devices_changed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use OskMode::*;
    use Presentation::*;

    fn state(configured: OskMode, attached_osk: AttachedOsk, attached: bool) -> OskModeState {
        OskModeState {
            configured,
            attached_osk,
            attached,
            ..Default::default()
        }
    }

    #[test]
    fn the_mode_table() {
        for osk in [AttachedOsk::SuggestionsBar, AttachedOsk::Hidden] {
            let p = |mode, attached| state(mode, osk, attached).field_presentation();
            assert_eq!(p(ForceEnabled, false), Some(Full));
            assert_eq!(p(ForceEnabled, true), Some(Full));
            assert_eq!(p(ForceDisabled, false), None);
            assert_eq!(p(ForceDisabled, true), None);
            assert_eq!(p(Auto, false), Some(Full));
        }
        let auto = |osk| state(Auto, osk, true).field_presentation();
        assert_eq!(auto(AttachedOsk::SuggestionsBar), Some(Compact));
        assert_eq!(auto(AttachedOsk::Hidden), None);
    }

    #[test]
    fn the_shipped_default_is_auto() {
        let s = OskModeState::default();
        assert_eq!(s.mode(), OSK_MODE);
        assert_eq!(s.field_presentation(), Some(Full), "nothing attached");
    }

    #[test]
    fn gestures_override_until_the_next_attach_or_detach() {
        let mut s = state(Auto, AttachedOsk::SuggestionsBar, false);
        s.devices_changed(true);
        assert_eq!(s.field_presentation(), Some(Compact));
        s.user_shown();
        assert_eq!(s.field_presentation(), Some(Full));
        s.user_hid();
        assert_eq!(s.field_presentation(), None);
        s.devices_changed(false);
        assert_eq!(s.mode(), Auto, "dropped");
        assert_eq!(s.field_presentation(), Some(Full));
    }

    #[test]
    fn any_device_change_drops_the_override_while_a_keyboard_stays() {
        // A receiver listed as a keyboard stays attached throughout.
        let mut s = state(Auto, AttachedOsk::SuggestionsBar, true);
        s.user_shown();
        s.devices_changed(true);
        assert_eq!(s.mode(), Auto);
        assert_eq!(s.field_presentation(), Some(Compact));
    }

    #[test]
    fn a_flick_without_a_physical_keyboard_records_nothing() {
        let mut s = OskModeState::default();
        s.user_hid();
        assert_eq!(s.user, None);
    }

    #[test]
    fn without_the_state_a_field_gets_the_full_keyboard() {
        assert_eq!(field_presentation(&App::new()), Some(Full));
    }
}
