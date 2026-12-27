//! The waker for a table in a winit window, which a game takes without the agent seat.
#![cfg(feature = "waker")]

use unfolded_tabletop::agent_transport::window_waker;

#[test]
fn a_table_without_a_window_has_no_window_to_wake() {
    assert!(window_waker(&bevy::prelude::World::new()).is_none());
}
