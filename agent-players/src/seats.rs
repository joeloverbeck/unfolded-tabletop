//! Who holds each seat of a game, and how the session that holds one waits for what
//! needs it.
//!
//! A seat is the human's, handed over and unclaimed, or held by one session
//! ([`Holder`]). One session holds exactly one seat. [`Seats::claim`] gives it an
//! identity, which it presents on every request and keeps until it leaves, its seat is
//! taken back or the table closes; an identity is the only thing a holder is known by.
//! A session is recognised at a join, and only there, by the identity or by the tool's
//! own session identifiers it gives ([`client::session`](crate::client::session)): one
//! that holds a seat is refused another. A session that gives neither is a new one.
//!
//! **Requests.** [`Seats::hear`] resolves a request's identity to the seat it holds and
//! marks it heard at once, or reports that its session ended or is unknown ([`Heard`]).
//!
//! **Submissions.** [`Seats::submit`] answers at once — applied, held or refused — and
//! updates any existing wait that follows a submission in the same step. A held choice
//! waits for the table, never for another player. [`Seats::settle`] checks whether any
//! held choice is due, applies it once the game says the table is settled at the revision
//! it was made for or releases it with the reason otherwise, and updates what each
//! settled session's held wait follows. Taking the seat back cancels a held choice. A
//! game that accepts or holds a choice in a way of its own records it with
//! [`Seats::decided`] (which also updates an existing following wait) and releases it
//! with [`Seats::release`]. After a submission — and any poll of its own the game runs
//! between them — [`Seats::after_submit`] decides whether the request waits following the
//! accepted submission or answers at once, recording any decision that answer shows.
//!
//! **Waiting and frames.** A wait has no period unless the session asks for one. A
//! session has one wait: a newer one replaces it. A plain wait arrives through
//! [`Seats::wait`]; it may be for everything but the decision its seat has as it begins
//! ([`Pending::Before`]). A session that waits is not silent, unless its wait cannot tell
//! it the decision its seat has ([`Seats::silence`]). Another request of the session's
//! leaves the wait's reply and deadline in place, unless the game ends it
//! ([`Seats::end_wait`]). On each frame, [`Seats::frame`] ends every held wait whose
//! client has died first, before anything is told to it, and then answers every remaining
//! held wait whose moment has come. [`Seats::due`] reports whether a frame has work now:
//! a dead wait, a held choice due to settle, or a wait [`Seats::frame`] would answer.
//!
//! **Events.** Each is told once. A session's own decision is told by an answer that
//! shows it ([`Seats::after_submit`] or [`Seats::read`]) or by its wait
//! ([`Seats::frame`]), whichever comes first; a view in another answer with
//! `decision: None` shows it and does not tell it, but for one to a wait that tells
//! something else. A wait may be one nobody reads any more, whose tool was interrupted
//! and left its client running. So a decision told only by a wait is told again to the
//! session's next wait, unless since then an answer other than a wait's has shown it
//! ([`Seats::read`]) or the session has submitted. A wait whose session was told its
//! decision, and which the game says nothing else may end ([`Pending`]), is refused
//! ([`Waiting::Refused`]) rather than held for the session's own move, unless it is to
//! tell that decision again.
//!
//! A held choice's release is told by a wait or by an answer that is not a wait's,
//! whichever comes first. While only waits have told it, the next of either tells it
//! again, until the session submits. What of the game's own news has been told is the
//! game's to know, and to tell again if it will.
//!
//! The end of a session is for the game to tell its held wait ([`Ended`]), and each later
//! request of its identity ([`Heard::Ended`]) unless it left, when the identity is
//! unknown.
//!
//! What no test here holds is a real tool: that its interrupted wait runs on, and that its
//! commands are given its identifiers. Cuba Libre #198 found both.
//!
//! Not here: what the seats are, who decides, what is hidden from whom, how a choice is
//! made and committed ([`Game`]), the requests, the answers and their words.

use std::time::{Duration, Instant};

/// The game as a submission reaches it.
pub trait Game {
    type Seat;
    type Choice;

    /// The revision of the position now. It moves with every choice applied.
    fn revision(&self) -> u64;

    /// Whether a choice applied now would show its consequences at once: nothing is in
    /// motion and nothing of the human's is open over the table.
    fn settled(&self) -> bool;

