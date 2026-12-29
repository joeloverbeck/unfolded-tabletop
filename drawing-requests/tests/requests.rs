//! Runs the real program against stand-ins for the browser, the clipboard and Downloads.
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Only a failing test waits this long.
const PATIENCE: Duration = Duration::from_secs(30);

struct Desk {
    dir: TempDir,
}
struct Running {
    child: Child,
    keys: ChildStdin,
    screen: Arc<Mutex<String>>,
}

impl Desk {
    fn new() -> Self {
        let desk = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for d in ["bin", "requests", "Downloads"] {
            fs::create_dir(desk.at(d)).unwrap();
        }
        desk.tool("xdg-user-dir", "echo \"$DESK/Downloads\"");
        desk.tool("xdg-open", "echo \"$1\" >> \"$DESK/opened\"");
        desk.tool("nautilus", "echo \"$2\" >> \"$DESK/opened\"");
        desk.windows("{}");
        desk.tool("notify-send", "echo \"$*\" >> \"$DESK/notified\"");
        desk.tool("wl-copy", "cat > \"$DESK/clipboard\"");
        desk.tool("wl-paste", "cat \"$DESK/clipboard\"");
        desk
    }
    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }
    fn tool(&self, name: &str, body: &str) {
        let file = self.at("bin").join(name);
        fs::write(&file, format!("#!/bin/bash\n{body}\n")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
    /// Answers as GNOME's file manager does: each window, with the folders in its tabs.
    fn windows(&self, folders: &str) {
        fs::write(
            self.at("windows"),
            format!(r#"{{"type":"a{{sas}}","data":{folders}}}"#),
        )
        .unwrap();
        self.tool(
            "busctl",
            r#"case "$*" in
*get-property*OpenWindowsWithLocations*) cat "$DESK/windows" ;;
*Activate*close-current-view*) echo "$*" | grep -o '/org/gnome/Nautilus/window/[0-9]*' >> "$DESK/closed" ;;
*) exit 1 ;;
esac"#,
        );
    }
    fn request(&self, name: &str, prompt: &str, images: &[&str]) {
        let dir = self.at("requests").join(name);
        fs::create_dir_all(dir.join("images")).unwrap();
        fs::write(dir.join("prompt.txt"), prompt).unwrap();
        for i in images {
            fs::write(dir.join("images").join(i), i.as_bytes()).unwrap();
        }
    }
    /// The pictures that one chat gives for this request, in order.
    fn names(&self, request: &str, names: &str) {
        fs::write(self.at("requests").join(request).join("names.txt"), names).unwrap();
    }
    fn download(&self, name: &str, width: u32, height: u32) -> Vec<u8> {
        let bytes = picture(name, width, height);
        self.lands(name, &bytes);
        bytes
    }
    /// The browser writes under a temporary name, then renames it into place.
    fn lands(&self, name: &str, bytes: &[u8]) {
        let part = self.at("Downloads").join(format!("{name}.crdownload"));
        fs::write(&part, bytes).unwrap();
        fs::rename(part, self.at("Downloads").join(name)).unwrap();
    }
    fn draw(&self, args: &[&str]) -> Running {
        let path = format!("{}:/usr/bin:/bin", self.at("bin").display());
        let mut child = Command::new(env!("CARGO_BIN_EXE_draw"))
            .args(args)
            .env("PATH", path)
            .env("DESK", self.dir.path())
            .env("DRAW_REQUESTS", self.at("requests"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let screen = Arc::new(Mutex::new(String::new()));
        let (out, err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        for stream in [
            Box::new(out) as Box<dyn std::io::Read + Send>,
            Box::new(err),
        ] {
            let screen = screen.clone();
            thread::spawn(move || {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    screen.lock().unwrap().push_str(&(line + "\n"));
                }
            });
        }
        Running {
            keys: child.stdin.take().unwrap(),
            child,
            screen,
        }
    }
    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.at(path)).unwrap_or_default()
    }
}
impl Running {
    fn sees(&self, text: &str) {
        let start = Instant::now();
        while !self.screen.lock().unwrap().contains(text) {
            assert!(
                start.elapsed() < PATIENCE,
                "never showed {text:?}. Screen:\n{}",
                self.screen.lock().unwrap()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
    fn types(&mut self, line: &str) {
        writeln!(self.keys, "{line}").unwrap();
    }
    fn ends(mut self) -> (bool, String) {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                thread::sleep(Duration::from_millis(50));
                return (status.success(), self.screen.lock().unwrap().clone());
            }
            if start.elapsed() > PATIENCE {
                self.child.kill().unwrap();
                panic!("still running. Screen:\n{}", self.screen.lock().unwrap());
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}
fn picture(name: &str, width: u32, height: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(width, height, image::Rgb([name.len() as u8, 90, 40]))
        .write_to(&mut bytes, image::ImageFormat::Jpeg)
        .unwrap();
    bytes.into_inner()
}
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    v.sort();
    v
}

#[test]
fn hands_over_the_next_request_and_files_the_new_download() {
    let desk = Desk::new();
    desk.request(
        "5-A",
        "Draw the lighthouse.\n“Wide.”\n",
        &["01-tower.jpg", "02-lamp.jpg"],
    );
    desk.request("5-B", "Draw it in shadow.", &["01-face.jpg"]);
    desk.download("Gemini_Generated_Image_old.jpeg", 2720, 1530);

    let run = desk.draw(&[]);
    run.sees("Waiting for the download");
    assert_eq!(desk.read("clipboard"), "Draw the lighthouse.\n“Wide.”");
    let opened = desk.read("opened");
    assert!(opened.contains("https://gemini.google.com/app"));
    assert!(opened.contains(desk.at("requests/5-A/images").to_str().unwrap()));

    fs::write(desk.at("Downloads/holiday.jpg"), b"unrelated").unwrap();
    let sent = desk.download("Gemini_Generated_Image_new.jpeg", 2720, 1530);
    let (ok, _) = run.ends();
    assert!(ok);
    assert_eq!(fs::read(desk.at("requests/5-A/5-A.jpg")).unwrap(), sent);
    assert_eq!(
        names(&desk.at("Downloads")),
        ["Gemini_Generated_Image_old.jpeg", "holiday.jpg"]
    );
    assert!(desk.read("notified").contains("5-A"));

    let next = desk.draw(&[]);
    next.sees("5-B");
    next.sees("Waiting for the download");
    assert_eq!(desk.read("clipboard"), "Draw it in shadow.");
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn a_small_preview_waits_for_the_full_size_picture() {
    let desk = Desk::new();
    desk.request("5-A", "Draw.", &["01-a.jpg"]);
    let run = desk.draw(&[]);
    run.sees("Waiting for the download");
    desk.download("Gemini_Generated_Image_small.jpeg", 1024, 576);
    run.sees("1024 × 576");
    assert!(!desk.at("requests/5-A/5-A.jpg").exists());
    let full = desk.download("Gemini_Generated_Image_full.jpeg", 2720, 1530);
    assert!(run.ends().0);
    assert_eq!(fs::read(desk.at("requests/5-A/5-A.jpg")).unwrap(), full);
    assert_eq!(
        names(&desk.at("Downloads")),
        ["Gemini_Generated_Image_small.jpeg"]
    );
}

#[test]
fn enter_keeps_a_small_picture_anyway() {
    let desk = Desk::new();
    desk.request("5-A", "Draw.", &["01-a.jpg"]);
    let mut run = desk.draw(&[]);
    run.sees("Waiting for the download");
    let small = desk.download("Gemini_Generated_Image_small.jpeg", 1024, 576);
    run.sees("1024 × 576");
    run.types("");
    assert!(run.ends().0);
    assert_eq!(fs::read(desk.at("requests/5-A/5-A.jpg")).unwrap(), small);
}

#[test]
fn two_pictures_at_once_ask_which_one() {
    let desk = Desk::new();
    desk.request("5-A", "Draw.", &["01-a.jpg"]);
    let mut run = desk.draw(&[]);
    run.sees("Waiting for the download");
    // Made first, so that a slow machine cannot space out their arrival.
    let first = picture("1", 2720, 1530);
    let second = picture("22", 2688, 1512);
    desk.lands("Gemini_Generated_Image_1.jpeg", &first);
    desk.lands("Gemini_Generated_Image_22.jpeg", &second);
    run.sees("Type the number");
    run.types("2");
    assert!(run.ends().0);
    assert_eq!(fs::read(desk.at("requests/5-A/5-A.jpg")).unwrap(), second);
    assert_eq!(
        names(&desk.at("Downloads")),
        ["Gemini_Generated_Image_1.jpeg"]
    );
}

#[test]
fn without_a_working_clipboard_the_prompt_opens_as_text() {
    let desk = Desk::new();
    desk.request("5-A", "Draw.", &["01-a.jpg"]);
    desk.tool("wl-paste", "echo something else");
    let run = desk.draw(&[]);
    run.sees("Waiting for the download");
    run.sees("prompt.txt");
    assert!(desk.read("opened").contains("5-A/prompt.txt"));
}

#[test]
fn pictures_out_of_order_stop_before_anything_opens() {
    let desk = Desk::new();
    desk.request("5-A", "Draw.", &["01-a.jpg", "03-c.jpg"]);
    let (ok, screen) = desk.draw(&[]).ends();
    assert!(!ok);
    assert!(screen.contains("03-c.jpg"), "{screen}");
    assert_eq!(desk.read("opened") + &desk.read("clipboard"), "");
}

#[test]
fn a_picture_downloaded_while_the_app_was_closed_can_still_be_used() {
    let desk = Desk::new();
    desk.download("Gemini_Generated_Image_older.jpeg", 2720, 1530);
    thread::sleep(Duration::from_millis(30));
    desk.request("5-A", "Draw.", &["01-a.jpg"]);
    let mut run = desk.draw(&[]);
    run.sees("Waiting for the download");
    run.types("l");
    run.sees("No Gemini picture");
    run.types("q");
    assert!(run.ends().0);

    let missed = desk.download("Gemini_Generated_Image_missed.jpeg", 2720, 1530);
    let mut again = desk.draw(&[]);
    again.sees("Waiting for the download");
    again.types("l");
    assert!(again.ends().0);
    assert_eq!(fs::read(desk.at("requests/5-A/5-A.jpg")).unwrap(), missed);
}

#[test]
fn the_same_picture_is_not_filed_twice() {
    let desk = Desk::new();
    desk.request("5-A", "Draw.", &["01-a.jpg"]);
    desk.request("5-B", "Draw.", &["01-a.jpg"]);
    let run = desk.draw(&["a"]);
    run.sees("Waiting for the download");
    let first = desk.download("Gemini_Generated_Image_x.jpeg", 2720, 1530);
    assert!(run.ends().0);
    let run = desk.draw(&["b"]);
    run.sees("Waiting for the download");
    fs::write(
        desk.at("Downloads/Gemini_Generated_Image_x (1).jpeg"),
        first,
    )
    .unwrap();
    run.sees("same picture as 5-A");
    assert!(!desk.at("requests/5-B/5-B.jpg").exists());
}

#[test]
fn the_list_counts_every_send_including_failures() {
    let desk = Desk::new();
    desk.request("5-A", "Draw.", &["01-a.jpg"]);
    desk.request("5-B", "Draw.", &["01-a.jpg"]);
    let mut run = desk.draw(&[]);
    run.sees("Waiting for the download");
    run.types("f");
    run.sees("Counted");
    desk.download("Gemini_Generated_Image_x.jpeg", 2720, 1530);
    assert!(run.ends().0);
    let (ok, screen) = desk.draw(&["list"]).ends();
    assert!(ok);
    assert!(screen.contains("drawn    5-A"), "{screen}");
    assert!(screen.contains("waiting  5-B"), "{screen}");
    assert!(screen.contains("Sends used: 2 (1 failed)"), "{screen}");
}

#[test]
fn a_drawn_request_is_never_replaced_and_keeps_what_was_sent() {
    let desk = Desk::new();
    desk.request("5-A", "Draw the lighthouse.", &["01-a.jpg"]);
    let run = desk.draw(&[]);
    run.sees("Waiting for the download");
    desk.download("Gemini_Generated_Image_x.jpeg", 2720, 1530);
    assert!(run.ends().0);
    let receipt = desk.read("requests/5-A/receipt.txt");
    for part in [
        "Gemini_Generated_Image_x.jpeg",
        "2720 × 1530",
        "01-a.jpg",
        "Draw the lighthouse.",
    ] {
        assert!(receipt.contains(part), "{receipt}");
    }
    // sha256 of the bytes "01-a.jpg", worked out with sha256sum
    assert!(
        receipt.contains("08b7cb8594f16b19baba897be7dafa3912eaaaa17ca8d1900b24a0b5852d4491"),
        "{receipt}"
    );
    let (ok, screen) = desk.draw(&["5-A"]).ends();
    assert!(!ok);
    assert!(screen.contains("already drawn"), "{screen}");
    assert!(desk.draw(&[]).ends().1.contains("Nothing is waiting"));
}

#[test]
fn filing_a_drawing_closes_only_the_window_that_held_its_pictures() {
    let desk = Desk::new();
    desk.request("5-A côté", "Draw.", &["01-a.jpg"]);
    desk.request("5-B", "Draw.", &["01-a.jpg"]);
    let requests = format!("file://{}", desk.at("requests").display());
    desk.windows(&format!(
        r#"{{"/org/gnome/Nautilus/window/1":["{requests}/5-A%20c%C3%B4t%C3%A9/images"],
            "/org/gnome/Nautilus/window/2":["file:///home/someone/Documents"],
            "/org/gnome/Nautilus/window/3":["{requests}/5-A%20c%C3%B4t%C3%A9/images","file:///home/someone/Downloads"],
            "/org/gnome/Nautilus/window/4":["{requests}/5-B/images"],
            "/org/gnome/Nautilus/window/5":[]}}"#
    ));
    let run = desk.draw(&[]);
    run.sees("Waiting for the download");
    assert_eq!(desk.read("closed"), "");
    desk.download("Gemini_Generated_Image_x.jpeg", 2720, 1530);
    assert!(run.ends().0);
    assert_eq!(desk.read("closed"), "/org/gnome/Nautilus/window/1\n");
}

#[test]
fn a_silent_file_manager_does_not_spoil_a_filed_drawing() {
    let desk = Desk::new();
    desk.request("5-A", "Draw.", &["01-a.jpg"]);
    desk.tool("busctl", "exit 1");
    let run = desk.draw(&[]);
    run.sees("Waiting for the download");
    desk.download("Gemini_Generated_Image_x.jpeg", 2720, 1530);
    let (ok, screen) = run.ends();
    assert!(ok, "{screen}");
    assert!(desk.at("requests/5-A/5-A.jpg").exists());
    assert!(
        screen.contains("close the picture folder yourself"),
        "{screen}"
    );
}

/// Issue #317: "a request can name several pictures that one chat gives, in order. Each download
/// gets the next name [...] and the request is done when all are there."
#[test]
fn each_picture_of_one_chat_gets_its_own_name() {
    let desk = Desk::new();
    desk.request("lea-B", "Draw her twice.", &["01-lea.png"]);
    desk.names("lea-B", "lea-worried\nlea-furious\n");
    let folder = format!("file://{}/lea-B/images", desk.at("requests").display());
    desk.windows(&format!(
        r#"{{"/org/gnome/Nautilus/window/1":["{folder}"]}}"#
    ));
    let run = desk.draw(&[]);
    run.sees("The next download is lea-worried.");
    let worried = desk.download("Gemini_Generated_Image_1.jpeg", 1790, 2240);
    run.sees("The next download is lea-furious.");
    assert_eq!(desk.read("closed"), "");
    let furious = desk.download("Gemini_Generated_Image_22.jpeg", 1792, 2240);
    assert!(run.ends().0);

    let filed = |name: &str| fs::read(desk.at("requests/lea-B").join(name)).unwrap();
    assert_eq!(filed("lea-worried.jpg"), worried);
    assert_eq!(filed("lea-furious.jpg"), furious);
    assert_eq!(names(&desk.at("Downloads")), [""; 0]);
    assert_eq!(desk.read("closed"), "/org/gnome/Nautilus/window/1\n");
    let receipt = desk.read("requests/lea-B/receipt.txt");
    for part in [
        "lea-worried.jpg",
        "Image_1.jpeg",
        "lea-furious.jpg",
        "Image_22.jpeg",
    ] {
        assert!(receipt.contains(part), "{receipt}");
    }
    assert!(desk.draw(&[]).ends().1.contains("Nothing is waiting"));
}

/// Issue #317: "the owner can type a number to file the next one under another".
#[test]
fn a_number_files_the_next_download_under_another_name() {
    let desk = Desk::new();
    desk.request("lea-B", "Draw.", &["01-lea.png"]);
    desk.names("lea-B", "lea-worried\nlea-annoyed\nlea-furious\n");
    let mut run = desk.draw(&[]);
    run.sees("The next download is lea-worried.");
    run.types("4");
    run.sees("Type a number from 1 to 3.");
    run.types("3");
    run.sees("The next download is lea-furious.");
    let furious = desk.download("Gemini_Generated_Image_1.jpeg", 1790, 2240);
    run.sees("lea-furious.jpg");
    run.types("3");
    run.sees("lea-furious is already here.");
    let worried = desk.download("Gemini_Generated_Image_2.jpeg", 1792, 2240);
    run.sees("The next download is lea-annoyed.");
    let annoyed = desk.download("Gemini_Generated_Image_3.jpeg", 1794, 2240);
    assert!(run.ends().0);
    for (name, picture) in [
        ("worried", worried),
        ("annoyed", annoyed),
        ("furious", furious),
    ] {
        let filed = desk.at(&format!("requests/lea-B/lea-{name}.jpg"));
        assert!(fs::read(filed).unwrap() == picture, "{name}");
    }
}

#[test]
fn a_request_stopped_half_way_goes_on_with_the_pictures_it_lacks() {
    let desk = Desk::new();
    desk.request("lea-B", "Draw.", &["01-lea.png"]);
    desk.names("lea-B", "lea-worried\nlea-furious\n");
    let mut run = desk.draw(&[]);
    run.sees("The next download is lea-worried.");
    desk.download("Gemini_Generated_Image_1.jpeg", 1790, 2240);
    run.sees("The next download is lea-furious.");
    run.types("q");
    assert!(run.ends().0);
    let (_, screen) = desk.draw(&["list"]).ends();
    assert!(screen.contains("waiting  lea-B (1 of 2)"), "{screen}");
    assert!(screen.contains("Sends used: 1 (0 failed)"), "{screen}");

    let run = desk.draw(&[]);
    run.sees("lea-worried  (already here)");
    run.sees("The next download is lea-furious.");
    desk.download("Gemini_Generated_Image_2.jpeg", 1792, 2240);
    assert!(run.ends().0);
    assert!(desk.at("requests/lea-B/lea-furious.jpg").exists());
}

#[test]
fn two_pictures_at_once_can_both_be_filed() {
    let desk = Desk::new();
    desk.request("lea-B", "Draw.", &["01-lea.png"]);
    desk.names("lea-B", "lea-worried\nlea-furious\n");
    let mut run = desk.draw(&[]);
    run.sees("The next download is lea-worried.");
    let furious = picture("1", 1790, 2240);
    let worried = picture("22", 1792, 2240);
    desk.lands("Gemini_Generated_Image_1.jpeg", &furious);
    desk.lands("Gemini_Generated_Image_22.jpeg", &worried);
    run.sees("Type the number of lea-worried");
    run.types("2");
    run.sees("Press Enter to file Gemini_Generated_Image_1.jpeg as lea-furious");
    run.types("");
    assert!(run.ends().0);
    let filed = |name: &str| fs::read(desk.at("requests/lea-B").join(name)).unwrap();
    assert!(filed("lea-worried.jpg") == worried);
    assert!(filed("lea-furious.jpg") == furious);
}

#[test]
fn names_that_no_two_files_can_have_stop_before_anything_opens() {
    for names in ["lea-sly\nlea-sly\n", "../lea-sly\n"] {
        let desk = Desk::new();
        desk.request("lea-B", "Draw.", &["01-lea.png"]);
        desk.names("lea-B", names);
        let (ok, screen) = desk.draw(&[]).ends();
        assert!(!ok);
        assert!(screen.contains("names.txt"), "{screen}");
        assert_eq!(desk.read("opened") + &desk.read("clipboard"), "");
    }
}
