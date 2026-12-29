//! Hands the owner one drawing request at a time and files what they download from Gemini's web
//! chat, on a Linux desktop. It never drives the browser and calls no service: the owner
//! attaches the pictures, sends the prompt and downloads what comes back.
//!
//! A game gives it a name and a folder of its own, from a program that it starts in a terminal:
//!
//! ```no_run
//! use std::{path::Path, process::ExitCode};
//!
//! fn main() -> ExitCode {
//!     unfolded_drawing_requests::run("Chess Unfolded", Path::new("local/drawings"))
//! }
//! ```
//!
//! # A request
//!
//! Each folder in the game's folder that holds a `prompt.txt` is a request, for one chat:
//!
//! - **`prompt.txt`** is what the owner pastes.
//! - **`images/`** holds the pictures to attach. Their names start `01-`, `02-` and so on.
//! - **`names.txt`** is only for a chat that gives several pictures: a name for each, one to a
//!   line, in the order in which the prompt asks for them. Without it the request is for one
//!   picture, which gets the folder's name.
//!
//! A drawing arrives in the folder under its name, with the bytes that were downloaded, and
//! `receipt.txt` says of each what was sent for it. Nothing filed is ever replaced: a second
//! attempt gets a folder of its own.
//!
//! # The command
//!
//! Without a word after it, the game's command hands over the first request, by name, that lacks
//! a picture. Any part of a name picks that request, and `list` shows them all with the sends
//! used. It copies the prompt, opens Gemini and the pictures, and waits for a new
//! `Gemini_Generated_Image` in Downloads. With several names each download gets the next one, and
//! a number that the owner types puts another name first. A picture that looks like a preview, or
//! several that arrive together, wait for the owner's word. A picture that was filed already is
//! left alone. A download is removed from Downloads once its copy has been read back. When the
//! last one is there, the folder of pictures closes.
//!
//! # What it needs
//!
//! `xdg-open`, `xdg-user-dir`, `notify-send`, GNOME's file manager with `busctl`, and `wl-copy`
//! and `wl-paste` from `wl-clipboard`. Without the clipboard it opens the prompt as text, and
//! without an answer from the file manager it asks the owner to close the folder.
//!
//! The tests run the whole program against stand-ins for these. None holds Gemini's page, the
//! names that it gives its downloads, or the real file manager.
mod desktop;
mod inbox;
mod request;

use anyhow::{Result, bail, ensure};
use inbox::Inbox;
use request::{Picture, Request};
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

/// Runs the whole command, with the first argument of this process as its word, and says on the
/// terminal what went wrong if it fails. `app` is the game's name on the desktop's notifications,
/// and `requests` the folder with a folder for each request. While it waits it reads what is
/// typed.
pub fn run(app: &str, requests: &Path) -> ExitCode {
    match start(app, requests) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e:?}");
            ExitCode::FAILURE
        }
    }
}

fn start(app: &str, requests: &Path) -> Result<()> {
    let all = Request::all(requests)?;
    match std::env::args().nth(1) {
        Some(word) if word == "list" => list(&all),
        Some(word) => hand_over(app, choose(&all, &word)?, &all),
        None => match all.iter().find(|r| r.next(0).is_some()) {
            Some(next) => hand_over(app, next, &all),
            None => {
                println!("Nothing is waiting to be drawn.");
                Ok(())
            }
        },
    }
}

fn choose<'a>(all: &'a [Request], word: &str) -> Result<&'a Request> {
    let word = word.to_lowercase();
    let exact = all.iter().find(|r| r.name.to_lowercase() == word);
    let close: Vec<_> = all
        .iter()
        .filter(|r| r.name.to_lowercase().contains(&word))
        .collect();
    let request = match (exact, &close[..]) {
        (Some(r), _) => r,
        (None, [r]) => *r,
        (None, []) => bail!("No drawing is called {word}. Use list to see them."),
        _ => bail!("{word} fits several drawings. Use list to see their full names."),
    };
    if request.next(0).is_none() {
        let folder = request.images_dir();
        let folder = folder.parent().unwrap_or(&folder).display();
        bail!("{} is already drawn, in {folder}", request.name);
    }
    Ok(request)
}

fn list(all: &[Request]) -> Result<()> {
    let (mut answered, mut failed) = (0, 0);
    for r in all {
        let here = r.drawings.iter().filter(|it| r.filed(it).is_some()).count();
        let of = r.drawings.len();
        let word = if here == of { "drawn  " } else { "waiting" };
        let part = if (1..of).contains(&here) {
            format!(" ({here} of {of})")
        } else {
            String::new()
        };
        println!("{word}  {}{part}", r.name);
        answered += usize::from(here > 0);
        failed += r.failed_sends();
    }
    println!("\nSends used: {} ({failed} failed)", answered + failed);
    Ok(())
}

