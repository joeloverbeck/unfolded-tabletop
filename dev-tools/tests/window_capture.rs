//! `window_capture::decode` on GetImage replies each test writes, against the server
//! setup it describes. Every expected byte is worked by hand from the reply's pixels:
//! a little-endian 32-bit pixel with masks red 0xff0000, green 0xff00 and blue 0xff
//! arrives as blue, green, red and one unused byte.

use unfolded_dev_tools::window_capture::decode;
use x11rb::protocol::xproto::{
    Depth, Format, GetImageReply, ImageOrder, Screen, Setup, Visualtype,
};

const VISUAL: u32 = 0x21;

/// A server whose depth-24 pixels take 32 bits with rows padded to 32 bits, and
/// whose one visual has the given masks.
fn setup(order: ImageOrder, bits_per_pixel: u8, masks: [u32; 3]) -> Setup {
    Setup {
        image_byte_order: order,
        pixmap_formats: vec![Format {
            depth: 24,
            bits_per_pixel,
            scanline_pad: 32,
        }],
        roots: vec![Screen {
            allowed_depths: vec![Depth {
                depth: 24,
                visuals: vec![Visualtype {
                    visual_id: VISUAL,
                    red_mask: masks[0],
                    green_mask: masks[1],
                    blue_mask: masks[2],
                    ..Visualtype::default()
                }],
            }],
            ..Screen::default()
        }],
        ..Setup::default()
    }
}

fn usual() -> Setup {
    setup(ImageOrder::LSB_FIRST, 32, [0xff0000, 0xff00, 0xff])
}

fn reply(data: &[u8]) -> GetImageReply {
    GetImageReply {
        depth: 24,
        visual: VISUAL,
        data: data.to_vec(),
        ..GetImageReply::default()
    }
}

#[test]
fn blue_green_red_pixels_become_red_green_blue_rows() {
    let frame = decode(&usual(), &reply(&[3, 2, 1, 0, 30, 20, 10, 99]), 2, 1).unwrap();
    assert_eq!((frame.width(), frame.height()), (2, 1));
    assert_eq!(frame.rgb(), [1, 2, 3, 10, 20, 30]);
}

#[test]
fn every_other_wire_format_is_refused() {
    let pixel = [3, 2, 1, 0];
    let oversized = vec![0; 5001 * 5000 * 4];
    let mut unpadded = usual();
    unpadded.pixmap_formats[0].scanline_pad = 8;
    let cases = [
        (
            "24 bits a pixel",
            setup(ImageOrder::LSB_FIRST, 24, [0xff0000, 0xff00, 0xff]),
            reply(&pixel),
            1,
            1,
        ),
        (
            "most significant byte first",
            setup(ImageOrder::MSB_FIRST, 32, [0xff0000, 0xff00, 0xff]),
            reply(&pixel),
            1,
            1,
        ),
        (
            "red and blue swapped",
            setup(ImageOrder::LSB_FIRST, 32, [0xff, 0xff00, 0xff0000]),
            reply(&pixel),
            1,
            1,
        ),
        ("rows padded to 8 bits", unpadded, reply(&pixel), 1, 1),
        (
            "a depth the server lists no format for",
            usual(),
            GetImageReply {
                depth: 16,
                ..reply(&pixel)
            },
            1,
            1,
        ),
        (
            "a visual the server does not have",
            usual(),
            GetImageReply {
                visual: VISUAL + 1,
                ..reply(&pixel)
            },
            1,
            1,
        ),
        ("no width", usual(), reply(&pixel), 0, 1),
        ("a byte short", usual(), reply(&pixel[..3]), 1, 1),
        ("a row short", usual(), reply(&pixel), 1, 2),
        (
            "more pixels than 25 million",
            usual(),
            reply(&oversized),
            5001,
            5000,
        ),
    ];
    for (case, setup, reply, width, height) in cases {
        assert!(decode(&setup, &reply, width, height).is_err(), "{case}");
    }
}
