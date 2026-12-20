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
    /// The trigger went down together with another modifier, as at the start of a
    /// chord like `alt-shift-t`: no timer yet, and a key or the pointer now means
    /// the hold was never for the strip.
    Chorded,
    /// Waiting for the timer of this generation before showing.
    Armed(u64),
    /// On screen; the timer of this generation asks whether it still belongs there.
    Shown(u64),
    /// A key or the pointer got in the way: nothing shows until the trigger is
    /// released.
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
    pub const fn is_shown(&self) -> bool {
        match self.state {
            State::Shown(_) => true,
            State::Idle | State::Chorded | State::Armed(_) | State::Suppressed => false,
        }
    }

    /// Whether the end of the timer of `generation` still means something: it is the
    /// wait before the strip shows, or the check of a strip on screen. The end of any
    /// other timer changes nothing.
    #[must_use]
    pub const fn awaits(&self, generation: u64) -> bool {
        match self.state {
            State::Armed(current) | State::Shown(current) => current == generation,
            State::Idle | State::Chorded | State::Suppressed => false,
        }
    }

    /// Takes an event in. Returns a generation when a timer has to start; its end
    /// comes back as [`Event::Expired`] with that generation.
    ///
    /// Two kinds of timer share the generations, so one can never pass for the other:
    /// the wait before the strip shows, and, while it shows, one check after another.
    /// The end of a check leaves the strip up and starts the next check; what the
    /// check is for (asking the keyboard what is really held, and feeding that in
    /// first) is the caller's part.
    pub fn feed(&mut self, event: Event) -> Option<u64> {
        let trigger = self.trigger?;
        match event {
            Event::Modifiers(held) => self.modifiers(held, trigger),
            Event::Key | Event::Pointer => {
                self.interrupt();
                None
            }
            Event::Expired(generation) => self.expired(generation),
        }
    }

    /// A timer ended. The current one shows the strip, or keeps it, and starts a
    /// check; any other is stale.
    fn expired(&mut self, generation: u64) -> Option<u64> {
        if !self.awaits(generation) {
            return None;
        }
        let check = self.generation();
        self.state = State::Shown(check);
        Some(check)
    }

    /// A generation no timer still running has.
    fn generation(&mut self) -> u64 {
        let generation = self.next;
        self.next = generation.wrapping_add(1).max(1);
        generation
    }

    /// The modifiers held changed: release goes idle, exactly the trigger arms, and
    /// the trigger with more, from idle, is the start of a chord.
    fn modifiers(&mut self, held: Modifiers, trigger: Modifiers) -> Option<u64> {
        if !held.includes(trigger) {
            self.state = State::Idle;
            return None;
        }
        match self.state {
            State::Idle | State::Chorded => {}
            State::Armed(_) | State::Shown(_) | State::Suppressed => return None,
        }
        if held != trigger {
            self.state = State::Chorded;
            return None;
        }
        let generation = self.generation();
        self.state = State::Armed(generation);
        Some(generation)
    }

    /// A key or the pointer: the strip stays away until the modifiers are released.
    fn interrupt(&mut self) {
        match self.state {
            State::Chorded | State::Armed(_) | State::Shown(_) => self.state = State::Suppressed,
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
    use crate::hud::strategies::modifiers;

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

    /// A machine showing the strip, and the generation of its check.
    fn checked() -> (Machine, u64) {
        let (mut machine, generation) = armed();
        let check = machine.feed(Event::Expired(generation)).expect("a check");
        assert!(machine.is_shown());
        (machine, check)
    }

    /// A machine showing the strip.
    fn shown() -> Machine {
        checked().0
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
        assert!(machine.awaits(generation));
        let check = machine.feed(Event::Expired(generation)).expect("a check");
        assert_ne!(check, generation);
        assert!(machine.is_shown());
        assert!(machine.awaits(check));
        assert!(!machine.awaits(generation));
    }

    #[test]
    fn holding_on_starts_no_second_timer() {
        let (mut machine, generation) = armed();
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert!(machine.feed(Event::Expired(generation)).is_some());
        assert!(machine.is_shown());
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
        assert_eq!(machine.feed(Event::Expired(generation)), None);
        assert!(machine.is_shown());
    }

    #[test]
    fn each_check_of_a_shown_strip_starts_the_next() {
        let (mut machine, first) = checked();
        let second = machine.feed(Event::Expired(first)).expect("a check");
        assert_ne!(first, second);
        assert!(machine.is_shown());
        assert_eq!(machine.feed(Event::Expired(first)), None, "stale");
        let third = machine.feed(Event::Expired(second)).expect("a check");
        assert_ne!(second, third);
        assert!(machine.is_shown());
    }

    #[test]
    fn a_check_of_a_strip_that_is_gone_does_nothing() {
        let (mut machine, check) = checked();
        machine.feed(Event::Modifiers(Modifiers::NONE));
        assert!(!machine.awaits(check));
        assert_eq!(machine.feed(Event::Expired(check)), None);
        assert!(!machine.is_shown());

        // Held again: the old check is not the new hold's timer.
        let generation = machine.feed(Event::Modifiers(ALT)).expect("a timer");
        assert_ne!(generation, check);
        assert_eq!(machine.feed(Event::Expired(check)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn a_key_ends_the_checks() {
        let (mut machine, check) = checked();
        machine.feed(Event::Key);
        assert!(!machine.awaits(check));
        assert_eq!(machine.feed(Event::Expired(check)), None);
        assert!(!machine.is_shown());
    }

    #[test]
    fn a_stale_timer_is_ignored() {
        let (mut machine, first) = armed();
        assert_eq!(machine.feed(Event::Modifiers(Modifiers::NONE)), None);
        let second = machine.feed(Event::Modifiers(ALT)).expect("a timer");
        assert_ne!(first, second);
        assert_eq!(machine.feed(Event::Expired(first)), None);
        assert!(!machine.is_shown());
        assert!(machine.feed(Event::Expired(second)).is_some());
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
        assert!(machine.feed(Event::Expired(generation)).is_some());
        assert!(machine.is_shown());
    }

    #[test]
    fn an_extra_modifier_from_the_start_does_not_arm() {
        let mut machine = machine();
        assert_eq!(machine.feed(Event::Modifiers(ALT_SHIFT)), None);
        assert_eq!(machine.feed(Event::Expired(1)), None);
        assert!(!machine.is_shown());
        // No key came: dropping the extra one leaves exactly the trigger, which arms.
        assert!(machine.feed(Event::Modifiers(ALT)).is_some());
    }

    #[test]
    fn a_chord_with_an_extra_modifier_does_not_arm_afterwards() {
        for interruption in [Event::Key, Event::Pointer] {
            // alt-shift-t, then shift released first.
            let mut machine = machine();
            assert_eq!(machine.feed(Event::Modifiers(ALT_SHIFT)), None);
            assert_eq!(machine.feed(interruption), None);
            assert_eq!(
                machine.feed(Event::Modifiers(ALT)),
                None,
                "{interruption:?}"
            );
            assert!(!machine.is_shown());

            // Not before everything is released.
            machine.feed(Event::Modifiers(Modifiers::NONE));
            assert!(machine.feed(Event::Modifiers(ALT)).is_some());
        }
    }

    #[test]
    fn releasing_the_trigger_of_a_chord_goes_idle() {
        let mut machine = machine();
        machine.feed(Event::Modifiers(ALT_SHIFT));
        assert_eq!(machine.feed(Event::Modifiers(SHIFT)), None);
        // Idle, not chorded: a key now is forgotten.
        machine.feed(Event::Key);
        assert!(machine.feed(Event::Modifiers(ALT)).is_some());
    }

    #[test]
    fn a_chord_that_grows_stays_a_chord() {
        let mut machine = machine();
        machine.feed(Event::Modifiers(ALT_SHIFT));
        let more = ALT_SHIFT.with(Modifier::Cmd);
        assert_eq!(machine.feed(Event::Modifiers(more)), None);
        assert_eq!(machine.feed(Event::Expired(1)), None);
        assert!(!machine.awaits(1));
        assert!(!machine.is_shown());
        machine.feed(Event::Key);
        assert_eq!(machine.feed(Event::Modifiers(ALT)), None);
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

    /// One step of a run: an event, or the end of the timer started last, which is
    /// what moves the machine on to showing and keeps it there.
    #[derive(Debug, Clone, Copy)]
    enum Step {
        Feed(Event),
        ExpireLatest,
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            3 => modifiers().prop_map(|held| Step::Feed(Event::Modifiers(held))),
            // Mostly the trigger itself, so that runs arm often.
            3 => Just(Step::Feed(Event::Modifiers(ALT))),
            1 => Just(Step::Feed(Event::Key)),
            1 => Just(Step::Feed(Event::Pointer)),
            1 => (0..5_u64).prop_map(|stale| Step::Feed(Event::Expired(stale))),
            4 => Just(Step::ExpireLatest),
        ]
    }

    /// Feeds `steps` to `machine` and calls `after` with the machine and the event
    /// after each one. Returns how often the strip was showing.
    fn run(machine: &mut Machine, steps: &[Step], mut after: impl FnMut(&Machine, Event)) -> usize {
        let mut latest = 0;
        let mut shown = 0;
        for step in steps {
            let event = match *step {
                Step::Feed(event) => event,
                Step::ExpireLatest => Event::Expired(latest),
            };
            if let Some(generation) = machine.feed(event) {
                latest = generation;
            }
            shown += usize::from(machine.is_shown());
            after(machine, event);
        }
        shown
    }

    #[test]
    fn the_runs_of_the_property_tests_reach_the_shown_strip() {
        let steps = [
            Step::Feed(Event::Modifiers(ALT)),
            Step::ExpireLatest,
            Step::ExpireLatest,
            Step::Feed(Event::Key),
            Step::ExpireLatest,
        ];
        let mut seen = Vec::new();
        let shown = run(&mut machine(), &steps, |machine, _| {
            seen.push(machine.is_shown());
        });
        assert_eq!(seen, vec![false, true, true, false, false]);
        assert_eq!(shown, 2);
    }

    proptest! {
        #[test]
        fn releasing_the_trigger_always_ends_idle(steps in vec(step(), 0..40)) {
            let mut machine = machine();
            run(&mut machine, &steps, |_, _| {});
            machine.feed(Event::Modifiers(Modifiers::NONE));
            prop_assert!(!machine.is_shown());
            prop_assert!(machine.feed(Event::Modifiers(ALT)).is_some());
        }

        #[test]
        fn the_strip_shows_only_with_the_trigger_held(steps in vec(step(), 0..40)) {
            let mut held = Modifiers::NONE;
            let mut broken = None;
            run(&mut machine(), &steps, |machine, event| {
                if let Event::Modifiers(now) = event {
                    held = now;
                }
                if machine.is_shown() && !held.includes(ALT) {
                    broken = Some(event);
                }
            });
            prop_assert_eq!(broken, None);
        }

        /// A key or the pointer with the trigger held keeps the strip away until a
        /// report of the modifiers without the trigger.
        #[test]
        fn a_key_keeps_the_strip_away_until_release(steps in vec(step(), 0..60)) {
            let mut held = Modifiers::NONE;
            let mut interrupted = false;
            let mut broken = None;
            run(&mut machine(), &steps, |machine, event| {
                match event {
                    Event::Modifiers(now) => {
                        held = now;
                        interrupted &= now.includes(ALT);
                    }
                    Event::Key | Event::Pointer => interrupted |= held.includes(ALT),
                    Event::Expired(_) => {}
                }
                if interrupted && machine.is_shown() {
                    broken = Some(event);
                }
            });
            prop_assert_eq!(broken, None);
        }
    }
}
