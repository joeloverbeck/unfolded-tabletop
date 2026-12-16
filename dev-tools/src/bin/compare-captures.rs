//! Compare two captures of the same table, pixel by pixel. `ABOUT`, which
//! `compare-captures --help` prints, describes the comparison and its exit statuses.

use anyhow::{Context, Result, bail};
use clap::Parser;
use image::{Rgba, RgbaImage};
use std::{
    fmt,
    path::{Path, PathBuf},
    process::ExitCode,
    str::FromStr,
};

/// What `--help` prints above the options.
const ABOUT: &str = "\
Compare two captures of the same table, pixel by pixel.

A pixel differs when its largest difference in red, green, blue or transparency
exceeds the threshold. Pixels inside the ignored rectangle are left out. It prints its
options, the count of differing pixels, the largest difference outside the ignored
rectangle and the first place it occurs, and the box around the differing pixels,
written as x,y,width,height so it can be handed back as --ignore. Then it counts every
changed pixel outside the ignored rectangle, whatever the threshold, by the size of
its largest difference: 1, 2-3, 4-7 and so on, doubling, to 128-255.

When each picture sits beside the `held-start` record of its case (`<case>.record`
for `<case>.<name>`), and both records name their executable's SHA-256, it also says
whether the executables were the same. Two captures from one executable cannot show
a change between builds, however they compare.

--crop writes a PNG for judging by eye whether a change shows, and its line comes
last: the before and after pictures around the largest difference, at most 32 pixels
square, four times larger and opaque, beside a third panel that marks each differing
pixel in magenta on the after picture in grey. It writes nothing when no pixel changed.

Exit status: 0 when the count is within the limit, 1 when it exceeds it, and 2 on an
error: an unreadable file, one whose contents are not PNG, pictures of different sizes,
malformed options or a crop that cannot be written.

Two held starts of one unchanged table can differ by rendering noise, and a few levels
on thin lines can come from two builds of one source: repeat each capture with the
same executable before blaming a change for them. Raise --threshold to the noise a
table is known to have, or --ignore a region that differs on purpose.";

#[derive(Parser)]
#[command(
    name = "compare-captures",
    about = "Compare two captures of the same table, pixel by pixel.",
    long_about = ABOUT
)]
struct Args {
    before: PathBuf,
    after: PathBuf,
    /// Leave out the pixels of this rectangle: `x,y,width,height`.
    #[arg(long)]
    ignore: Option<Rectangle>,
    /// The largest channel difference a pixel may have and still not differ.
    #[arg(long, default_value_t = 0)]
    threshold: u8,
    /// The most differing pixels that still pass.
    #[arg(long, default_value_t = 0)]
    limit: u64,
    /// Write the before, after and differing pixels around the largest difference to
    /// this file, as PNG.
    #[arg(long)]
    crop: Option<PathBuf>,
}

/// A rectangle of pixels; written and read as `x,y,width,height`, so a printed box
/// can be handed back as `--ignore`.
#[derive(Clone, Copy)]
struct Rectangle {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl Rectangle {
    fn holds(self, x: u32, y: u32) -> bool {
        x >= self.x && x - self.x < self.width && y >= self.y && y - self.y < self.height
    }
}

impl FromStr for Rectangle {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let numbers = text
            .split(',')
            .map(|number| number.trim().parse::<u32>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("{text:?}: {error}"))?;
        let [x, y, width, height] = numbers[..] else {
            return Err(format!("{text:?} is not x,y,width,height"));
        };
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }
}

impl fmt::Display for Rectangle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{},{},{},{}",
            self.x, self.y, self.width, self.height
        )
    }
}

impl Args {
    /// Whether the pixel at `x`, `y` is left out of the comparison.
    fn ignores(&self, x: u32, y: u32) -> bool {
        self.ignore.is_some_and(|ignored| ignored.holds(x, y))
    }
}

