//! Hands the owner one drawing request at a time and files what they download from Gemini's web
//! chat, on a GNOME desktop. It never drives the browser and calls no service: the owner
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
//! attempt gets a folder of its own. `failed-sends.txt` counts the times that the owner said
//! Gemini had failed. Keep the game's folder out of Git where the pictures aren't to be published.
//!
//! # The command
//!
//! Without a word after it, the game's command hands over the first request, by name, that lacks
//! a picture. With a request's name, or a part that only one name has, it hands over that one, and
//! `list` shows them all with the sends used. A folder that isn't there holds no requests.
//!
//! It copies the prompt, opens Gemini and the pictures, and waits for a new
//! `Gemini_Generated_Image` in Downloads. With several names each download gets the next one, and
//! a number that the owner types puts another name first. A picture that looks like a preview, or
//! several that arrive together, wait for the owner's word. A picture that was filed already is
//! left alone. A download is removed from Downloads once its copy has been read back. When the
//! last one is there, the window with the pictures closes, unless it has other tabs.
//!
//! # What it needs
//!
//! `xdg-open`, `xdg-user-dir` and GNOME's file manager, `nautilus`: without one of them it stops.
//! It copies with `wl-copy` and `wl-paste` from `wl-clipboard`, and opens the prompt as text where
//! they fail. It closes the window through `busctl`, or asks the owner to. `notify-send` may be
//! missing.
//!
//! The tests run the whole program against stand-ins for these. None holds Gemini's page, the
//! names that it gives its downloads, or the real file manager.
mod desktop;
mod inbox;
mod request;

use anyhow::{Result, bail, ensure};
use inbox::Inbox;
use request::{Picture, Request};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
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
        let filed = request.drawings.iter().filter_map(|it| request.filed(it));
        let filed: Vec<_> = filed.map(|it| it.display().to_string()).collect();
        bail!("{} is already drawn: {}", request.name, filed.join("\n"));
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
    let Some(next) = request.next(0) else {
        return Ok(());
    };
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
        request.attachments()?.len(),
        what_to_download(request)
    );
    let mut filing = Filing {
        app,
        request,
        all,
        sent,
        next,
        held: Vec::new(),
    };
    filing.say_what_is_next();
    while request.next(0).is_some() {
        let typed = match keys.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => Some(line),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => bail!("Run this in a terminal."),
        };
        // A typed answer belongs to the question on the screen. Without a question, a picture
        // that is landing was downloaded before the word was typed, so it comes first.
        let asked = !filing.held.is_empty();
        if typed.is_some() && !asked {
            filing.arrive(inbox.all_settled()?)?;
        }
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
            Some("l") => {
                let mut missed = inbox.landed_since(request.written()?)?;
                if !request.is_for_several() {
                    missed = missed.pop().into_iter().collect();
                }
                if missed.is_empty() {
                    println!("No Gemini picture has arrived since this drawing was prepared.");
                }
                filing.arrive(missed)?;
            }
            Some(answer) if asked || filing.held.is_empty() => filing.answer(answer)?,
            _ => (),
        }
        filing.arrive(inbox.settled()?)?;
    }

    if let Err(e) = desktop::close_folder(&request.images_dir()) {
        println!("Please close the picture folder yourself ({e:#}).");
    }
    desktop::notify(
        app,
        &format!("{} is saved. You can close the Gemini tab.", request.name),
    );
    Ok(())
}

/// The downloads of one request, on their way to their names.
struct Filing<'a> {
    app: &'a str,
    request: &'a Request,
    all: &'a [Request],
    sent: String,
    /// The drawing that the next download is.
    next: usize,
    /// Pictures that need a word from the owner, in the order in which they came: one that looks
    /// small, or several at once.
    held: Vec<Picture>,
}