    /// Whether `seat` may make `choice` at the current revision, and if not, why.
    fn check(&self, seat: &Self::Seat, choice: &Self::Choice) -> Result<(), String>;

    /// Apply `choice` through the game's own commit. An error leaves the position and
    /// the save as they were.
    fn commit(&mut self, seat: &Self::Seat, choice: &Self::Choice) -> Result<(), String>;
}

/// Who holds a seat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holder {
    /// The human at the table.
    Human,
    /// Handed over, and held by no session yet.
    Unclaimed,
    /// The session with this identity.
    Session(String),
}

/// What a request's identity resolves to when heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard<'a, S> {
    /// The session holds this seat and was marked heard.
    Seated(&'a S),
    /// The session ended earlier for this reason.
    Ended(&'a str),
    /// No current or ended session has this identity.
    Unknown,
}

/// What a joining session says of itself.
#[derive(Clone, Copy, Debug, Default)]
pub struct Joining<'a> {
    /// The identity an earlier join gave it, if it still has one.
    pub identity: Option<&'a str>,
    /// Its tool's identifiers of the session, if the tool gives any.
    pub session: Option<&'a str>,
}

/// Why a claim was refused. Nothing changed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClaimRefused<S> {
    /// The joining session gave the identity of the session that holds this seat.
    Holds(S),
    /// The joining session's tool identifiers are those of the session that holds this
    /// seat.
    SameSession(S),
    /// Another session holds the seat.
    Held,
    /// The human has not handed the seat over.
    Humans,
}

/// How an accepted submission stood at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accepted {
    Applied,
    /// It waits for the table to settle, in place of any choice the session had held.
    Held,
}

/// What became of a submission, at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submitted<F = ()> {
    Applied(F),
    /// It waits for the table to settle, in place of any choice the session had held.
    Held(F),
    Refused(Refusal),
}

/// Whether a submission request asks to wait after it is accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// Answer the submission at once.
    Answer,
    /// Wait after an accepted submission, for this period or without one.
    Wait(Option<Duration>),
}

/// What became of a submission request once the game decided whether to answer or wait.
#[derive(Debug, PartialEq, Eq)]
pub enum AfterSubmit<R> {
    /// The request is held as a wait following the accepted submission, in place of any
    /// older wait of the session's, which is to be answered so.
    Waiting { replaced: Option<R> },
    /// The request is answered at once; any decision given was recorded as told.
    Answer(R),
}

/// Why a submission was refused, or a held choice released. Nothing changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No session has that identity.
    Unseated,
    /// It was made for another revision than this one.
    Stale { current: u64 },
    /// The game refused it, in its words.
    Game(String),
}

/// A choice a session made that was held and then not applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Released<C> {
    pub choice: C,
    pub why: Refusal,
}

/// What became of a held choice when [`Seats::settle`] finished with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    Released,
}

/// What became of one held choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settled {
    /// The identity of the session that made it.
    pub identity: String,
    /// Whether it was applied. One that was not is released, and the session is told.
    pub applied: bool,
}

/// A session that ended, with what it had in hand.
#[derive(Debug, PartialEq, Eq)]
pub struct Ended<C, R> {
    pub identity: String,
    /// Its held wait, to be answered that it ended.
    pub wait: Option<R>,
    /// Its held choice, which is cancelled.
    pub choice: Option<C>,
}

/// What a wait may tell its session, as the game finds it now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event<N> {
    /// Its seat's decision at this revision.
    Decision(u64),
    /// Anything else of the game's, which the game gives only until it has been told.
    News(N),
}

/// What a wait was answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told<C, N> {
    /// A held choice of the session's was released. `again` when an earlier wait told
    /// it, which nobody may have read.
    Released { released: Released<C>, again: bool },
    /// The session's decision. `again` when an earlier wait told it, which nobody may
    /// have read: answer with the position whole, not from what that wait showed.
    Decision { again: bool },
    /// The game's own news.
    News(N),
    /// The period the session asked for ended.
    Elapsed,
}

/// One held wait answered on a frame.
#[derive(Debug, PartialEq, Eq)]
pub struct Woken<S, C, R, F, N> {
    pub identity: String,
    pub seat: S,
    pub reply: R,
    pub told: Told<C, N>,
    pub following: Option<F>,
}

