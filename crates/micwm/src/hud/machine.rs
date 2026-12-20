//! Whether the strip is on screen.

use micwm_core::Modifiers;

/// What the machine reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The modifiers held now.
    Modifiers(Modifiers),
    /// A key no hotkey took went down.
    Key,
    /// A mouse button went down or the mouse was dragged.
    Pointer,
    /// The timer of this generation ended.
    Expired(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Armed(u64),
    Shown,
    Suppressed,
}

/// The state of the strip. Without a trigger it stays idle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    trigger: Option<Modifiers>,
    state: State,
    next: u64,
}

impl Default for Machine {
    fn default() -> Self {
        Self {
            trigger: None,
            state: State::Idle,
            next: 1,
        }
    }
}

impl Machine {
    /// The modifiers that call the strip up, if it is on.
    #[must_use]
    pub const fn trigger(&self) -> Option<Modifiers> {
        self.trigger
    }

    /// Changes the trigger and goes back to idle.
    pub const fn set_trigger(&mut self, trigger: Option<Modifiers>) {
        self.trigger = trigger;
        self.state = State::Idle;
    }

    /// Whether the strip belongs on screen.
    #[must_use]
    pub fn is_shown(&self) -> bool {
        self.state == State::Shown
    }

    /// Takes an event in. Returns a generation when a timer has to start; its end
    /// comes back as [`Event::Expired`] with that generation.
    pub fn feed(&mut self, event: Event) -> Option<u64> {
        let trigger = self.trigger?;
        match event {
            Event::Modifiers(held) => self.modifiers(held, trigger),
            Event::Key | Event::Pointer => {
                self.interrupt();
                None
            }
            Event::Expired(generation) => {
                if self.state == State::Armed(generation) {
                    self.state = State::Shown;
                }
                None
            }
        }
    }

    /// The modifiers held changed: release goes idle, exactly the trigger arms.
    fn modifiers(&mut self, held: Modifiers, trigger: Modifiers) -> Option<u64> {
        if !held.includes(trigger) {
            self.state = State::Idle;
            return None;
        }
        if self.state != State::Idle || held != trigger {
            return None;
        }
        let generation = self.next;
        self.next = generation.wrapping_add(1).max(1);
        self.state = State::Armed(generation);
        Some(generation)
    }