fn hand_over(app: &str, request: &Request, all: &[Request]) -> Result<()> {
    let sent = request.check()?;
    let Some(mut next) = request.next(0) else {
        return Ok(());
    };
    let several = request.drawings.len() > 1;
    // Watch first, so nothing downloaded after this point can be missed.
    let mut inbox = Inbox::open(desktop::downloads()?)?;
    let keys = keyboard();

    println!("\n{}\n", request.name);
    offer_prompt(request);
    open_both(request)?;
    println!(
        "\n  1. Drag all the pictures from the folder into Gemini ({} in total). Ctrl+A picks them all.
     Check that they land in order, 01 first.
  2. Click the message box, press Ctrl+V and send.
  3. {}\n
  c  copy the prompt again             o  open Gemini and the folder again
  f  Gemini failed, so count the send  l  use a picture I already downloaded
  q  stop, and carry on later          (type the letter, then Enter)\n
Waiting for the download. I'll rename it, file it and close.",
        request.pictures()?.len(),
        what_to_download(request)
    );
    if several {
        println!("The next download is {}.", request.drawings[next]);
    }

    // Pictures that need a word from the owner: one that looks small, or several at once.
    let mut held: Vec<Picture> = Vec::new();
    loop {
        let typed = match keys.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => Some(line),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => bail!("Run this in a terminal."),
        };
        let mut arrived = inbox.settled()?;
        let mut chosen = None;
        match typed.as_deref() {
            Some("q") => {
                println!("Stopped. Run the same command to carry on.");
                return Ok(());
            }
            Some("c") => offer_prompt(request),
            Some("o") => open_both(request)?,
            Some("f") => {
                request.record_failed_send()?;
                println!("Counted. Send the same prompt again, or type q to stop.");
            }
            Some("l") => match inbox.latest_since(request.written()?)? {
                Some(file) => arrived.push(file),
                None => println!("No Gemini picture has arrived since this drawing was prepared."),
            },
            Some("") if held.len() == 1 => chosen = held.pop(),
            Some(n) if held.len() > 1 => {
                chosen = number(n, held.len()).map(|n| held.swap_remove(n));
            }
            Some(n) if several && !n.is_empty() => {
                if let Some(n) = number(n, request.drawings.len()) {
                    let drawing = &request.drawings[n];
                    if request.filed(drawing).is_some() {
                        println!("{drawing} is already here.");
                    } else {
                        next = n;
                        println!("The next download is {drawing}.");
                    }
                }
            }
            _ => (),
        }

        let mut fresh = Vec::new();
        for file in arrived {
            match Picture::read(&file) {
                Ok(p) => match all.iter().find_map(|r| r.holds(&p)) {
                    Some(drawing) => println!(
                        "{} is the same picture as {drawing}. Still waiting.",
                        p.name()
                    ),
                    None => fresh.push(p),
                },
                Err(e) => println!("Could not read {} ({e}). Still waiting.", file.display()),
            }
        }
        if !fresh.is_empty() {
            held = fresh;
            if held.len() > 1 {
                which(&held, &request.drawings[next]);
            } else if held[0].looks_like_a_preview() {
                println!(
                    "That one is only {}, so it may be the preview. Choose Download full size, or press Enter to keep it.",
                    held[0].size()
                );
            } else {
                chosen = held.pop();
            }
        }
        if let Some(picture) = chosen {
            let drawing = &request.drawings[next];
            let saved = request.receive(drawing, &picture, &sent)?;
            println!("\nSaved {} as\n{}", picture.size(), saved.display());
            if let Some(waiting) = request.next(next) {
                next = waiting;
                let waiting = &request.drawings[next];
                println!("The next download is {waiting}.");
                desktop::notify(app, &format!("{drawing} is saved. Next: {waiting}."));
                match &held[..] {
                    [] => (),
                    [one] => println!("Press Enter to file {} as {waiting}.", one.name()),
                    _ => which(&held, waiting),
                }
                continue;
            }
            if let Err(e) = desktop::close_folder(&request.images_dir()) {
                println!("Please close the picture folder yourself ({e:#}).");
            }
            desktop::notify(
                app,
                &format!("{} is saved. You can close the Gemini tab.", request.name),
            );
            return Ok(());
        }
    }
}

/// The third step, with the names in the order in which the chat gives the pictures.
fn what_to_download(request: &Request) -> String {
    let [_, _, ..] = &request.drawings[..] else {
        return "When the picture appears, choose Download full size.".to_owned();
    };
    let mut step =
        String::from("When the pictures appear, choose Download full size on each, in this order:");
    for (i, drawing) in request.drawings.iter().enumerate() {
        let here = request.filed(drawing).is_some();
        let here = if here { "  (already here)" } else { "" };
        step += &format!("\n       {}  {drawing}{here}", i + 1);
    }
    step + "\n     For another order, type a picture's number before you download it."
}

/// The place in a list that somebody typed, counted from 0.
fn number(typed: &str, most: usize) -> Option<usize> {
    let number = typed.parse::<usize>().ok();
    let number = number.filter(|n| (1..=most).contains(n));
    if number.is_none() {
        println!("Type a number from 1 to {most}.");
    }
    number.map(|n| n - 1)
}

fn which(held: &[Picture], drawing: &str) {
    println!("Several pictures arrived. Type the number of {drawing}:");
    for (i, p) in held.iter().enumerate() {
        println!("  {}  {}, {}", i + 1, p.name(), p.size());
    }
}

fn offer_prompt(request: &Request) {
    match desktop::copy(&request.prompt) {
        Ok(()) => println!("The prompt is on your clipboard."),
        Err(e) => {
            println!(
                "I couldn't copy the prompt ({e:#}). I opened {} so you can copy it by hand.",
                request.prompt_file().display()
            );
            let _ = desktop::open(request.prompt_file());
        }
    }
}

fn open_both(request: &Request) -> Result<()> {
    let folder = request.images_dir();
    ensure!(folder.is_dir(), "Missing {}", folder.display());
    desktop::open("https://gemini.google.com/app")?;
    desktop::open_folder(&folder)
}

fn keyboard() -> Receiver<String> {
    let (send, keys) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if send.send(line.trim().to_lowercase()).is_err() {
                break;
            }
        }
    });
    keys
}
