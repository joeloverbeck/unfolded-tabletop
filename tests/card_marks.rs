#![cfg(feature = "render")]
//! Marks on a card, at the public interface, in an app with no renderer. The
//! pointer is Bevy picking's `HoverMap`, filled by hand as picking fills it.
//! The motion is Arkham's: a fade of 0.12 s for the pointed mark, and a legal
//! mark resting at 0.46 that swings 0.18 either side over 3.2 s. Expected
//! opacities are worked by hand from those numbers: 60 ms of a 120 ms fade is
//! 0.5, and 0.8 s of a 3.2 s breath is a quarter turn, 0.46 + 0.18 = 0.64.
use std::time::Duration;

use bevy::{
    picking::{backend::HitData, hover::HoverMap, pointer::PointerId},
    prelude::*,
};
use unfolded_tabletop::card_marks::{
    CardMarks, CardMarksPlugin, Mark, MarkKind, MarkMotion, MarkSettings, MarksMoving,
};

const ARKHAM: MarkMotion = MarkMotion {
    fade_in: 0.12,
    legal_rest: 0.46,
    legal_swing: 0.18,
    legal_period: 3.2,
};

/// A game's clock of its own, as Arkham keeps one.
#[derive(Default)]
struct Shown;

struct Table {
    app: App,
    window: Entity,
    card: Entity,
    pointed: Entity,
    legal: Entity,
}

fn table(motion: MarkMotion) -> Table {
    let mut app = App::new();
    app.init_resource::<Assets<StandardMaterial>>()
        .init_resource::<HoverMap>()
        .init_resource::<Time<Shown>>()
        .insert_resource(motion)
        .add_plugins(bevy::transform::TransformPlugin)
        .add_plugins(CardMarksPlugin::<Shown>::default());
    let mut window = Window {
        focused: true,
        ..default()
    };
    window.set_cursor_position(Some(Vec2::new(30., 30.)));
    let window = app.world_mut().spawn(window).id();
    let card = app
        .world_mut()
        .spawn((CardMarks::default(), Transform::default()))
        .id();
    let mut mark = |kind| {
        let material = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        app.world_mut()
            .spawn((
                Mark::new(card, kind),
                MeshMaterial3d(material),
                ChildOf(card),
            ))
            .id()
    };
    let pointed = mark(MarkKind::Pointed);
    let legal = mark(MarkKind::Legal);
    Table {
        app,
        window,
        card,
        pointed,
        legal,
    }
}

impl Table {
    fn point_at(&mut self, entity: Entity) {
        self.app
            .world_mut()
            .resource_mut::<HoverMap>()
            .entry(PointerId::Mouse)
            .or_default()
            .insert(entity, HitData::new(Entity::PLACEHOLDER, 1., None, None));
    }

    fn point_away(&mut self) {
        self.app.world_mut().resource_mut::<HoverMap>().clear();
    }

    fn advance(&mut self, milliseconds: u64) {
        self.app
            .world_mut()
            .resource_mut::<Time<Shown>>()
            .advance_by(Duration::from_millis(milliseconds));
    }

    fn set_legal(&mut self, legal: bool) {
        self.app
            .world_mut()
            .get_mut::<CardMarks>(self.card)
            .unwrap()
            .legal = legal;
    }

    fn window(&mut self) -> Mut<'_, Window> {
        self.app.world_mut().get_mut::<Window>(self.window).unwrap()
    }

    /// The mark's opacity as drawn: its material's alpha, and none while hidden.
    fn shown(&self, mark: Entity) -> f32 {
        let world = self.app.world();
        if world.get::<Visibility>(mark) == Some(&Visibility::Hidden) {
            return 0.;
        }
        let material = world.get::<MeshMaterial3d<StandardMaterial>>(mark).unwrap();
        world
            .resource::<Assets<StandardMaterial>>()
            .get(material)
            .unwrap()
            .base_color
            .alpha()
    }

    fn moving(&self) -> MarksMoving {
        *self.app.world().resource::<MarksMoving>()
    }
}

fn close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.001,
        "{actual} is not {expected}"
    );
}

