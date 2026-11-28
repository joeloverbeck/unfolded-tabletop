#![cfg(feature = "render")]

use bevy::prelude::*;
use unfolded_tabletop::card_shuffle::{Shuffle, duration};

#[test]
fn a_deck_splits_into_bounded_packets_and_settles_in_the_same_footprint() {
    let at = Vec3::new(3., 0., -2.);
    let packets: Vec<_> = Shuffle::new(at, 25, Vec2::new(1.35, 1.89), 0.0065)
        .packets()
        .collect();
    let sizes: Vec<_> = packets.iter().map(|packet| packet.cards()).collect();
    assert_eq!(sizes, [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3]);

    let split: Vec<_> = packets.iter().map(|packet| packet.pose(0.4)).collect();
    assert!((split[0].translation - (at + Vec3::new(-0.70, 0.20, -0.14))).length() < 0.0001);
    assert!(split[1].translation.x > at.x + 0.69);
    // A -0.1 radian turn brings local +X slightly toward +Z.
    let turned = split[0].rotation * Vec3::X;
    assert!((turned - Vec3::new(0.9950042, 0., 0.0998334)).length() < 0.0001);
    for (packet, split) in packets.iter().zip(split) {
        let interleaved = packet.pose(0.8);
        assert!((interleaved.translation.x - at.x).abs() < (split.translation.x - at.x).abs());
        assert!((packet.pose(1.16).translation.x - at.x).abs() < 0.0001);
    }

    assert_eq!(duration(25), 1.3);
    let resting = packets.last().unwrap().pose(1.3);
    assert_eq!(resting.rotation, Quat::IDENTITY);
    assert!((resting.translation - (at + Vec3::Y * 0.143)).length() < 0.0001);
    assert_eq!(packets.last().unwrap().pose(5.), resting);
}

#[test]
fn a_single_card_lifts_without_splitting_and_an_empty_pile_has_no_packets() {
    let at = Vec3::new(-3., 2., 1.);
    let size = Vec2::new(1.35, 1.89);
    assert_eq!(duration(0), 0.3);
    assert_eq!(duration(1), 0.3);
    assert_eq!(Shuffle::new(at, 0, size, 0.0065).packets().count(), 0);
    let packets: Vec<_> = Shuffle::new(at, 1, size, 0.0065).packets().collect();
    assert_eq!(packets.len(), 1);
    assert_eq!(packets[0].cards(), 1);
    assert_eq!(packets[0].pose(-1.), Transform::from_translation(at));
    assert_eq!(packets[0].pose(0.15).translation, at + Vec3::Y * 0.06);
    assert_eq!(packets[0].pose(0.3), Transform::from_translation(at));
}

#[test]
fn shuffle_travel_scales_with_the_card_footprint_and_rest_uses_card_thickness() {
    let size = Vec2::new(2.70, 0.945);
    let packet = Shuffle::new(Vec3::ZERO, 2, size, 0.02)
        .packets()
        .nth(1)
        .unwrap();
    let split = packet.pose(0.4);
    assert!((split.translation - Vec3::new(1.40, 0.41, 0.07)).length() < 0.0001);
    assert_eq!(packet.pose(1.3).translation, Vec3::Y * 0.02);
}
