//! Geometry and pixels of an X11 client window. The `GetImage` read was extracted from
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
//! [`geometry`] reads the drawable size and locates its pixel `(0, 0)` on its own
//! root window, including through a reparenting window manager. Geometry and
//! pixels can be sampled independently.
//!
//! The consumer owns window selection, identity, focus, size limits, frame waits,
//! cropping, and image output. It can recheck geometry across a capture when it
//! needs to detect a move or resize.
//!
//! The isolated Xvfb test compares geometry with painted client corners visible
//! in the root image. Consumer tests exercise their own native capture policy.
//!
//! [Baseball Highlights #116]: https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/116
use anyhow::{Context, Result, ensure};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt, GetImageReply, ImageFormat, ImageOrder, Setup, Window},
};

/// The most pixels a frame may hold, so a corrupt reply cannot ask for gigabytes.
const MOST_PIXELS: usize = 25_000_000;

/// An X11 client drawable's geometry on its own screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    /// Signed root-relative coordinates of drawable pixel `(0, 0)`.
    pub origin: (i16, i16),
    /// Drawable width and height in pixels, excluding the window border.
    pub size: (u16, u16),
    /// The zero-based screen number in the connection's setup.
    pub screen: usize,
}

/// Read a client drawable's size and translate its origin to its own root.
///
/// The two X11 requests sample independently. A caller that needs to detect
/// subsequent window changes can read again around its operation.
pub fn geometry(connection: &impl Connection, window: Window) -> Result<Geometry> {
    let drawable = connection
        .get_geometry(window)?
        .reply()
        .context("X11 GetGeometry failed")?;
    let origin = connection
        .translate_coordinates(window, drawable.root, 0, 0)?
        .reply()
        .context("X11 TranslateCoordinates failed")?;
    ensure!(
        origin.same_screen,
        "X11 client and root are on different screens"
    );
    let screen = connection
        .setup()
        .roots
        .iter()
        .position(|screen| screen.root == drawable.root)
        .context("X11 drawable root has no screen in the connection setup")?;
    Ok(Geometry {
        origin: (origin.dst_x, origin.dst_y),
        size: (drawable.width, drawable.height),
        screen,
    })
}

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
///
/// The dimensions select a rectangle. The server refuses a rectangle outside
/// the drawable. A caller that needs to verify the current size can read
/// [`geometry`] separately.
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