/// What one frame ended and answered.
#[derive(Debug, PartialEq, Eq)]
pub struct Frame<S, C, R, F, N> {
    /// Sessions whose held waits ended because their client hung up, in join order.
    pub hung_up: Vec<(String, S)>,
    /// Held waits whose moment came, in join order.
    pub answers: Vec<Woken<S, C, R, F, N>>,
}

/// What the game has for a session as its wait arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    /// Its seat has no decision of its own to make. One it was told of before is over, so
    /// it is told again if it comes back at the same revision.
    Nothing,
    /// Its seat's decision at this revision, whether told or not, and nothing else that
    /// the game would tell it now.
    Decision(u64),
    /// Whether or not its seat has a decision, something else may end this wait: the game
    /// has news to tell it now.
    Other,
    /// Its seat's decision at this revision, which the wait is not for: the session asked
    /// to hear the table before it decides. The wait is told everything but that decision,
    /// a later one of its seat's included.
    Before(u64),
}

/// What became of a wait as it arrived.
#[derive(Debug, PartialEq, Eq)]
pub enum Waiting<R> {
    /// It is held, in place of the session's older one, which is to be answered so.
    Held { replaced: Option<R> },
    /// It is not held, and any older wait of the session's stays. Either no session has
    /// that identity, or the wait came with [`Pending::Decision`] for the decision the
    /// session was told of, by more than a wait nobody may have read, and no choice of the
    /// session's is held in it: held, it would wait for the session's own move. Its answer
    /// is not a wait's, so it tells what [`Seats::read`] gives.
    Refused(R),
}

#[derive(Debug)]
struct Wait<R, F> {
    reply: R,
    deadline: Option<Instant>,
    /// The revision of the decision it is not for.
    before: Option<u64>,
    following: Option<F>,
}

#[derive(Debug)]
struct HeldChoice<C> {
    revision: u64,
    choice: C,
    /// The order in which choices were held.
    order: u64,
}

/// How far a session has been told of a decision or a release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Telling {
    /// Not at all.
    Untold,
    /// Only by a wait, which nobody may have read.
    Unread,
    /// Only by a wait, and the session has come back since: the next wait tells it again.
    Again,
    /// By an answer it read.
    Read,
}

impl Telling {
    /// A wait is to tell it.
    fn due(self) -> bool {
        matches!(self, Self::Untold | Self::Again)
    }

    /// The session has come back with another wait.
    fn waited(&mut self) {
        if *self == Self::Unread {
            *self = Self::Again;
        }
    }
}

/// The decision a session was last told of.
#[derive(Clone, Copy, Debug)]
struct ToldDecision {
    revision: u64,
    telling: Telling,
}

/// A released choice that no answer but a wait's has told its session of.
#[derive(Debug)]
struct Release<C> {
    released: Released<C>,
    telling: Telling,
}

/// What a held wait is to be answered.
enum Due {
    /// The release at this place.
    Release(usize),
    /// The event at this place.
    Event(usize),
    Elapsed,
}

#[derive(Debug)]
struct Session<S, C, R, F> {
    id: String,
    seat: S,
    /// The tool's identifiers of it.
    tool: Option<String>,
    heard: Instant,
    told: Option<ToldDecision>,
    held: Option<HeldChoice<C>>,
    released: Vec<Release<C>>,
    wait: Option<Wait<R, F>>,
}

/// The player seats of one game, the sessions that hold them, and what those sessions
/// have in hand. `S` is the game's seat, `C` its choice, `R` how it answers a wait, and
/// `F` the game's account of a submission one follows. It is runtime state of the table,
/// and no part of a save.
#[derive(Debug)]
pub struct Seats<S, C, R, F = ()> {
    /// Each seat, and whether the human handed it over.
    seats: Vec<(S, bool)>,
    sessions: Vec<Session<S, C, R, F>>,
    /// Each ended identity and why its session ended.
    ended: Vec<(String, String)>,
    order: u64,
}

impl<S: Clone + PartialEq, C: Clone, R> Seats<S, C, R> {
    /// A game's seats, every one the human's.
    pub fn new(seats: impl IntoIterator<Item = S>) -> Self {
        Self::with_following(seats)
    }
}

impl<S: Clone + PartialEq, C: Clone, R, F> Seats<S, C, R, F> {
    /// A game's seats with waits that can follow its submissions of type `F`.
    pub fn with_following(seats: impl IntoIterator<Item = S>) -> Self {
        Self {
            seats: seats.into_iter().map(|seat| (seat, false)).collect(),
            sessions: Vec::new(),
            ended: Vec::new(),
            order: 0,
        }
    }

