#![cfg(feature = "render")]
//! A pile with its top card showing, at the public interface. The counts and
//! sizes are those of the games that draw one: Arkham's party decks of 0, 1, 34
//! and 45 cards at 1.35 by 1.89, Netrunner's piles at 1.8 by 2.5, both 0.0065
//! of a card thick with the face 0.002 above. Expected extents are worked by
//! hand from those numbers.
use bevy::{mesh::VertexAttributeValues, prelude::*};
use unfolded_tabletop::card_pile::CardPile;

const ARKHAM: CardPile = CardPile::new(1.35, 1.89, 0.0065, 0.002);
const NETRUNNER: CardPile = CardPile::new(1.8, 2.5, 0.0065, 0.002);

fn positions(mesh: &Mesh) -> Vec<Vec3> {
    let Some(VertexAttributeValues::Float32x3(values)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("pile positions")
    };
    values.iter().copied().map(Vec3::from).collect()
}

/// The smallest and largest corner of the mesh's points once `pose` places them.
fn extent(mesh: &Mesh, pose: Transform) -> (Vec3, Vec3) {
    positions(mesh)
        .into_iter()
        .map(|p| pose.transform_point(p))
        .fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(low, high), p| (low.min(p), high.max(p)),
        )
}

fn close(actual: Vec3, expected: Vec3) {
    assert!(
        actual.abs_diff_eq(expected, 1e-5),
        "{actual} is not {expected}"
    );
}

#[test]
fn a_pile_stands_on_its_base_and_its_face_lies_just_above_it() {
    let base = Transform::from_xyz(3., 0.05, -2.);
    // 34 cards are 0.221 tall; 45 are 0.2925; one is 0.0065.
    for (pile, cards, height) in [
        (ARKHAM, 1, 0.0065),
        (ARKHAM, 34, 0.221),
        (ARKHAM, 45, 0.2925),
        (NETRUNNER, 34, 0.221),
    ] {
        let (half_width, half_length) = (pile.width / 2., pile.length / 2.);
        let (low, high) = extent(&pile.body(cards), pile.body_pose(base, cards));
        close(low, Vec3::new(3. - half_width, 0.05, -2. - half_length));
        close(
            high,
            Vec3::new(3. + half_width, 0.05 + height, -2. + half_length),
        );

        let face = height + 0.002;
        let (low, high) = extent(&pile.top(), pile.top_pose(base, cards));
        close(
            low,
            Vec3::new(3. - half_width, 0.05 + face, -2. - half_length),
        );
        close(
            high,
            Vec3::new(3. + half_width, 0.05 + face, -2. + half_length),
        );
    }
}

#[test]
fn a_face_on_the_solid_lies_where_a_face_of_its_own_lies() {
    let base = Transform::from_xyz(-1., 0.05, 4.).with_rotation(Quat::from_rotation_y(0.7));
    for cards in [1, 12, 45] {
        let on_body = NETRUNNER.body_pose(base, cards) * NETRUNNER.top_on_body(cards);
        let own = NETRUNNER.top_pose(base, cards);
        close(on_body.translation, own.translation);
        assert!(on_body.rotation.abs_diff_eq(own.rotation, 1e-6));
    }
}

#[test]
fn the_pile_keeps_the_way_its_base_is_turned() {
    // Turned a half turn, as Netrunner lays an opponent's pile: the card's width
    // still runs along X and its length along Z, about the same middle.
    let base =
        Transform::from_xyz(0., 0., 5.).with_rotation(Quat::from_rotation_y(std::f32::consts::PI));
    let (low, high) = extent(&NETRUNNER.body(10), NETRUNNER.body_pose(base, 10));
    close(low, Vec3::new(-0.9, 0., 3.75));
    close(high, Vec3::new(0.9, 0.065, 6.25));
    let turned = NETRUNNER.top_pose(base, 10);
    assert!(turned.rotation.abs_diff_eq(base.rotation, 1e-6));

    // A quarter turn lays the card's length along X.
    let base = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
    let (low, high) = extent(&NETRUNNER.top(), NETRUNNER.top_pose(base, 10));
    close(low, Vec3::new(-1.25, 0.067, -0.9));
    close(high, Vec3::new(1.25, 0.067, 0.9));
}

#[test]
#[should_panic(expected = "a pile has at least one card")]
fn an_empty_pile_is_the_games_to_draw() {
    let _ = ARKHAM.body(0);
}