    /// A key or the pointer: the strip stays away until the modifiers are released.
    fn interrupt(&mut self) {
        match self.state {
            State::Armed(_) | State::Shown => self.state = State::Suppressed,
            State::Idle | State::Suppressed => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use micwm_core::Modifier;
    use proptest::collection::vec;
    use proptest::prelude::*;

    use super::*;

    const ALT: Modifiers = Modifiers::NONE.with(Modifier::Alt);
    const ALT_SHIFT: Modifiers = ALT.with(Modifier::Shift);
    const SHIFT: Modifiers = Modifiers::NONE.with(Modifier::Shift);

    /// A machine whose trigger is `alt`.
    fn machine() -> Machine {
        let mut machine = Machine::default();
        machine.set_trigger(Some(ALT));
        machine
    }

    /// A machine armed by holding `alt`, and the generation of its timer.
    fn armed() -> (Machine, u64) {
        let mut machine = machine();
        let generation = machine.feed(Event::Modifiers(ALT)).expect("a timer");
        (machine, generation)
    }

    /// A machine showing the strip.
    fn shown() -> Machine {
        let (mut machine, generation) = armed();
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(machine.is_shown());
        machine
    }

    #[test]
    fn without_a_trigger_nothing_happens() {
        let mut machine = Machine::default();
        assert_eq!(machine.trigger(), None);
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert_eq!(machine.feed(Event::Expired(1)), None);
        assert_eq!(machine.feed(Event::Key), None);
        assert_eq!(machine.feed(Event::Pointer), None);
        assert!(!machine.is_shown());
        assert_eq!(machine, Machine::default());
    }

    #[test]
    fn holding_the_trigger_arms_and_the_timer_shows() {
        let mut machine = machine();
        assert_eq!(machine.trigger(), Some(ALT));
        let generation = machine.feed(Event::Modifiers(ALT)).expect("a timer");
        assert!(!machine.is_shown());
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(machine.is_shown());
    }

    #[test]
    fn holding_on_starts_no_second_timer() {
        let (mut machine, generation) = armed();
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(machine.is_shown());
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(machine.is_shown());
    }

    #[test]
    fn a_stale_timer_is_ignored() {
        let (mut machine, first) = armed();
        assert_eq!(machine.feed(Event::Modifiers(Modifiers::NONE)), None);
        let second = machine.feed(Event::Modifiers(ALT)).expect("a timer");
        assert_ne!(first, second);
        assert_eq!(machine.feed(Event::Expired(first)), None);
        assert!(!machine.is_shown());
        assert_eq!(machine.feed(Event::Expired(second)), None);
        assert!(machine.is_shown());
    }

    #[test]
    fn a_timer_ending_after_release_does_not_show() {
        let (mut machine, generation) = armed();
        machine.feed(Event::Modifiers(Modifiers::NONE));
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn a_key_while_armed_suppresses_until_release() {
        let (mut machine, generation) = armed();
        assert_eq!(machine.feed(Event::Key), None);
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(!machine.is_shown());

        machine.feed(Event::Modifiers(Modifiers::NONE));
        let again = machine.feed(Event::Modifiers(ALT)).expect("a timer");
        machine.feed(Event::Expired(again));
        assert!(machine.is_shown());
    }

    #[test]
    fn modifier_changes_with_the_trigger_held_stay_suppressed() {
        let (mut machine, _) = armed();
        machine.feed(Event::Key);
        assert_eq!(machine.feed(Event::Modifiers(ALT_SHIFT)), None);
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert_eq!(machine.feed(Event::Expired(2)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn a_pointer_while_armed_suppresses() {
        let (mut machine, generation) = armed();
        assert_eq!(machine.feed(Event::Pointer), None);
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn a_pointer_while_shown_hides() {
        let mut machine = shown();
        assert_eq!(machine.feed(Event::Pointer), None);
        assert!(!machine.is_shown());
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn a_key_while_shown_hides() {
        let mut machine = shown();
        assert_eq!(machine.feed(Event::Key), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn an_extra_modifier_keeps_the_strip() {
        let mut machine = shown();
        assert_eq!(machine.feed(Event::Modifiers(ALT_SHIFT)), None);
        assert!(machine.is_shown());
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert!(machine.is_shown());
    }

    #[test]
    fn an_extra_modifier_while_armed_keeps_the_timer() {
        let (mut machine, generation) = armed();
        assert_eq!(machine.feed(Event::Modifiers(ALT_SHIFT)), None);
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(machine.is_shown());
    }

    #[test]
    fn an_extra_modifier_from_the_start_does_not_arm() {
        let mut machine = machine();
        assert_eq!(machine.feed(Event::Modifiers(ALT_SHIFT)), None);
        assert_eq!(machine.feed(Event::Expired(1)), None);
        assert!(!machine.is_shown());
        // Still idle: dropping the extra one leaves exactly the trigger, which arms.
        assert!(machine.feed(Event::Modifiers(ALT)).is_some());
    }

    #[test]
    fn another_modifier_alone_does_not_arm() {
        let mut machine = machine();
        assert_eq!(machine.feed(Event::Modifiers(SHIFT)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn releasing_hides() {
        let mut machine = shown();
        assert_eq!(machine.feed(Event::Modifiers(Modifiers::NONE)), None);
        assert!(!machine.is_shown());

        let mut machine = shown();
        machine.feed(Event::Modifiers(ALT_SHIFT));
        assert_eq!(machine.feed(Event::Modifiers(SHIFT)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn a_key_while_idle_changes_nothing() {
        let mut machine = machine();
        let before = machine.clone();
        assert_eq!(machine.feed(Event::Key), None);
        assert_eq!(machine.feed(Event::Pointer), None);
        assert_eq!(machine.feed(Event::Expired(1)), None);
        assert_eq!(machine, before);
        assert!(machine.feed(Event::Modifiers(ALT)).is_some());
    }

    #[test]
    fn set_trigger_resets() {
        let mut machine = shown();
        machine.set_trigger(Some(ALT_SHIFT));
        assert_eq!(machine.trigger(), Some(ALT_SHIFT));
        assert!(!machine.is_shown());
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert!(machine.feed(Event::Modifiers(ALT_SHIFT)).is_some());

        let (mut machine, generation) = armed();
        machine.set_trigger(None);
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn the_generation_never_wraps_to_one_already_out() {
        let mut machine = machine();
        machine.next = u64::MAX;
        assert_eq!(machine.feed(Event::Modifiers(ALT)), Some(u64::MAX));
        machine.feed(Event::Modifiers(Modifiers::NONE));
        assert_eq!(machine.feed(Event::Modifiers(ALT)), Some(1));
    }

    fn modifiers() -> impl Strategy<Value = Modifiers> {
        any::<[bool; 4]>().prop_map(|held| {
            let mut modifiers = Modifiers::NONE;
            for (modifier, held) in Modifier::ALL.into_iter().zip(held) {
                if held {
                    modifiers = modifiers.with(modifier);
                }
            }
            modifiers
        })
    }

    fn event() -> impl Strategy<Value = Event> {
        prop_oneof![
            modifiers().prop_map(Event::Modifiers),
            Just(Event::Key),
            Just(Event::Pointer),
            (0..5_u64).prop_map(Event::Expired),
        ]
    }

    proptest! {
        #[test]
        fn releasing_the_trigger_always_ends_idle(events in vec(event(), 0..40)) {
            let mut machine = machine();
            for event in events {
                machine.feed(event);
            }
            machine.feed(Event::Modifiers(Modifiers::NONE));
            prop_assert!(!machine.is_shown());
            prop_assert!(machine.feed(Event::Modifiers(ALT)).is_some());
        }

        #[test]
        fn the_strip_shows_only_with_the_trigger_held(events in vec(event(), 0..40)) {
            let mut machine = machine();
            let mut held = Modifiers::NONE;
            for event in events {
                if let Event::Modifiers(now) = event {
                    held = now;
                }
                machine.feed(event);
                prop_assert!(!machine.is_shown() || held.includes(ALT));
            }
        }
    }
}
