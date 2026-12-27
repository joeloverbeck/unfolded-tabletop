//! Seam: [`Server::serve`], a session's requests in and answers out, with a table that
//! answers on the shared transport and keeps its seats in the shared registry.

#[path = "../support/mod.rs"]
mod support;

mod admitted;
mod recorded;
mod tools;
mod waits;