fn main() -> ExitCode {
    let args = Args::parse();
    match compare(&args) {
        Ok(count) if count <= args.limit => ExitCode::SUCCESS,
        Ok(_) => ExitCode::from(1),
        Err(error) => {
            eprintln!("compare-captures: {error:#}");
            ExitCode::from(2)
        }
    }
}

/// Print the comparison and return the count of differing pixels.
fn compare(args: &Args) -> Result<u64> {
    let before = picture(&args.before)?;
    let after = picture(&args.after)?;
    if before.dimensions() != after.dimensions() {
        bail!(
            "{} is {}x{} and {} is {}x{}",
            args.before.display(),
            before.width(),
            before.height(),
            args.after.display(),
            after.width(),
            after.height()
        );
    }
    let mut count = 0;
    let mut largest = 0;
    let mut largest_at = None;
    let mut by_size = [0u64; SIZES.len()];
    let mut bounds: Option<Rectangle> = None;
    let differs = |x, y| !args.ignores(x, y) && difference(&before, &after, x, y) > args.threshold;
    for (x, y, _) in before.enumerate_pixels() {
        if args.ignores(x, y) {
            continue;
        }
        let difference = difference(&before, &after, x, y);
        if difference > largest {
            largest = difference;
            largest_at = Some((x, y));
        }
        if difference > 0 {
            by_size[size_index(difference)] += 1;
        }
        if difference > args.threshold {
            count += 1;
            bounds = Some(match bounds {
                None => Rectangle {
                    x,
                    y,
                    width: 1,
                    height: 1,
                },
                Some(seen) => {
                    let (left, top) = (seen.x.min(x), seen.y.min(y));
                    let right = (seen.x + seen.width).max(x + 1);
                    let bottom = (seen.y + seen.height).max(y + 1);
                    Rectangle {
                        x: left,
                        y: top,
                        width: right - left,
                        height: bottom - top,
                    }
                }
            });
        }
    }
    let ignored = args
        .ignore
        .map_or_else(|| "none".to_owned(), |ignored| ignored.to_string());
    println!(
        "threshold: {}, limit: {}, ignored: {ignored}",
        args.threshold, args.limit
    );
    println!("differing pixels: {count}");
    match largest_at {
        Some((x, y)) => println!("largest difference: {largest} at {x},{y}"),
        None => println!("largest difference: 0"),
    }
    match bounds {
        Some(bounds) => println!("bounding box: {bounds}"),
        None => println!("bounding box: none"),
    }
    let sizes = SIZES
        .iter()
        .zip(by_size)
        .filter(|&(_, pixels)| pixels > 0)
        .map(|(&(low, high), pixels)| {
            if low == high {
                format!("{low}: {pixels}")
            } else {
                format!("{low}-{high}: {pixels}")
            }
        })
        .collect::<Vec<_>>();
    if sizes.is_empty() {
        println!("changed pixels by size: none");
    } else {
        println!("changed pixels by size: {}", sizes.join(", "));
    }
    if let (Some(before), Some(after)) = (built(&args.before), built(&args.after)) {
        if before == after {
            println!(
                "executables: the same, sha256 {before}; these captures cannot show a change between builds"
            );
        } else {
            println!("executables: different");
        }
    }
    if let Some(path) = &args.crop {
        match largest_at {
            Some(place) => {
                let window = window(place, before.dimensions());
                crop(&before, &after, window, differs)
                    .save_with_format(path, image::ImageFormat::Png)
                    .with_context(|| format!("cannot write {}", path.display()))?;
                println!("crop: {} shows {window}", path.display());
            }
            None => println!("crop: none, no pixel changed"),
        }
    }
    Ok(count)
}

/// The sizes a differing pixel is counted by: its largest channel difference, in
/// ranges that double.
const SIZES: [(u8, u8); 8] = [
    (1, 1),
    (2, 3),
    (4, 7),
    (8, 15),
    (16, 31),
    (32, 63),
    (64, 127),
    (128, 255),
];

/// The index in [`SIZES`] of a difference above 0: its highest set bit.
fn size_index(difference: u8) -> usize {
    7 - difference.leading_zeros() as usize
}

