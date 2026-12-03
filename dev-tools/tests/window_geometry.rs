use anyhow::{Context, Result};
use unfolded_dev_tools::window_capture::{capture, geometry};
use x11rb::{
    connection::Connection,
    protocol::xproto::{
        ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux, Rectangle, WindowClass,
    },
};

const CORNERS: [[u8; 3]; 2] = [[255, 0, 0], [0, 255, 0]];

#[test]
#[ignore = "requires isolated Xvfb with two 24-bit screens"]
fn geometry_finds_painted_client_corners_before_and_after_resize() -> Result<()> {
    let (connection, selected_screen) = x11rb::connect(None)?;
    assert_eq!(selected_screen, 0);

    for (screen_number, reparent) in [(0, false), (1, true)] {
        let screen = &connection.setup().roots[screen_number];
        let create = |x, y, width, height| -> Result<_> {
            let window = connection.generate_id()?;
            connection
                .create_window(
                    screen.root_depth,
                    window,
                    screen.root,
                    x,
                    y,
                    width,
                    height,
                    0,
                    WindowClass::INPUT_OUTPUT,
                    screen.root_visual,
                    &CreateWindowAux::new().background_pixel(screen.black_pixel),
                )?
                .check()?;
            Ok(window)
        };
        let client = create(83, 61, 80, 60)?;
        if reparent {
            let frame = create(130, 70, 180, 140)?;
            connection.map_window(frame)?.check()?;
            connection.reparent_window(client, frame, 7, 19)?.check()?;
        }
        connection.map_window(client)?.check()?;
        let gc = connection.generate_id()?;
        connection
            .create_gc(gc, client, &CreateGCAux::new())?
            .check()?;

        for (width, height) in [(80, 60), (150, 100)] {
            connection
                .configure_window(
                    client,
                    &ConfigureWindowAux::new().width(width).height(height),
                )?
                .check()?;
            connection.clear_area(false, client, 0, 0, 0, 0)?.check()?;
            for ([red, green, blue], (x, y)) in CORNERS
                .into_iter()
                .zip([(0, 0), (width as i16 - 1, height as i16 - 1)])
            {
                let pixel = u32::from_be_bytes([0, red, green, blue]);
                connection
                    .change_gc(
                        gc,
                        &x11rb::protocol::xproto::ChangeGCAux::new().foreground(pixel),
                    )?
                    .check()?;
                connection
                    .poly_fill_rectangle(
                        client,
                        gc,
                        &[Rectangle {
                            x,
                            y,
                            width: 1,
                            height: 1,
                        }],
                    )?
                    .check()?;
            }

            let root = capture(
                &connection,
                screen.root,
                screen.width_in_pixels,
                screen.height_in_pixels,
            )?;
            let locate = |color| -> Result<(i16, i16)> {
                let mut matches = root
                    .rgb()
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, pixel)| **pixel == color);
                let (index, _) = matches.next().context("missing painted corner")?;
                assert!(
                    matches.next().is_none(),
                    "corner color appears more than once"
                );
                let row = usize::from(root.width());
                Ok(((index % row) as i16, (index / row) as i16))
            };
            let (left, top) = locate(CORNERS[0])?;
            let (right, bottom) = locate(CORNERS[1])?;
            let observed = geometry(&connection, client)?;
            assert_eq!(observed.origin, (left, top));
            assert_eq!(
                observed.size,
                ((right - left + 1) as u16, (bottom - top + 1) as u16)
            );
            assert_eq!(observed.screen, screen_number);
        }

        if !reparent {
            connection
                .configure_window(client, &ConfigureWindowAux::new().x(-7).y(-11))?
                .check()?;
            assert_eq!(geometry(&connection, client)?.origin, (-7, -11));
        }
        connection.destroy_window(client)?.check()?;
        assert!(geometry(&connection, client).is_err());
    }

    Ok(())
}
