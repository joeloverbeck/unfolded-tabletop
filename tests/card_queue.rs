#![cfg(feature = "render")]
//! Queued card moves at the public interface. The expected phases and times are
//! worked by hand from the steps' lengths: each step starts when the one before
//! lands, and time left over when a step lands goes to the next one, as
//! Baseball Highlights' `Sequence::advance` played its beats at `91293e4`.
use bevy::prelude::*;
use unfolded_tabletop::{
    card_motion::CardMove,
    card_queue::{CardQueue, Phase, Progress, Step},
};

const EPSILON: f32 = 1e-5;

/// A game's own step: what it shows during the step, and for how long.
#[derive(Debug, PartialEq)]
struct Beat {
    seconds: f32,
    label: &'static str,
}

impl Step for Beat {
    fn seconds(&self) -> f32 {
        self.seconds
    }
}

fn beats() -> CardQueue<Beat> {
    CardQueue::new([
        Beat {
            seconds: 0.5,
            label: "first",
        },
        Beat {
            seconds: 0.25,
            label: "second",
        },
    ])
}

fn moving(phase: Phase) -> f32 {
    match phase {
        Phase::Moving(elapsed) => elapsed,
        other => panic!("the step is {other:?}, not moving"),
    }
}

fn phases<S: Step>(queue: &CardQueue<S>) -> Vec<Phase> {
    queue.phases().map(|(_, phase)| phase).collect()
}

#[test]
fn indexed_phases_follow_the_same_timing_as_iteration() {
    let assert_phases = |queue: &CardQueue<Beat>, expected: &[Phase]| {
        assert_eq!(phases(queue), expected);
        for (index, phase) in expected.iter().copied().enumerate() {
            assert_eq!(queue.phase(index), Some(phase), "step {index}");
        }
        assert_eq!(queue.phase(expected.len()), None);
    };

    assert_phases(&CardQueue::default(), &[]);

    let mut queue = beats();
    assert_phases(&queue, &[Phase::Moving(0.), Phase::Waiting]);
    assert_eq!(queue.phase(usize::MAX), None);

    assert_eq!(queue.advance(0.5), Progress::Moving);
    assert_phases(&queue, &[Phase::Landed, Phase::Moving(0.)]);

    let mut queue = beats();
    assert_eq!(queue.advance(0.625), Progress::Moving);
    assert_phases(&queue, &[Phase::Landed, Phase::Moving(0.125)]);

    queue.skip();
    assert_phases(&queue, &[Phase::Landed, Phase::Landed]);
    queue.push(Beat {
        seconds: 0.4,
        label: "third",
    });
    assert_phases(&queue, &[Phase::Landed, Phase::Landed, Phase::Moving(0.)]);
}

#[test]
fn a_new_queue_moves_its_first_step_and_holds_the_rest() {
    let queue = beats();
    assert!(!queue.is_settled());
    assert_eq!(phases(&queue), [Phase::Moving(0.), Phase::Waiting]);
    let (step, elapsed) = queue.current().expect("the first step moves");
    assert_eq!((step.label, elapsed), ("first", 0.));
}

#[test]
fn steps_move_one_after_another_and_time_left_over_goes_to_the_next() {
    let mut queue = beats();
    assert_eq!(queue.advance(0.3), Progress::Moving);
    let [first, second] = phases(&queue)[..] else {
        panic!("two steps")
    };
    assert!((moving(first) - 0.3).abs() < EPSILON);
    assert_eq!(second, Phase::Waiting);

    // 0.6 seconds in: the first step landed at 0.5, the second has moved 0.1.
    assert_eq!(queue.advance(0.3), Progress::Moving);
    let [first, second] = phases(&queue)[..] else {
        panic!("two steps")
    };
    assert_eq!(first, Phase::Landed);
    assert!((moving(second) - 0.1).abs() < EPSILON);
    assert_eq!(queue.current().map(|(step, _)| step.label), Some("second"));

    // 0.75 seconds in: both have landed.
    assert_eq!(queue.advance(0.15), Progress::Settled);
    assert!(queue.is_settled());
    assert_eq!(phases(&queue), [Phase::Landed, Phase::Landed]);
    assert!(queue.current().is_none());
}

#[test]
fn one_long_advance_can_land_several_steps() {
    let mut queue = beats();
    assert_eq!(queue.advance(2.), Progress::Settled);
    assert_eq!(phases(&queue), [Phase::Landed, Phase::Landed]);
}

#[test]
fn a_skip_lands_every_step_at_once() {
    let mut queue = beats();
    queue.advance(0.1);
    queue.skip();
    assert!(queue.is_settled());
    assert_eq!(phases(&queue), [Phase::Landed, Phase::Landed]);
    assert!(queue.current().is_none());
    assert_eq!(queue.advance(0.1), Progress::Settled);
}

#[test]
fn an_empty_queue_is_settled() {
    let mut queue = CardQueue::<Beat>::default();
    assert!(queue.is_settled());
    assert!(queue.current().is_none());
    assert_eq!(queue.advance(0.1), Progress::Settled);
}

#[test]
fn a_step_pushed_on_a_settled_queue_moves_from_its_start() {
    let mut queue = beats();
    queue.skip();
    queue.push(Beat {
        seconds: 0.4,
        label: "third",
    });
    assert!(!queue.is_settled());
    assert_eq!(
        phases(&queue),
        [Phase::Landed, Phase::Landed, Phase::Moving(0.)]
    );
}

#[test]
fn a_step_pushed_on_a_moving_queue_waits_its_turn() {
    let mut queue = beats();
    queue.advance(0.2);
    queue.push(Beat {
        seconds: 0.4,
        label: "third",
    });
    assert_eq!(phases(&queue)[2], Phase::Waiting);
    // 0.2 + 0.7 = 0.9 seconds in: 0.15 seconds into the third step.
    queue.advance(0.7);
    assert!((moving(phases(&queue)[2]) - 0.15).abs() < EPSILON);
}

#[test]
fn a_step_of_no_time_lands_on_the_next_advance() {
    let mut queue = CardQueue::new([Beat {
        seconds: 0.,
        label: "at once",
    }]);
    assert!(!queue.is_settled());
    assert_eq!(queue.advance(0.), Progress::Settled);
}

#[test]
fn a_card_move_is_a_step_as_long_as_its_duration() {
    let to = Transform::from_xyz(4., 0., 0.);
    let mut queue = CardQueue::new([
        CardMove::new(Vec3::ZERO, to, 0.35),
        CardMove::new(Vec3::X, to, 0.35),
    ]);
    queue.advance(0.5);
    let (step, elapsed) = queue.current().expect("the second card moves");
    assert_eq!(step.from, Vec3::X);
    assert!((elapsed - 0.15).abs() < EPSILON);
}
