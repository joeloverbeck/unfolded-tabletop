//! Marks on a card: that the pointer is on it, and that it is legal to choose.
//!
//! The game puts [`CardMarks`] on each card the pointer may mark, and spawns a
//! [`Mark`] for each mark it draws: an entity with its own
//! `MeshMaterial3d<StandardMaterial>`, usually a child of the card so that it
//! follows the card, with whatever meshes the game draws the mark with, on it or
//! on its children. Each `PostUpdate`, before visibility propagates,
//! [`CardMarksPlugin`] decides how opaque each mark is, sets its material's alpha
//! to that, and hides it while it is not shown.
//!
//! - A [`MarkKind::Pointed`] mark shows while Bevy picking's `HoverMap` has the
//!   mouse pointer on its card itself, not on one of the card's children, and
//!   fades in over [`MarkMotion::fade_in`]. It shows only while some window is
//!   focused with the cursor in it, no UI `Node` is under the pointer, and
//!   [`MarkSettings::blocked`] is false. The game adds the picking backend
//!   (`MeshPickingPlugin` for cards drawn as meshes) and gives the card a mesh
//!   picking can hit.
//! - A [`MarkKind::Legal`] mark shows while its card's [`CardMarks::legal`] is
//!   true. The game sets that from its own rules; this module never decides what
//!   is legal. It rests at [`MarkMotion::legal_rest`] and breathes
//!   [`MarkMotion::legal_swing`] either side of it over
//!   [`MarkMotion::legal_period`], while a window is focused.
//!
//! [`MarkSettings::reduced_motion`] shows both at once and still. Time is
//! `Time<Clock>`, Bevy's own unless the game keeps a clock of its own.
//! [`MarksMoving`] says after each update whether a mark is still fading in or
//! breathing, for a game that draws frames only on demand.
//!
//! The game keeps the marks' look: their meshes, colours, where they lie and the
//! motion it inserts as [`MarkMotion`], still by default. Which cards carry
//! marks, any other mark it draws, and what a click does stay the game's too.
//! No test holds how a mark looks.

use std::{f32::consts::TAU, marker::PhantomData};

use bevy::{
    camera::visibility::VisibilitySystems,
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
};

/// What may mark a card. Put it on the entity picking hits.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CardMarks {
    /// The card is legal to choose now, as the game's rules say.
    pub legal: bool,
}

/// Which mark a [`Mark`] draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// The pointer is on the card.
    Pointed,
    /// The card is legal to choose.
    Legal,
}

/// A mark of one card, drawn with this entity's material. Spawned hidden.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Visibility = Visibility::Hidden)]
pub struct Mark {
    card: Entity,
    kind: MarkKind,
    opacity: f32,
}

impl Mark {
    /// A mark of `kind` for `card`, the entity that carries its [`CardMarks`].
    pub fn new(card: Entity, kind: MarkKind) -> Self {
        Self {
            card,
            kind,
            opacity: 0.,
        }
    }

    pub fn card(&self) -> Entity {
        self.card
    }

    pub fn kind(&self) -> MarkKind {
        self.kind
    }

    /// How opaque the mark was drawn at the last update; 0 while hidden.
    pub fn opacity(&self) -> f32 {
        self.opacity
    }
}

/// How the marks move, in seconds and opacities. The default is still: both
/// marks show whole at once.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct MarkMotion {
    /// How long the pointed mark takes to fade in; 0 shows it at once.
    pub fade_in: f32,
    /// The legal mark's opacity at rest.
    pub legal_rest: f32,
    /// How far the legal mark's opacity swings either side of its rest.
    pub legal_swing: f32,
    /// How long one breath of the legal mark takes.
    pub legal_period: f32,
}

impl Default for MarkMotion {
    fn default() -> Self {
        Self {
            fade_in: 0.,
            legal_rest: 1.,
            legal_swing: 0.,
            legal_period: 1.,
        }
    }
}