impl Filing<'_> {
    fn wanted(&self) -> &str {
        &self.request.drawings[self.next]
    }

    fn say_what_is_next(&self) {
        if self.request.is_for_several() {
            println!("The next download is {}.", self.wanted());
        }
    }

    /// Files a full-size picture that comes alone, and asks about any others. Whatever is asked
    /// about stays in the question until it has a name.
    fn arrive(&mut self, files: Vec<PathBuf>) -> Result<()> {
        let mut fresh: Vec<Picture> = Vec::new();
        for file in files {
            if self.held.iter().any(|it| it.is_at(&file)) {
                continue;
            }
            match Picture::read(&file) {
                Ok(picture) => {
                    let filed = self.all.iter().find_map(|it| it.holds(&picture));
                    let mut others = self.held.iter().chain(&fresh);
                    let other = others.find(|it| it.is_the_same_as(&picture));
                    match filed.map(str::to_owned).or(other.map(Picture::name)) {
                        Some(same) => println!(
                            "{} is the same picture as {same}. Still waiting.",
                            picture.name()
                        ),
                        None => fresh.push(picture),
                    }
                }
                Err(e) => println!("Could not read {} ({e}). Still waiting.", file.display()),
            }
        }
        if fresh.is_empty() {
            return Ok(());
        }
        // After a preview comes the full size of the same picture.
        self.held.retain(|it| !it.looks_like_a_preview());
        self.held.append(&mut fresh);
        match &self.held[..] {
            [one] if !one.looks_like_a_preview() => self.file(0)?,
            _ => self.ask(),
        }
        Ok(())
    }

    fn ask(&self) {
        let wanted = self.wanted();
        match &self.held[..] {
            [] => (),
            [one] if one.looks_like_a_preview() => println!(
                "{} is only {}, so it may be the preview. Choose Download full size, or press Enter to keep it.",
                one.name(),
                one.size()
            ),
            [one] => println!("Press Enter to file {} as {wanted}.", one.name()),
            several => {
                println!(
                    "Several pictures arrived. Type the number of {wanted}, or 0 if it is none of them:"
                );
                for (i, p) in several.iter().enumerate() {
                    println!("  {}  {}, {}", i + 1, p.name(), p.size());
                }
            }
        }
    }

    /// Enter keeps the one picture that is held. A number picks one of several, and otherwise the
    /// name for the next download.
    fn answer(&mut self, typed: &str) -> Result<()> {
        match (typed, self.held.len()) {
            ("", 1) => self.file(0)?,
            (_, 2..) => match number_or_say(typed, 0..=self.held.len()) {
                Some(0) => self.none_of_them(),
                Some(n) => self.file(n - 1)?,
                None => (),
            },
            ("", _) => (),
            _ if self.request.is_for_several() => {
                if let Some(n) = number_or_say(typed, 1..=self.request.drawings.len()) {
                    self.name_next(n - 1);
                }
            }
            _ => (),
        }
        Ok(())
    }

    fn name_next(&mut self, drawing: usize) {
        let name = &self.request.drawings[drawing];
        if self.request.filed(name).is_some() {
            println!("{name} is already here.");
        } else {
            self.next = drawing;
            self.say_what_is_next();
            self.ask();
        }
    }

    /// Asks for the name after this one, or waits on where no other is to come.
    fn none_of_them(&mut self) {
        match self.request.next(self.next + 1) {
            Some(other) if other != self.next => {
                self.next = other;
                self.ask();
            }
            _ => {
                self.held.clear();
                println!("Still waiting for {}.", self.wanted());
            }
        }
    }

    fn file(&mut self, held: usize) -> Result<()> {
        let picture = self.held.remove(held);
        let drawing = self.wanted().to_owned();
        let saved = self.request.receive(&drawing, &picture, &self.sent)?;
        println!("\nSaved {} as\n{}", picture.size(), saved.display());
        if let Some(next) = self.request.next(self.next) {
            self.next = next;
            self.say_what_is_next();
            let next = self.wanted();
            desktop::notify(self.app, &format!("{drawing} is saved. Next: {next}."));
            self.ask();
        }
        Ok(())
    }
}

/// The third step, with the names in the order in which the chat gives the pictures.
fn what_to_download(request: &Request) -> String {
    if !request.is_for_several() {
        return "When the picture appears, choose Download full size.".to_owned();
    }
    let mut step =
        String::from("When the pictures appear, choose Download full size on each, in this order:");
    for (i, drawing) in request.drawings.iter().enumerate() {
        let here = request.filed(drawing).is_some();
        let here = if here { "  (already here)" } else { "" };
        step += &format!("\n       {}  {drawing}{here}", i + 1);
    }
    step + "\n     For another order, wait until the last one is saved, type a number and then download."
}

/// The number that was typed. If it is none of these, says which would do.
fn number_or_say(typed: &str, these: RangeInclusive<usize>) -> Option<usize> {
    let number = typed.parse().ok().filter(|n| these.contains(n));
    if number.is_none() {
        println!("Type a number from {} to {}.", these.start(), these.end());
    }
    number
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
