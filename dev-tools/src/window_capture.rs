//! The pixels of an X11 client window, read through core `GetImage`, extracted from
//! Arkham's tools 310607d119e66539f6ee875843f05fc873375e7e for Baseball Highlights'
//! native harness ([Baseball Highlights #116]).
//!
//! [`capture`] reads a window's rectangle from its origin in `ZPixmap` form, with
//! every plane, and [`decode`] turns that reply into 8-bit RGB rows. One wire format
//! is supported: 32 bits a pixel, least significant byte first, rows padded to 32
//! bits, and a visual whose masks put red, green and blue in the low three bytes,
//! as Xvfb and an ordinary 24-bit desktop serve it. Anything else is refused, never
//! guessed. The fourth byte of each pixel is not read.
//!
//! The consumer owns which window it reads and how it knows that window is its
//! game's, the size it asks for, focus, waiting for a frame, cropping, and where and
//! how a picture is written. Nothing here checks that the window still has the size
//! asked for; the server refuses a rectangle outside it.
//!
//! This repository's tests hold [`decode`] on replies they write. No test here
//! reaches an X server: [`capture`] runs only on its consumers' native paths.
//!
//! [Baseball Highlights #116]: https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/116
use anyhow::{Context, Result, ensure};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt, GetImageReply, ImageFormat, ImageOrder, Setup, Window},
};

/// The most pixels a frame may hold, so a corrupt reply cannot ask for gigabytes.
const MOST_PIXELS: usize = 25_000_000;

/// A window's pixels as rows of 8-bit red, green and blue, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    width: u16,
    height: u16,
    rgb: Vec<u8>,
}

impl Frame {
    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    /// Three bytes a pixel, `width × height` pixels.
    pub fn rgb(&self) -> &[u8] {
        &self.rgb
    }

    pub fn into_rgb(self) -> Vec<u8> {
        self.rgb
    }
}

/// Read `width × height` pixels of `window` from its origin and decode them.
pub fn capture(
    connection: &impl Connection,
    window: Window,
    width: u16,
    height: u16,
) -> Result<Frame> {
    let reply = connection
        .get_image(ImageFormat::Z_PIXMAP, window, 0, 0, width, height, u32::MAX)?
        .reply()
        .context("X11 GetImage failed")?;
    decode(connection.setup(), &reply, width, height)
}

/// Decode a `ZPixmap` `GetImage` reply of `width × height` pixels, reading its
/// pixel format and its visual's masks from the server's `setup`.
pub fn decode(setup: &Setup, reply: &GetImageReply, width: u16, height: u16) -> Result<Frame> {
    let format = setup
        .pixmap_formats
        .iter()
        .find(|format| format.depth == reply.depth)
        .context("Unsupported X11 depth")?;
    ensure!(format.scanline_pad == 32, "Unsupported X11 row alignment");
    let visual = setup
        .roots
        .iter()
        .flat_map(|screen| &screen.allowed_depths)
        .flat_map(|depth| &depth.visuals)
        .find(|visual| visual.visual_id == reply.visual)
        .context("Unsupported X11 visual")?;
    ensure!(
        format.bits_per_pixel == 32
            && setup.image_byte_order == ImageOrder::LSB_FIRST
            && [visual.red_mask, visual.green_mask, visual.blue_mask] == [0xff0000, 0xff00, 0xff],
        "Unsupported X11 pixel format"
    );
    let pixels = usize::from(width) * usize::from(height);
    ensure!(
        pixels > 0 && pixels <= MOST_PIXELS && reply.data.len() == pixels * 4,
        "Unsupported X11 image dimensions or byte count"
    );
    let rgb = reply
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[blue, green, red, _]| [red, green, blue])
        .collect();
    Ok(Frame { width, height, rgb })
}