/// What the game asks of the marks now.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarkSettings {
    /// The table does not take the pointer now: a modal or dialog has it.
    pub blocked: bool,
    /// Show marks at once and still.
    pub reduced_motion: bool,
}

/// Whether any mark moved at the last update.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MarksMoving {
    /// A pointed mark has not finished fading in.
    pub fading: bool,
    /// A legal mark is breathing.
    pub breathing: bool,
}

/// The system that shows the marks, in `PostUpdate`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CardMarkSystems;

/// Shows each [`Mark`] as its card's state asks, timed by `Time<Clock>`. It
/// initializes [`MarkSettings`], [`MarkMotion`] (still) and [`MarksMoving`]; a game
/// inserts its own [`MarkMotion`] to move them.
pub struct CardMarksPlugin<Clock = ()>(PhantomData<fn() -> Clock>);

impl<Clock> Default for CardMarksPlugin<Clock> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

impl<Clock: Default + Send + Sync + 'static> Plugin for CardMarksPlugin<Clock> {
    fn build(&self, app: &mut App) {
        app.init_resource::<MarkSettings>()
            .init_resource::<MarkMotion>()
            .init_resource::<MarksMoving>()
            .add_systems(
                PostUpdate,
                show::<Clock>
                    .in_set(CardMarkSystems)
                    .before(VisibilitySystems::VisibilityPropagate),
            );
    }
}

#[allow(clippy::too_many_arguments)]
fn show<Clock: Default + Send + Sync + 'static>(
    settings: Res<MarkSettings>,
    motion: Res<MarkMotion>,
    mut moving: ResMut<MarksMoving>,
    hover: Option<Res<HoverMap>>,
    windows: Query<&Window>,
    ui: Query<(), With<Node>>,
    cards: Query<&CardMarks>,
    mut marks: Query<(
        &mut Mark,
        &MeshMaterial3d<StandardMaterial>,
        &mut Visibility,
    )>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    time: Option<Res<Time<Clock>>>,
) {
    let hits = hover.as_ref().and_then(|map| map.get(&PointerId::Mouse));
    let pointer = !settings.blocked
        && windows
            .iter()
            .any(|window| window.focused && window.cursor_position().is_some())
        && !hits.is_some_and(|hits| hits.keys().any(|entity| ui.contains(*entity)));
    let dt = time.as_ref().map_or(0., |time| time.delta_secs());
    let elapsed = time.as_ref().map_or(0., |time| time.elapsed_secs());
    let breathe = !settings.reduced_motion
        && motion.legal_swing != 0.
        && windows.iter().any(|window| window.focused);
    let mut now = MarksMoving::default();
    for (mut mark, material, mut visibility) in &mut marks {
        let wanted = cards.get(mark.card).is_ok_and(|card| match mark.kind {
            MarkKind::Pointed => pointer && hits.is_some_and(|hits| hits.contains_key(&mark.card)),
            MarkKind::Legal => card.legal,
        });
        let opacity = match (wanted, mark.kind) {
            (false, _) => 0.,
            (true, MarkKind::Pointed) if settings.reduced_motion || motion.fade_in <= 0. => 1.,
            (true, MarkKind::Pointed) => (mark.opacity + dt / motion.fade_in).min(1.),
            (true, MarkKind::Legal) if breathe => {
                motion.legal_rest + motion.legal_swing * (elapsed * TAU / motion.legal_period).sin()
            }
            (true, MarkKind::Legal) => motion.legal_rest,
        };
        match mark.kind {
            MarkKind::Pointed => now.fading |= wanted && opacity < 1.,
            MarkKind::Legal => now.breathing |= wanted && breathe,
        }
        let shown = if opacity > 0. {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
        if opacity != mark.opacity {
            mark.opacity = opacity;
            if let Some(mut material) = materials.get_mut(material) {
                material.base_color.set_alpha(opacity);
            }
        }
    }
    moving.set_if_neq(now);
}
