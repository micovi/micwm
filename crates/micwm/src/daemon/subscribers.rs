//! The clients that follow the event stream.

use std::sync::mpsc::SyncSender;

use micwm_ipc::Event;

/// Every live subscriber. Events go to all of them in the order they happen.
#[derive(Debug, Default)]
pub struct Subscribers {
    senders: Vec<SyncSender<Event>>,
}

impl Subscribers {
    /// Adds a subscriber. It receives every event published from now on.
    pub fn add(&mut self, sender: SyncSender<Event>) {
        self.senders.push(sender);
    }

    /// Sends an event to every subscriber. A subscriber whose receiver is gone, or
    /// whose buffer is full because it stopped reading, is dropped; the daemon never
    /// waits for a client.
    pub fn publish(&mut self, event: &Event) {
        self.senders
            .retain(|sender| sender.try_send(event.clone()).is_ok());
    }

    /// How many subscribers are live.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.senders.len()
    }

    /// Whether nobody is subscribed.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.senders.is_empty()
    }

    /// Drops every subscriber, which ends their streams.
    pub fn clear(&mut self) {
        self.senders.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use micwm_ipc::EventKind;

    use super::*;

    fn event(revision: u64) -> Event {
        Event {
            revision,
            kind: EventKind::ModeChanged {
                mode: "default".to_owned(),
            },
        }
    }

    #[test]
    fn every_subscriber_gets_events_in_order() {
        let mut subscribers = Subscribers::default();
        assert!(subscribers.is_empty());
        let (tx_a, rx_a) = sync_channel(8);
        let (tx_b, rx_b) = sync_channel(8);
        subscribers.add(tx_a);
        subscribers.publish(&event(1));
        subscribers.add(tx_b);
        subscribers.publish(&event(2));
        let a: Vec<u64> = rx_a.try_iter().map(|event| event.revision).collect();
        let b: Vec<u64> = rx_b.try_iter().map(|event| event.revision).collect();
        assert_eq!(a, vec![1, 2]);
        assert_eq!(b, vec![2]);
    }

    #[test]
    fn a_disconnected_subscriber_is_dropped() {
        let mut subscribers = Subscribers::default();
        let (tx, rx) = sync_channel(8);
        subscribers.add(tx);
        drop(rx);
        subscribers.publish(&event(1));
        assert_eq!(subscribers.len(), 0);
    }

    #[test]
    fn a_subscriber_that_stopped_reading_is_dropped_when_its_buffer_is_full() {
        let mut subscribers = Subscribers::default();
        let (tx, _rx) = sync_channel(1);
        subscribers.add(tx);
        subscribers.publish(&event(1));
        assert_eq!(subscribers.len(), 1);
        subscribers.publish(&event(2));
        assert_eq!(subscribers.len(), 0);
    }

    #[test]
    fn clear_ends_every_stream() {
        let mut subscribers = Subscribers::default();
        let (tx, rx) = sync_channel::<Event>(1);
        subscribers.add(tx);
        subscribers.clear();
        assert!(rx.recv().is_err());
    }
}