    fn session(&self, id: &str) -> Option<&Session<S, C, R, F>> {
        self.sessions.iter().find(|session| session.id == id)
    }

    fn session_mut(&mut self, id: &str) -> Option<&mut Session<S, C, R, F>> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    /// Who holds `seat`. A seat the game does not have is the human's.
    pub fn holder(&self, seat: &S) -> Holder {
        if !self.seats.contains(&(seat.clone(), true)) {
            return Holder::Human;
        }
        self.sessions
            .iter()
            .find(|session| session.seat == *seat)
            .map_or(Holder::Unclaimed, |session| {
                Holder::Session(session.id.clone())
            })
    }

    /// Resolve a request's identity: if seated, mark it heard at `now` and return its
    /// seat; otherwise say why its session ended, or that it is unknown.
    pub fn hear(&mut self, id: &str, now: Instant) -> Heard<'_, S> {
        if let Some(index) = self.sessions.iter().position(|session| session.id == id) {
            let session = &mut self.sessions[index];
            session.heard = now;
            return Heard::Seated(&session.seat);
        }
        match self.ended.iter().find(|(ended, _)| ended == id) {
            Some((_, reason)) => Heard::Ended(reason.as_str()),
            None => Heard::Unknown,
        }
    }

    /// Hand `seat` over, for a session to claim. One already handed over stays as it is.
    pub fn hand_over(&mut self, seat: &S) {
        self.set_handed(seat, true);
    }

    /// Give `seat` back to the human. The session that held it ends at once, for `reason`.
    #[must_use = "The ended session's wait is to be answered"]
    pub fn take_back(&mut self, seat: &S, reason: &str) -> Option<Ended<C, R>> {
        self.set_handed(seat, false);
        let id = self
            .sessions
            .iter()
            .find(|session| session.seat == *seat)?
            .id
            .clone();
        self.end(&id, reason)
    }

    fn set_handed(&mut self, seat: &S, handed: bool) {
        if let Some((_, known)) = self.seats.iter_mut().find(|(known, _)| known == seat) {
            *known = handed;
        }
    }

    /// Claim `seat` for a joining session, wholly or not at all: its new identity.
    pub fn claim(
        &mut self,
        seat: &S,
        joining: Joining,
        now: Instant,
    ) -> Result<String, ClaimRefused<S>> {
        self.recognise(joining)?;
        match self.holder(seat) {
            Holder::Human => return Err(ClaimRefused::Humans),
            Holder::Session(_) => return Err(ClaimRefused::Held),
            Holder::Unclaimed => {}
        }
        let id = token();
        self.sessions.push(Session {
            id: id.clone(),
            seat: seat.clone(),
            tool: joining.session.map(str::to_owned),
            heard: now,
            told: None,
            held: None,
            released: Vec::new(),
            wait: None,
        });
        Ok(id)
    }

    /// Whether a joining session already holds a seat, whichever it would claim: an
    /// error if it does, as [`claim`](Self::claim) gives.
    pub fn recognise(&self, joining: Joining) -> Result<(), ClaimRefused<S>> {
        if let Some(session) = joining.identity.and_then(|id| self.session(id)) {
            return Err(ClaimRefused::Holds(session.seat.clone()));
        }
        let same = joining.session.and_then(|tool| {
            self.sessions
                .iter()
                .find(|session| session.tool.as_deref() == Some(tool))
        });
        match same {
            Some(session) => Err(ClaimRefused::SameSession(session.seat.clone())),
            None => Ok(()),
        }
    }

    /// The session `id` leaves; its seat stays handed over. Its identity is then unknown.
    #[must_use = "The session's held wait is to be answered"]
    pub fn leave(&mut self, id: &str) -> Option<Ended<C, R>> {
        self.remove(id)
    }

    /// End every session, for `reason`: the table closes or starts again. The seats stay
    /// handed over.
    #[must_use = "The ended sessions' waits are to be answered"]
    pub fn close(&mut self, reason: &str) -> Vec<Ended<C, R>> {
        let ids: Vec<String> = self
            .sessions
            .iter()
            .map(|session| session.id.clone())
            .collect();
        ids.iter().filter_map(|id| self.end(id, reason)).collect()
    }

    fn end(&mut self, id: &str, reason: &str) -> Option<Ended<C, R>> {
        let ended = self.remove(id)?;
        self.ended.push((id.to_owned(), reason.to_owned()));
        Some(ended)
    }

    fn remove(&mut self, id: &str) -> Option<Ended<C, R>> {
        let index = self.sessions.iter().position(|session| session.id == id)?;
        let session = self.sessions.remove(index);
        Some(Ended {
            identity: session.id,
            wait: session.wait.map(|wait| wait.reply),
            choice: session.held.map(|held| held.choice),
        })
    }

    /// How long since the session that holds `seat` was last heard from, or its last wait
    /// answered. Zero while its choice is held, when nothing is asked of it, and while it
    /// waits, unless that wait cannot tell it the decision its seat has now, at the
    /// revision `decision`, told or not told yet: because it was told already, or the wait
    /// is not for it. `None` when no session holds the seat.
    pub fn silence(&self, seat: &S, decision: Option<u64>, now: Instant) -> Option<Duration> {
        let session = self.sessions.iter().find(|session| session.seat == *seat)?;
        let waits = session.wait.is_some()
            && decision.is_none_or(|revision| session.untold::<()>(&Event::Decision(revision)));
        Some(if waits || session.held.is_some() {
            Duration::ZERO
        } else {
            now.saturating_duration_since(session.heard)
        })
    }

    /// The session `id` submits `choice`, made at `revision`. When accepted, builds the
    /// game's account of the submission from `following` and updates any existing wait of
    /// the session's that follows a submission. Refused, it changes nothing, a choice held
    /// earlier included.
    pub fn submit(
        &mut self,
        id: &str,
        revision: u64,
        choice: C,
        game: &mut impl Game<Seat = S, Choice = C>,
        following: impl FnOnce(Accepted) -> F,
    ) -> Submitted<F>
    where
        F: Clone,
    {
        let Some(seat) = self.session(id).map(|session| session.seat.clone()) else {
            return Submitted::Refused(Refusal::Unseated);
        };
        if let Err(refusal) = check(game, revision, &seat, &choice) {
            return Submitted::Refused(refusal);
        }
        let standing = if game.settled() {
            if let Err(reason) = game.commit(&seat, &choice) {
                return Submitted::Refused(Refusal::Game(reason));
            }
            Accepted::Applied
        } else {
            self.order += 1;
            let order = self.order;
            self.session_mut(id).expect("Seated").held = Some(HeldChoice {
                revision,
                choice,
                order,
            });
            Accepted::Held
        };
        let submission = following(standing);
        self.decided(id, &submission);
        if standing == Accepted::Applied {
            let _ = self.withdraw(id);
            Submitted::Applied(submission)
        } else {
            Submitted::Held(submission)
        }
    }

    /// The session `id` answered its decision in a way of the game's own, as
    /// [`submit`](Self::submit) says for itself. The decision it was told is over, so one
    /// that comes to it again is told again; it has gone on from what its last wait told
    /// it, a release included; and any existing wait of the session's that follows a
    /// submission now follows `following`.
    pub fn decided(&mut self, id: &str, following: &F)
    where
        F: Clone,
    {
        if let Some(session) = self.session_mut(id) {
            session.told = None;
            session
                .released
                .retain(|release| release.telling == Telling::Untold);
            session.update_following(following);
        }
    }

    /// Decide whether a submission request of the session `id` waits following its
    /// accepted submission (`following: Some(..)`) or answers at once. When `then` asks to
    /// wait for an accepted submission and the session does not already have an unheld
    /// `decision` of its own to make now, holds the wait; otherwise records `decision` as
    /// told in the immediate answer (when `Some`) and returns `reply` to be answered.
    #[must_use = "An immediate answer or replaced wait is to be sent"]
    pub fn after_submit(
        &mut self,
        id: &str,
        reply: R,
        following: Option<F>,
        then: Then,
        decision: Option<u64>,
        now: Instant,
    ) -> AfterSubmit<R> {
        let Some(session) = self.session_mut(id) else {
            return AfterSubmit::Answer(reply);
        };
        session.heard = now;
        if let (Some(submission), Then::Wait(period)) = (following, then)
            && !(decision.is_some() && session.held.is_none())
        {
            let pending = decision.map_or(Pending::Nothing, Pending::Decision);
            let allowed = session.prepare_wait(pending, now);
            debug_assert!(allowed);
            let replaced = session.install_wait((reply, Some(submission)), period, pending, now);
            return AfterSubmit::Waiting { replaced };
        }
        if let Some(revision) = decision {
            session.mark_told(revision);
        }
        AfterSubmit::Answer(reply)
    }

    /// Cancel the choice the session `id` has held: the cancelled choice.
    pub fn withdraw(&mut self, id: &str) -> Option<C> {
        let session = self.session_mut(id)?;
        session.held.take().map(|held| held.choice)
    }

    /// A choice of the session `id` that the game held in a way of its own is released,
    /// as [`settle`](Self::settle) releases one: its session is told, and its decision is
    /// its own again.
    pub fn release(&mut self, id: &str, released: Released<C>) {
        if let Some(session) = self.session_mut(id) {
            session.release(released);
        }
    }

    /// The choice the session `id` has held, and the revision it was made at.
    pub fn held(&self, id: &str) -> Option<(u64, &C)> {
        let held = self.session(id)?.held.as_ref()?;
        Some((held.revision, &held.choice))
    }

    fn is_settle_due(&self, revision: u64, settled: bool) -> bool {
        self.sessions
            .iter()
            .filter_map(|session| session.held.as_ref())
            .any(|held| settled || held.revision != revision)
    }

    /// Apply the held choices whose moment has come, in the order they were held, release
    /// those the position has passed or the game now refuses, and update what each settled
    /// session's held wait follows with the choice's [`Outcome`]. Does nothing when no
    /// held choice is due.
    pub fn settle(
        &mut self,
        game: &mut impl Game<Seat = S, Choice = C>,
        mut update: impl FnMut(&mut F, Outcome),
    ) -> Vec<Settled> {
        if !self.is_settle_due(game.revision(), game.settled()) {
            return Vec::new();
        }
        let mut holding: Vec<(u64, String)> = self
            .sessions
            .iter()
            .filter_map(|session| Some((session.held.as_ref()?.order, session.id.clone())))
            .collect();
        holding.sort_unstable();
        let mut settled = Vec::new();
        for (_, id) in holding {
            let session = self.session_mut(&id).expect("No session ends here");
            let held = session.held.as_ref().expect("Listed as holding");
            if held.revision == game.revision() && !game.settled() {
                continue;
            }
            let result = check(game, held.revision, &session.seat, &held.choice).and_then(|()| {
                game.commit(&session.seat, &held.choice)
                    .map_err(Refusal::Game)
            });
            let held = session.held.take().expect("Listed as holding");
            let applied = result.is_ok();
            let outcome = if applied {
                Outcome::Applied
            } else {
                Outcome::Released
            };
            if let Err(why) = result {
                session.release(Released {
                    choice: held.choice,
                    why,
                });
            }
            if let Some(following) = session.following_mut() {
                update(following, outcome);
            }
            settled.push(Settled {
                identity: id,
                applied,
            });
        }
        settled
    }

    /// Hold a plain wait of the session `id`, unless it is [refused](Waiting::Refused).
    /// `pending` is what the game has for the session now. `period` is the one the
    /// session asked for; one beyond what the clock can count is none.
    #[must_use = "A refused wait or replaced older wait is to be sent"]
    pub fn wait(
        &mut self,
        id: &str,
        reply: R,
        period: Option<Duration>,
        pending: Pending,
        now: Instant,
    ) -> Waiting<R> {
        let Some(session) = self.session_mut(id) else {
            return Waiting::Refused(reply);
        };
        if !session.prepare_wait(pending, now) {
            return Waiting::Refused(reply);
        }
        Waiting::Held {
            replaced: session.install_wait((reply, None), period, pending, now),
        }
    }

    /// Whether the session `id` waits.
    pub fn waits(&self, id: &str) -> bool {
        self.session(id)
            .is_some_and(|session| session.wait.is_some())
    }

    /// End the held wait of the session `id`, which is to be answered so. What it would
    /// have told stays to be told.
    #[must_use = "The ended wait is to be answered"]
    pub fn end_wait(&mut self, id: &str) -> Option<R> {
        Some(self.session_mut(id)?.wait.take()?.reply)
    }

    /// End every held wait whose client has died, as `hung_up` says of its reply, and then
    /// answer every remaining held wait whose moment has come: with a choice of its own
    /// that was released, the first of `events` it has not been told, or the end of its
    /// period. `events` is called only for sessions that still wait, in join order.
    ///
    /// Games with held choices settle them with [`settle`](Self::settle) before calling
    /// `frame`: settling tells no wait, so a dead wait is never told a release or a new
    /// decision, while the game's mutable table borrow for [`Game`] stays separate from
    /// reading `events`.
    #[must_use = "The answered waits are to be sent"]
    pub fn frame<N, I>(
        &mut self,
        hung_up: impl Fn(&R) -> bool,
        mut events: impl FnMut(&str, &S) -> I,
        now: Instant,
    ) -> Frame<S, C, R, F, N>
    where
        I: IntoIterator<Item = Event<N>>,
    {
        let mut hung = Vec::new();
        for session in &mut self.sessions {
            if session.wait.take_if(|wait| hung_up(&wait.reply)).is_some() {
                session.heard = now;
                hung.push((session.id.clone(), session.seat.clone()));
            }
        }
        let mut answers = Vec::new();
        for session in &mut self.sessions {
            if session.wait.is_none() {
                continue;
            }
            let list: Vec<Event<N>> = events(&session.id, &session.seat).into_iter().collect();
            if let Some((reply, told, following)) = session.tell(list, now) {
                answers.push(Woken {
                    identity: session.id.clone(),
                    seat: session.seat.clone(),
                    reply,
                    told,
                    following,
                });
            }
        }
        Frame {
            hung_up: hung,
            answers,
        }
    }

    /// Whether a frame has work now: a held wait whose client has died, a held choice that
    /// [`settle`](Self::settle) would apply or release at `revision` with `settled`, or a
    /// held wait that [`frame`](Self::frame) would answer. `events` is called only for
    /// sessions that hold a wait, stopping at the first that would be answered.
    pub fn due<N, I>(
        &self,
        revision: u64,
        settled: bool,
        hung_up: impl Fn(&R) -> bool,
        mut events: impl FnMut(&str, &S) -> I,
        now: Instant,
    ) -> bool
    where
        I: IntoIterator<Item = Event<N>>,
    {
        if self
            .sessions
            .iter()
            .filter_map(|session| session.wait.as_ref())
            .any(|wait| hung_up(&wait.reply))
        {
            return true;
        }
        if self.is_settle_due(revision, settled) {
            return true;
        }
        self.sessions
            .iter()
            .filter(|session| session.wait.is_some())
            .any(|session| {
                let list: Vec<Event<N>> = events(&session.id, &session.seat).into_iter().collect();
                session.due(&list, now).is_some()
            })
    }

    /// The session `id` is answered something, other than a wait, that shows it its
    /// position. With `decision: Some(revision)`, that answer tells the session its own
    /// decision at `revision`. With `decision: None`, it settles that the session knows
    /// any decision its last wait told it, unless it has asked to wait since, while leaving
    /// an untold decision to be told. Returns the releases it has been told of by no
    /// answer, or only by a wait, for this answer to tell: they are not told again.
    #[must_use = "The answer is to tell them"]
    pub fn read(&mut self, id: &str, decision: Option<u64>) -> Vec<Released<C>> {
        let Some(session) = self.session_mut(id) else {
            return Vec::new();
        };
        if let Some(revision) = decision {
            session.mark_told(revision);
        } else if let Some(told) = &mut session.told
            && told.telling == Telling::Unread
        {
            told.telling = Telling::Read;
        }
        session
            .released
            .drain(..)
            .map(|release| release.released)
            .collect()
    }
}