/// The largest difference in red, green, blue or transparency at `x`, `y`.
fn difference(before: &RgbaImage, after: &RgbaImage, x: u32, y: u32) -> u8 {
    before
        .get_pixel(x, y)
        .0
        .iter()
        .zip(after.get_pixel(x, y).0)
        .map(|(&first, second)| first.abs_diff(second))
        .max()
        .unwrap_or(0)
}

/// How many pixels square the crop's window is at most.
const WINDOW: u32 = 32;
/// How many times larger the crop draws each pixel.
const SCALE: u32 = 4;
/// How many black columns stand between the crop's panels.
const GAP: u32 = 4;
/// The colour of a differing pixel in the crop's third panel.
const MARK: Rgba<u8> = Rgba([255, 0, 255, 255]);

/// The window around `place`: centred on it where the picture allows, and otherwise
/// moved inside the picture.
fn window((x, y): (u32, u32), (width, height): (u32, u32)) -> Rectangle {
    let side = |at: u32, length: u32| {
        let span = WINDOW.min(length);
        (at.saturating_sub(WINDOW / 2).min(length - span), span)
    };
    let ((left, width), (top, height)) = (side(x, width), side(y, height));
    Rectangle {
        x: left,
        y: top,
        width,
        height,
    }
}

/// Before, after, and the pixels that `differs` marked on after in grey, side by side,
/// all opaque.
fn crop(
    before: &RgbaImage,
    after: &RgbaImage,
    window: Rectangle,
    differs: impl Fn(u32, u32) -> bool,
) -> RgbaImage {
    let panel = window.width * SCALE;
    let mut crop = RgbaImage::from_pixel(
        3 * panel + 2 * GAP,
        window.height * SCALE,
        Rgba([0, 0, 0, 255]),
    );
    for (x, y) in (0..window.height)
        .flat_map(|y| (0..window.width).map(move |x| (window.x + x, window.y + y)))
    {
        let opaque = |picture: &RgbaImage| {
            let [red, green, blue, _] = picture.get_pixel(x, y).0;
            Rgba([red, green, blue, 255])
        };
        let [red, green, blue, _] = after.get_pixel(x, y).0.map(u32::from);
        let grey = u8::try_from((red * 299 + green * 587 + blue * 114) / 1000).unwrap_or(u8::MAX);
        let marked = if differs(x, y) {
            MARK
        } else {
            Rgba([grey, grey, grey, 255])
        };
        for (index, colour) in (0u32..).zip([opaque(before), opaque(after), marked]) {
            let left = index * (panel + GAP) + (x - window.x) * SCALE;
            let top = (y - window.y) * SCALE;
            for (dx, dy) in (0..SCALE).flat_map(|dy| (0..SCALE).map(move |dx| (dx, dy))) {
                crop.put_pixel(left + dx, top + dy, colour);
            }
        }
    }
    crop
}

/// The SHA-256 of the executable that made a capture, from the `held-start` record
/// of its case: `<case>.record` beside `<case>.<name>`, the longest such case first.
fn built(capture: &Path) -> Option<String> {
    let directory = capture.parent()?;
    let name = capture.file_name()?.to_str()?;
    let record = name
        .match_indices('.')
        .rev()
        .map(|(end, _)| directory.join(format!("{}.record", &name[..end])))
        .find(|record| record.is_file())?;
    let text = std::fs::read_to_string(record).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix("executable: "))
        .and_then(|executable| executable.rsplit_once(" sha256 "))
        .map(|(_, digest)| digest.to_owned())
}

fn picture(path: &PathBuf) -> Result<RgbaImage> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    // Judged by its contents, not its name.
    if image::guess_format(&bytes).ok() != Some(image::ImageFormat::Png) {
        bail!("{} is not a PNG", path.display());
    }
    Ok(
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .with_context(|| format!("cannot decode {}", path.display()))?
            .into_rgba8(),
    )
}
