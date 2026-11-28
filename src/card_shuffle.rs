//! The motion of anonymous, face-down packets during a shuffle.
//!
//! Sample their poses with elapsed presentation time. Use [`crate::card::pile`]
//! for a packet's body and [`crate::card::face`] for its back. If a packet must
//! reach the deck before shuffling, [`crate::card_motion::CardMove`] can carry
//! it there. The game supplies the back, places the piles, schedules the
//! shuffle and decides when to replace the resting deck with the packets.
//!
//! The shared tests sample packet counts and transforms. Rendered appearance,
//! deck visibility and interruption require checks in the game's adapter.

use crate::card_motion::ease;
use bevy::prelude::*;

const MAX_PACKETS: usize = 12;
const SMALL_DURATION: f32 = 0.3;
const FULL_DURATION: f32 = 1.3;

/// Seconds until all packets are at rest. Empty and single-card piles have
/// the short duration.
pub fn duration(cards: usize) -> f32 {
    if cards <= 1 {
        SMALL_DURATION
    } else {
        FULL_DURATION
    }
}

/// A shuffle of a pile whose resting footprint lies in XZ, with +Y up.
#[derive(Clone, Copy, Debug)]
pub struct Shuffle {
    at: Vec3,
    cards: usize,
    scale: Vec2,
    card_thickness: f32,
}

impl Shuffle {
    /// `at` is the bottom center of the resting pile. `card_size` is its
    /// positive width and length along X and Z. Thickness is for one card.
    pub fn new(at: Vec3, cards: usize, card_size: Vec2, card_thickness: f32) -> Self {
        Self {
            at,
            cards,
            scale: card_size / Vec2::new(1.35, 1.89),
            card_thickness,
        }
    }

    /// The contiguous groups in bottom-to-top stacking order. An empty pile
    /// gives no packets. A nonempty pile gives at most twelve.
    pub fn packets(self) -> impl ExactSizeIterator<Item = Packet> {
        let groups = self.cards.min(MAX_PACKETS);
        (0..groups).map(move |index| {
            let boundary =
                |index| self.cards / groups * index + self.cards % groups * index / groups;
            let start = boundary(index);
            Packet {
                shuffle: self,
                index,
                groups,
                start,
                cards: boundary(index + 1) - start,
            }
        })
    }
}

/// One visual group of cards, identified only by its place in the stack.
#[derive(Clone, Copy, Debug)]
pub struct Packet {
    shuffle: Shuffle,
    index: usize,
    groups: usize,
    start: usize,
    cards: usize,
}

impl Packet {
    /// The count to use when drawing this packet's body.
    pub fn cards(self) -> usize {
        self.cards
    }

    /// The pose at the bottom center of the packet, in the pile's parent
    /// coordinates. At the end or later, packets stack at the original pile
    /// position. A single card lifts and settles over that same position.
    pub fn pose(self, elapsed: f32) -> Transform {
        let Shuffle {
            at,
            scale,
            card_thickness,
            ..
        } = self.shuffle;
        let height = self.start as f32 * card_thickness;
        if elapsed <= 0. || elapsed >= duration(self.shuffle.cards) {
            return Transform::from_translation(at + Vec3::Y * height);
        }
        if self.groups == 1 {
            let raised = (std::f32::consts::PI * elapsed / SMALL_DURATION).sin();
            return Transform::from_translation(at + Vec3::Y * (0.06 * scale.x * raised));
        }

        let split = ease((elapsed - 0.16) / 0.24);
        let interleave =
            ease((elapsed - 0.40 - self.index as f32 / self.groups as f32 * 0.18) / 0.30);
        let square = ease((elapsed - 0.88) / 0.28);
        let settle = ease((elapsed - 1.16) / 0.14);
        let side = if self.index.is_multiple_of(2) {
            -1.
        } else {
            1.
        };
        let spread = split * (1. - square);
        let packet_height = height * (1. - 0.5 * split * (1. - interleave));
        Transform::from_translation(
            at + Vec3::new(
                side * 0.70 * scale.x * spread * (1. - 0.75 * interleave),
                packet_height + 0.20 * scale.x * ease(elapsed / 0.16) * (1. - settle),
                side * 0.14 * scale.y * spread,
            ),
        )
        .with_rotation(Quat::from_rotation_y(
            side * 0.10 * spread * (1. - interleave),
        ))
    }
}
