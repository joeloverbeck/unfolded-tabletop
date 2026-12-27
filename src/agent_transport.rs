//! The game's side of its agent players, under this package's `waker`: the items of
//! `unfolded-agent-transport`, whose documentation is theirs, and [`window_waker`] for a
//! table in a winit window. This is not the [agent seat](crate::seat): an agent player
//! sends requests of the game's own protocol to a table that someone else is running.
//!
//! These paths name the package's own items, so a game may name either. A crate without
//! Bevy depends on `unfolded-agent-transport` alone. `waker` brings Bevy's window and none
//! of its rendering, so a game that draws its window its own way takes only that. `seat`
//! enables it.

use bevy::{prelude::World, winit::EventLoopProxyWrapper};
use std::sync::Arc;
#[doc(inline)]
pub use unfolded_agent_transport::{Incoming, Protocol, Reply, Transport, Unopened, Waker};

/// A [`Waker`] for a table in a winit window, where a reactive frame loop otherwise
/// sleeps until input. `None` without winit's event loop, as at the agent seat, whose
/// frames run only in its requests. What no test here holds is that it wakes a sleeping
/// window: a request to a game's windowed table does.
pub fn window_waker(world: &World) -> Option<Waker> {
    let proxy = (**world.get_resource::<EventLoopProxyWrapper>()?).clone();
    Some(Arc::new(move || {
        let _ = proxy.send_event(bevy::winit::WinitUserEvent::WakeUp);
    }))
}
