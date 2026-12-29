//! Hands the owner one drawing request at a time and files what they download.
//! It never drives the browser. The owner attaches, sends and downloads.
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

/// Runs the tool for whoever typed the game's command, whose first argument picks a request or
/// lists them all. `app` is the name on the desktop's notifications, and `requests` the folder
/// with a folder for each request. It reads what is typed until the request is done.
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
        None => match all.iter().find(|r| r.drawing().is_none()) {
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
    if let Some(done) = request.drawing() {
        bail!("{} is already drawn: {}", request.name, done.display());
    }
    Ok(request)
}

fn list(all: &[Request]) -> Result<()> {
    let (mut drawn, mut failed) = (0, 0);
    for r in all {
        let done = r.drawing().is_some();
        println!("{}  {}", if done { "drawn  " } else { "waiting" }, r.name);
        drawn += usize::from(done);
        failed += r.failed_sends();
    }
    println!("\nSends used: {} ({failed} failed)", drawn + failed);
    Ok(())
}

fn hand_over(app: &str, request: &Request, all: &[Request]) -> Result<()> {
    let sent = request.check()?;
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
  3. When the picture appears, choose Download full size.\n
  c  copy the prompt again             o  open Gemini and the folder again
  f  Gemini failed, so count the send  l  use a picture I already downloaded
  q  stop, and carry on later          (type the letter, then Enter)\n
Waiting for the download. I'll rename it, file it and close.",
        request.pictures()?.len()
    );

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
            Some(n) if held.len() > 1 => match n.parse::<usize>() {
                Ok(n) if (1..=held.len()).contains(&n) => chosen = Some(held.swap_remove(n - 1)),
                _ => println!("Type a number from 1 to {}.", held.len()),
            },
            _ => (),
        }

        let mut fresh = Vec::new();
        for file in arrived {
            match Picture::read(&file) {
                Ok(p) => match all.iter().find(|r| r.holds(&p)) {
                    Some(r) => println!(
                        "{} is the same picture as {}. Still waiting.",
                        p.name(),
                        r.name
                    ),
                    None => fresh.push(p),
                },
                Err(e) => println!("Could not read {} ({e}). Still waiting.", file.display()),
            }
        }
        if !fresh.is_empty() {
            held = fresh;
            if held.len() > 1 {
                println!("Several pictures arrived. Type the number of the right one:");
                for (i, p) in held.iter().enumerate() {
                    println!("  {}  {}, {}", i + 1, p.name(), p.size());
                }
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
            let saved = request.receive(&picture, &sent)?;
            println!("\nSaved {} as\n{}", picture.size(), saved.display());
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
