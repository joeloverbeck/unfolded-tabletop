//! Concrete mechanisms shared by named consumer games: presentation, screen
//! capture and the agent seat, behind `render` and `seat`.
//!
//! Seeded randomness, hover, recoverable file replacement, asset reads, the held-seat
//! client, the agent players' client and the game's side of their socket live in
//! packages of their own that cannot depend on Bevy: `unfolded-random`,
//! `unfolded-hover`, `unfolded-record-replacement`, `unfolded-assets`,
//! `unfolded-seat-client`, `unfolded-agent-players` and `unfolded-agent-transport`.
#[cfg(feature = "seat")]
pub mod agent_transport;
#[cfg(feature = "render")]
pub mod camera;
#[cfg(feature = "render")]
pub mod capture;
#[cfg(feature = "render")]
pub mod card;
#[cfg(feature = "render")]
pub mod card_marks;
#[cfg(feature = "render")]
pub mod card_motion;
#[cfg(feature = "render")]
pub mod card_pile;
#[cfg(feature = "render")]
pub mod card_queue;
#[cfg(feature = "render")]
pub mod card_shuffle;
#[cfg(feature = "render")]
pub mod drawable_text;
#[cfg(feature = "render")]
pub mod image_set;
#[cfg(feature = "render")]
pub mod label_anchor;
#[cfg(feature = "render")]
pub mod loading;
#[cfg(feature = "render")]
pub mod pipeline;
#[cfg(feature = "render")]
pub mod printed;
#[cfg(feature = "seat")]
pub mod seat;
#[cfg(feature = "render")]
pub mod slab;
#[cfg(feature = "render")]
pub mod token;
#[cfg(feature = "render")]
pub mod window_size;
