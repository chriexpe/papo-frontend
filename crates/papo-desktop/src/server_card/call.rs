//! The server card's call (`docs/design.md` §8: a control waits while its
//! call is in flight; a failure shows one line under its row): one call at a
//! time over every card, each numbered, so an answer that comes after the
//! card closed, or for another server's card, changes nothing but its own.
//!
//! Pure: the calls themselves are the shell's (`shell/server_card`).

use papo_sdk::ServerId;

/// What a mode row sets: one channel's mode, by the server's id for it, or
/// every channel's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ModeTarget {
    Channel(String),
    AllChannels,
}

/// A row of the card whose call can wait or fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CardRow {
    Mode(ModeTarget),
    MarkRead,
}

/// One call's number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CallId(u64);

/// Where the card's call stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum CardCall {
    #[default]
    Idle,
    /// Call `id` for `row` of `server`'s card is in flight.
    Waiting {
        server: ServerId,
        row: CardRow,
        id: CallId,
    },
    /// The last call, for `row` of `server`'s card, failed.
    Failed { server: ServerId, row: CardRow },
}

/// What happens to the card's call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// A row asks for a call.
    Start { server: ServerId, row: CardRow },
    /// Call `id` answered.
    Answered { id: CallId, saved: bool },
    /// The card closed: a failure's line goes, a call in flight stays.
    Closed,
}

/// What the shell does about an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// Run the call, numbered `id`.
    Run(CallId),
    /// Nothing: another call is in flight, or the answer is not the one
    /// waited for.
    Nothing,
    /// The call answered: its row stops waiting (and shows its line if it
    /// failed).
    Answered {
        server: ServerId,
        row: CardRow,
        saved: bool,
    },
}

impl CardCall {
    /// Takes `event`; `next` numbers the calls.
    pub(crate) fn step(&mut self, event: Event, next: &mut u64) -> Effect {
        match event {
            Event::Start { server, row } => {
                if matches!(self, CardCall::Waiting { .. }) {
                    return Effect::Nothing;
                }
                *next += 1;
                let id = CallId(*next);
                *self = CardCall::Waiting { server, row, id };
                Effect::Run(id)
            }
            Event::Answered { id, saved } => {
                let CardCall::Waiting {
                    server,
                    row,
                    id: waited,
                } = self.clone()
                else {
                    return Effect::Nothing;
                };
                if waited != id {
                    return Effect::Nothing;
                }
                *self = if saved {
                    CardCall::Idle
                } else {
                    CardCall::Failed {
                        server,
                        row: row.clone(),
                    }
                };
                Effect::Answered { server, row, saved }
            }
            Event::Closed => {
                if matches!(self, CardCall::Failed { .. }) {
                    *self = CardCall::Idle;
                }
                Effect::Nothing
            }
        }
    }

    /// The row of `server`'s card whose call is in flight.
    pub(crate) fn waiting(&self, server: ServerId) -> Option<&CardRow> {
        match self {
            CardCall::Waiting {
                server: of, row, ..
            } if *of == server => Some(row),
            _ => None,
        }
    }

    /// The row of `server`'s card whose call failed.
    pub(crate) fn failed(&self, server: ServerId) -> Option<&CardRow> {
        match self {
            CardCall::Failed { server: of, row } if *of == server => Some(row),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    //! The card's call through its events.

    use papo_sdk::ServerAddress;

    use super::*;

    fn server(name: &str) -> ServerId {
        ServerAddress::parse(&format!("https://{name}.example.invalid"))
            .unwrap()
            .id()
    }

    fn start(call: &mut CardCall, next: &mut u64, of: ServerId, row: CardRow) -> Effect {
        call.step(Event::Start { server: of, row }, next)
    }

    #[test]
    fn a_call_waits_then_its_row_shows_the_answer() {
        let (mut call, mut next) = (CardCall::Idle, 0);
        let lumen = server("lumen");
        let Effect::Run(id) = start(&mut call, &mut next, lumen, CardRow::MarkRead) else {
            panic!("the call runs");
        };
        assert_eq!(call.waiting(lumen), Some(&CardRow::MarkRead));
        let answered = call.step(Event::Answered { id, saved: false }, &mut next);
        assert!(matches!(answered, Effect::Answered { saved: false, .. }));
        assert_eq!(call.failed(lumen), Some(&CardRow::MarkRead));
        call.step(Event::Closed, &mut next);
        assert_eq!(call, CardCall::Idle, "closing takes the failure's line");
    }

    #[test]
    fn one_call_at_a_time_and_it_outlives_the_card_closing() {
        let (mut call, mut next) = (CardCall::Idle, 0);
        let lumen = server("lumen");
        let row = CardRow::Mode(ModeTarget::AllChannels);
        let Effect::Run(id) = start(&mut call, &mut next, lumen, row.clone()) else {
            panic!("the call runs");
        };
        assert_eq!(
            start(&mut call, &mut next, lumen, CardRow::MarkRead),
            Effect::Nothing
        );
        call.step(Event::Closed, &mut next);
        assert_eq!(call.waiting(lumen), Some(&row), "still in flight");
        let answered = call.step(Event::Answered { id, saved: true }, &mut next);
        assert_eq!(
            answered,
            Effect::Answered {
                server: lumen,
                row,
                saved: true
            }
        );
    }

    #[test]
    fn an_answer_not_waited_for_changes_nothing_and_another_server_sees_no_state() {
        let (mut call, mut next) = (CardCall::Idle, 0);
        let (lumen, mirante) = (server("lumen"), server("mirante"));
        let Effect::Run(first) = start(&mut call, &mut next, lumen, CardRow::MarkRead) else {
            panic!("the call runs");
        };
        call.step(
            Event::Answered {
                id: first,
                saved: false,
            },
            &mut next,
        );
        let Effect::Run(_second) = start(&mut call, &mut next, lumen, CardRow::MarkRead) else {
            panic!("a failed call can be tried again");
        };
        assert_eq!(
            call.step(
                Event::Answered {
                    id: first,
                    saved: true
                },
                &mut next
            ),
            Effect::Nothing,
            "the first call's late answer"
        );
        assert_eq!(call.waiting(mirante), None);
        assert_eq!(call.failed(mirante), None);
    }
}