impl<S, C: Clone, R, F> Session<S, C, R, F> {
    fn tell<N>(
        &mut self,
        mut events: Vec<Event<N>>,
        now: Instant,
    ) -> Option<(R, Told<C, N>, Option<F>)> {
        let due = self.due(&events, now)?;
        let shown = events.iter().find_map(|event| match event {
            Event::Decision(revision) => Some(*revision),
            Event::News(_) => None,
        });
        let again = self
            .told
            .is_some_and(|told| Some(told.revision) == shown && told.telling == Telling::Again);
        let told = match due {
            Due::Release(index) => {
                let release = &mut self.released[index];
                let again = release.telling == Telling::Again;
                release.telling = Telling::Unread;
                Told::Released {
                    released: release.released.clone(),
                    again,
                }
            }
            Due::Event(index) => match events.swap_remove(index) {
                Event::Decision(_) => Told::Decision { again },
                Event::News(news) => Told::News(news),
            },
            Due::Elapsed => Told::Elapsed,
        };
        // The answer shows the decision that is pending beside what it tells.
        if !matches!(told, Told::Elapsed)
            && let Some(revision) = shown
            && self.untold::<N>(&Event::Decision(revision))
        {
            self.told = Some(ToldDecision {
                revision,
                telling: Telling::Unread,
            });
        }
        self.heard = now;
        let wait = self.wait.take().expect("Due");
        Some((wait.reply, told, wait.following))
    }
}

