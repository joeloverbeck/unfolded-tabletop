//! Completion of render submissions sampled with a fixed set of GPU images.
//!
//! Observe from the render world after Bevy's `render_system`, and read the
//! resulting observation from either world. The caller owns the set of images
//! and the decisions made from these observations.
//!
//! The Vulkan test uploads real textures and calls the observation directly.
//! Each caller verifies its own scheduling, drawn pixels and admission.

use bevy::{
    asset::AssetId,
    image::Image,
    prelude::Resource,
    render::{render_asset::RenderAssets, renderer::RenderQueue, texture::GpuImage},
};
use std::sync::{Arc, Mutex};

/// Render queue acknowledgements for a fixed set of image IDs.
///
/// Clones share both observations, so the caller can put one in each world.
/// Acknowledgements concern earlier submissions. Image presence is known only
/// at the calls to [`Self::observe`].
#[derive(Clone, Resource)]
pub struct Completion {
    ids: Arc<[AssetId<Image>]>,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    generation: u64,
    current: Current,
    completed: bool,
}

#[derive(Default, PartialEq, Eq)]
enum Current {
    #[default]
    Missing,
    Pending,
    Complete,
}

impl Completion {
    /// Track these IDs, initially with no acknowledged submission.
    pub fn new(ids: impl IntoIterator<Item = AssetId<Image>>) -> Self {
        Self {
            ids: ids.into_iter().collect(),
            state: Arc::default(),
        }
    }

    /// Sample image presence after submitting the render work.
    ///
    /// The first complete sample since construction or an observed loss
    /// registers a queue callback. Further complete samples share that
    /// observation until an image is missing. An empty set is complete.
    pub fn observe(&self, images: &RenderAssets<GpuImage>, queue: &RenderQueue) {
        if let Some(acknowledge) =
            self.observe_presence(self.ids.iter().all(|id| images.get(*id).is_some()))
        {
            queue.on_submitted_work_done(acknowledge);
        }
    }

    /// Whether any submission sampled with all images present was acknowledged.
    /// An acknowledgement that arrives after an observed loss still counts here.
    pub fn has_completed(&self) -> bool {
        self.state.lock().expect("image completion state").completed
    }

    /// Whether a complete sample taken since the last observed loss has been
    /// acknowledged. After restoration, this waits for the fresh acknowledgement.
    pub fn is_current(&self) -> bool {
        self.state.lock().expect("image completion state").current == Current::Complete
    }

    fn observe_presence(&self, all_present: bool) -> Option<impl FnOnce() + Send + 'static> {
        let mut state = self.state.lock().expect("image completion state");
        if !all_present {
            state.current = Current::Missing;
            return None;
        }
        if state.current != Current::Missing {
            return None;
        }
        state.generation = state
            .generation
            .checked_add(1)
            .expect("image sample generation");
        state.current = Current::Pending;
        let generation = state.generation;
        let shared = Arc::clone(&self.state);
        Some(move || {
            let mut state = shared.lock().expect("image completion state");
            state.completed = true;
            if state.generation == generation && state.current == Current::Pending {
                state.current = Current::Complete;
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_acknowledgement_for_a_pre_loss_submission_only_counts_toward_history() {
        let completion = Completion::new([]);
        assert!(completion.observe_presence(false).is_none());
        assert!(!completion.has_completed());
        assert!(!completion.is_current());

        let before_loss = completion
            .observe_presence(true)
            .expect("the first full set queued an acknowledgement");
        assert!(!completion.has_completed());
        assert!(!completion.is_current());

        assert!(completion.observe_presence(false).is_none());
        let after_loss = completion
            .observe_presence(true)
            .expect("restoration queued a fresh acknowledgement");

        before_loss();
        assert!(completion.has_completed());
        assert!(!completion.is_current());

        after_loss();
        assert!(completion.has_completed());
        assert!(completion.is_current());

        assert!(completion.observe_presence(false).is_none());
        assert!(completion.has_completed());
        assert!(!completion.is_current());
    }
}
