//! A pile of cards lying on the table with its top card showing: the pile's
//! solid, and one card face lying just above it on which the game shows the
//! top card's picture, its front when that card lies face up and a back
//! otherwise.
//!
//! [`CardPile`] gives the two meshes and where each lies, from the pile's base:
//! the point on the table under the middle of the pile's bottom, turned as the
//! cards lie. The solid is [`card::pile`] of the given count, standing on the
//! base; the face is [`card::face`], a `top_lift` above the solid's top, facing
//! up along the base's own Y. A thicker pile lifts its face with it.
//!
//! It holds no picture, material or entity. The game keeps which picture its
//! top card shows and who may see it, the solid's material, whether the face is
//! a child of the solid ([`CardPile::top_on_body`]) or an entity of its own
//! ([`CardPile::top_pose`]), what may be picked, the card's size and thickness,
//! and what an empty pile shows: [`CardPile::body`] of no cards panics, as
//! [`card::pile`] does.
//!
//! The tests hold the solid's and the face's extents for recorded counts, that
//! both ways of placing the face put it in one place, that the base's turn is
//! kept, and that an empty pile is refused. No test holds how the pile looks.
use bevy::prelude::*;

use crate::card;

/// The cards of one pile: their size, how thick one is, and how far above the
/// pile its top face lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardPile {
    /// A card's width, along the base's X.
    pub width: f32,
    /// A card's length, along the base's Z.
    pub length: f32,
    /// One card's share of the pile's height.
    pub card_thickness: f32,
    /// The gap between the solid's top and the top face, enough that the face
    /// is drawn over the solid's own top.
    pub top_lift: f32,
}

impl CardPile {
    pub const fn new(width: f32, length: f32, card_thickness: f32, top_lift: f32) -> Self {
        Self {
            width,
            length,
            card_thickness,
            top_lift,
        }
    }

    /// The solid's height for `cards` cards.
    pub fn height(&self, cards: usize) -> f32 {
        cards as f32 * self.card_thickness
    }

    /// The solid of `cards` cards, centered on its own origin.
    ///
    /// # Panics
    ///
    /// When `cards` is 0. What an empty pile shows is the game's to decide.
    pub fn body(&self, cards: usize) -> Mesh {
        card::pile(self.width, self.length, self.card_thickness, cards)
    }

    /// The face the top card shows, facing up along its own Y.
    pub fn top(&self) -> Mesh {
        card::face(self.width, self.length)
    }

    /// Where the solid of `cards` cards lies, standing on `base`.
    pub fn body_pose(&self, base: Transform, cards: usize) -> Transform {
        base * Transform::from_xyz(0., self.height(cards) / 2., 0.)
    }

    /// Where the top face lies over `cards` cards standing on `base`, for a face
    /// that is an entity of its own.
    pub fn top_pose(&self, base: Transform, cards: usize) -> Transform {
        base * Transform::from_xyz(0., self.height(cards) + self.top_lift, 0.)
    }

    /// Where the top face lies for a face that is a child of the solid of
    /// `cards` cards, from the solid's own origin.
    pub fn top_on_body(&self, cards: usize) -> Transform {
        Transform::from_xyz(0., self.height(cards) / 2. + self.top_lift, 0.)
    }
}