#[test]
fn a_card_shows_no_mark_until_it_is_pointed_at_or_legal() {
    let mut table = table(ARKHAM);
    table.app.update();
    assert_eq!(table.shown(table.pointed), 0.);
    assert_eq!(table.shown(table.legal), 0.);
    assert_eq!(
        table.app.world().get::<Visibility>(table.pointed),
        Some(&Visibility::Hidden)
    );
    assert_eq!(table.moving(), MarksMoving::default());
}

#[test]
fn pointing_at_a_card_fades_its_mark_in_and_pointing_away_clears_it() {
    let mut table = table(ARKHAM);
    table.point_at(table.card);
    table.advance(60);
    table.app.update();
    close(table.shown(table.pointed), 0.5);
    assert_eq!(table.shown(table.legal), 0.);
    assert!(table.moving().fading);
    table.advance(60);
    table.app.update();
    close(table.shown(table.pointed), 1.);
    assert!(!table.moving().fading);
    table.point_away();
    table.app.update();
    assert_eq!(table.shown(table.pointed), 0.);
}

#[test]
fn a_legal_card_breathes_about_its_resting_opacity() {
    let mut table = table(ARKHAM);
    table.set_legal(true);
    table.app.update();
    close(table.shown(table.legal), 0.46);
    assert!(table.moving().breathing);
    table.advance(800);
    table.app.update();
    close(table.shown(table.legal), 0.64);
    assert_eq!(table.shown(table.pointed), 0.);
    table.set_legal(false);
    table.app.update();
    assert_eq!(table.shown(table.legal), 0.);
    assert!(!table.moving().breathing);
}

#[test]
fn reduced_motion_shows_both_marks_at_once_and_still() {
    let mut table = table(ARKHAM);
    table
        .app
        .world_mut()
        .resource_mut::<MarkSettings>()
        .reduced_motion = true;
    table.set_legal(true);
    table.point_at(table.card);
    table.app.update();
    close(table.shown(table.pointed), 1.);
    close(table.shown(table.legal), 0.46);
    table.advance(800);
    table.app.update();
    close(table.shown(table.legal), 0.46);
    assert_eq!(table.moving(), MarksMoving::default());
}

#[test]
fn a_still_motion_shows_marks_whole_at_once() {
    let mut table = table(MarkMotion::default());
    table.set_legal(true);
    table.point_at(table.card);
    table.app.update();
    close(table.shown(table.pointed), 1.);
    close(table.shown(table.legal), 1.);
    assert_eq!(table.moving(), MarksMoving::default());
}

#[test]
fn the_pointer_marks_nothing_over_an_interface_while_blocked_or_away_from_the_window() {
    let mut table = table(ARKHAM);
    table
        .app
        .world_mut()
        .resource_mut::<MarkSettings>()
        .reduced_motion = true;
    table.point_at(table.card);
    table.app.update();
    close(table.shown(table.pointed), 1.);

    // A node of the interface under the pointer as well as the card.
    let node = table.app.world_mut().spawn(Node::default()).id();
    table.point_at(node);
    table.app.update();
    assert_eq!(table.shown(table.pointed), 0.);
    table
        .app
        .world_mut()
        .resource_mut::<HoverMap>()
        .get_mut(&PointerId::Mouse)
        .unwrap()
        .remove(&node);

    table.app.world_mut().resource_mut::<MarkSettings>().blocked = true;
    table.app.update();
    assert_eq!(table.shown(table.pointed), 0.);
    table.app.world_mut().resource_mut::<MarkSettings>().blocked = false;

    table.window().focused = false;
    table.app.update();
    assert_eq!(table.shown(table.pointed), 0.);
    table.window().focused = true;

    table.window().set_cursor_position(None);
    table.app.update();
    assert_eq!(table.shown(table.pointed), 0.);
    table
        .window()
        .set_cursor_position(Some(Vec2::new(30., 30.)));

    table.app.update();
    close(table.shown(table.pointed), 1.);
}

#[test]
fn pointing_at_another_entity_marks_only_that_one() {
    let mut table = table(ARKHAM);
    table
        .app
        .world_mut()
        .resource_mut::<MarkSettings>()
        .reduced_motion = true;
    let other = table
        .app
        .world_mut()
        .spawn((CardMarks::default(), Transform::default()))
        .id();
    table.point_at(other);
    table.app.update();
    assert_eq!(table.shown(table.pointed), 0.);
}