impl<S, C, R, F> Session<S, C, R, F> {
    fn mark_told(&mut self, revision: u64) {
        self.told = Some(ToldDecision {
            revision,
            telling: Telling::Read,
        });
    }

    fn following_mut(&mut self) -> Option<&mut F> {
        self.wait.as_mut()?.following.as_mut()
    }

    fn update_following(&mut self, following: &F)
    where
        F: Clone,
    {
        if let Some(existing) = self.following_mut() {
            existing.clone_from(following);
        }
    }

    fn prepare_wait(&mut self, pending: Pending, now: Instant) -> bool {
        self.heard = now;
        for release in &mut self.released {
            release.telling.waited();
        }
        if pending == Pending::Nothing {
            self.told = None;
        }
        if let Some(told) = &mut self.told {
            // A wait that is not for its decision does not ask for it.
            if !matches!(pending, Pending::Before(_)) {
                told.telling.waited();
            }
            if pending == Pending::Decision(told.revision)
                && told.telling == Telling::Read
                && self.held.is_none()
            {
                return false;
            }
        }
        true
    }

    fn install_wait(
        &mut self,
        (reply, following): (R, Option<F>),
        period: Option<Duration>,
        pending: Pending,
        now: Instant,
    ) -> Option<R> {
        let before = match pending {
            Pending::Before(revision) => Some(revision),
            _ => None,
        };
        let wait = Wait {
            reply,
            deadline: period.and_then(|period| now.checked_add(period)),
            before,
            following,
        };
        self.wait.replace(wait).map(|older| older.reply)
    }

    /// A choice of its own that was held is not applied, and its decision is its own
    /// again.
    fn release(&mut self, released: Released<C>) {
        self.told = None;
        self.released.push(Release {
            released,
            telling: Telling::Untold,
        });
    }

    /// What its held wait, if it has one, is to be answered now.
    fn due<N>(&self, events: &[Event<N>], now: Instant) -> Option<Due> {
        let deadline = self.wait.as_ref()?.deadline;
        let released = |release: &Release<C>| release.telling.due();
        if let Some(index) = self.released.iter().position(released) {
            return Some(Due::Release(index));
        }
        if let Some(index) = events.iter().position(|event| self.untold(event)) {
            return Some(Due::Event(index));
        }
        (deadline.is_some_and(|deadline| now >= deadline)).then_some(Due::Elapsed)
    }

    /// Whether `event` is still to be told to its wait. A decision is not while the
    /// session's choice in it is held, or to a wait that is not for it.
    fn untold<N>(&self, event: &Event<N>) -> bool {
        match event {
            Event::Decision(revision) => {
                self.told
                    .is_none_or(|told| told.revision != *revision || told.telling.due())
                    && self
                        .held
                        .as_ref()
                        .is_none_or(|held| held.revision != *revision)
                    && self
                        .wait
                        .as_ref()
                        .is_none_or(|wait| wait.before != Some(*revision))
            }
            Event::News(_) => true,
        }
    }
}

fn check<G: Game>(
    game: &G,
    revision: u64,
    seat: &G::Seat,
    choice: &G::Choice,
) -> Result<(), Refusal> {
    let current = game.revision();
    if revision != current {
        return Err(Refusal::Stale { current });
    }
    game.check(seat, choice).map_err(Refusal::Game)
}

/// An identity: 48 random bits, or the clock's when the system gives none. Nothing is
/// compared, and no two sessions of a table are expected to share one.
fn token() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 6];
    let random =
        std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    if random.is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        bytes.copy_from_slice(&nanos.to_le_bytes()[..6]);
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
