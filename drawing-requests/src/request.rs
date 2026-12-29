//! One drawing request: a folder with `prompt.txt` and numbered `images/`.
//! One folder is one chat, for one drawing or for those that `names.txt` lists. A second attempt
//! gets its own folder, so every drawing stays beside the exact prompt and pictures that
//! produced it.
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, ImageReader};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const KINDS: [(ImageFormat, &str); 3] = [
    (ImageFormat::Jpeg, "jpg"),
    (ImageFormat::Png, "png"),
    (ImageFormat::WebP, "webp"),
];

/// Full-size downloads have had 2240 pixels or more on the long side.
const FULL_SIZE: u32 = 2000;

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// A finished download that has not been filed yet.
pub struct Picture {
    file: PathBuf,
    bytes: Vec<u8>,
    ending: &'static str,
    width: u32,
    height: u32,
}

impl Picture {
    /// Decodes the whole picture, so a cut-off download is refused.
    pub fn read(file: &Path) -> Result<Self> {
        let bytes = fs::read(file)?;
        let format = image::guess_format(&bytes)?;
        let (_, ending) = KINDS
            .iter()
            .find(|(f, _)| *f == format)
            .context("not a picture")?;
        let decoded = ImageReader::with_format(Cursor::new(&bytes), format).decode()?;
        let (width, height) = (decoded.width(), decoded.height());
        Ok(Self {
            file: file.to_owned(),
            bytes,
            ending,
            width,
            height,
        })
    }
    pub fn name(&self) -> String {
        self.file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    pub fn size(&self) -> String {
        format!("{} × {}", self.width, self.height)
    }
    pub fn is_at(&self, file: &Path) -> bool {
        self.file == file
    }
    pub fn is_the_same_as(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
    pub fn looks_like_a_preview(&self) -> bool {
        self.width.max(self.height) < FULL_SIZE
    }
}

pub struct Request {
    pub name: String,
    pub prompt: String,
    /// What the drawings are called, in the order in which the chat gives them.
    pub drawings: Vec<String>,
    dir: PathBuf,
}

impl Request {
    /// Every request in the order to draw them, which is the order of their names.
    pub fn all(root: &Path) -> Result<Vec<Self>> {
        let mut found = Vec::new();
        if !root.is_dir() {
            return Ok(found);
        }
        for entry in fs::read_dir(root)? {
            let dir = entry?.path();
            let Ok(prompt) = fs::read_to_string(dir.join("prompt.txt")) else {
                continue;
            };
            let name = dir
                .file_name()
                .context("Unnamed request")?
                .to_string_lossy()
                .into_owned();
            let listed = match fs::read_to_string(dir.join("names.txt")) {
                Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
                listed => listed.with_context(|| format!("Could not read names.txt of {name}"))?,
            };
            let listed = listed.lines().map(str::trim).filter(|it| !it.is_empty());
            let mut drawings: Vec<_> = listed.map(str::to_owned).collect();
            if drawings.is_empty() {
                drawings.push(name.clone());
            }
            found.push(Self {
                name,
                prompt: prompt.trim().to_owned(),
                drawings,
                dir,
            });
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(found)
    }

    pub fn images_dir(&self) -> PathBuf {
        self.dir.join("images")
    }
    pub fn prompt_file(&self) -> PathBuf {
        self.dir.join("prompt.txt")
    }
    pub fn written(&self) -> Result<SystemTime> {
        Ok(self.prompt_file().metadata()?.modified()?)
    }

    /// Whether one chat gives several pictures for this request.
    pub fn is_for_several(&self) -> bool {
        self.drawings.len() > 1
    }

    /// The pictures to attach, in order.
    pub fn attachments(&self) -> Result<Vec<PathBuf>> {
        let mut found = fs::read_dir(self.images_dir())
            .with_context(|| format!("No images folder in {}", self.name))?
            .map(|e| Ok(e?.path()))
            .collect::<Result<Vec<_>>>()?;
        found.sort();
        Ok(found)
    }

    /// Refuses a request that would go out wrong. Returns what is about to be sent, for the receipt.
    pub fn check(&self) -> Result<String> {
        ensure!(
            !self.prompt.is_empty(),
            "{} has an empty prompt.",
            self.name
        );
        for (i, drawing) in self.drawings.iter().enumerate() {
            ensure!(
                !drawing.contains('/') && !self.drawings[..i].contains(drawing),
                "{}: names.txt needs a file name of its own for each picture, and has {drawing}",
                self.name
            );
        }
        let mut sent = String::from("Pictures, in order:\n");
        for (i, file) in self.attachments()?.iter().enumerate() {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let number = format!("{:02}-", i + 1);
            ensure!(
                name.starts_with(&number),
                "{}: {name} should start with {number}",
                self.name
            );
            sent += &format!("  {name}  sha256 {}\n", sha(&fs::read(file)?));
        }
        Ok(format!("{sent}\nPrompt:\n{}\n", self.prompt))
    }

    /// Where this drawing is, once it has been filed.
    pub fn filed(&self, drawing: &str) -> Option<PathBuf> {
        KINDS
            .iter()
            .map(|(_, e)| self.dir.join(format!("{drawing}.{e}")))
            .find(|p| p.exists())
    }
    /// The first drawing that is still to come, from the one at `from` on and then around.
    pub fn next(&self, from: usize) -> Option<usize> {
        let count = self.drawings.len();
        let mut around = (0..count).map(|i| (from + i) % count);
        around.find(|i| self.filed(&self.drawings[*i]).is_none())
    }
    /// The drawing that is this very picture.
    pub fn holds(&self, picture: &Picture) -> Option<&str> {
        let same = |drawing: &&String| {
            let filed = self.filed(drawing).and_then(|it| fs::read(it).ok());
            filed.is_some_and(|bytes| bytes == picture.bytes)
        };
        self.drawings.iter().find(same).map(String::as_str)
    }

    fn failures(&self) -> PathBuf {
        self.dir.join("failed-sends.txt")
    }
    pub fn failed_sends(&self) -> usize {
        fs::read_to_string(self.failures()).map_or(0, |t| t.lines().count())
    }
    pub fn record_failed_send(&self) -> Result<()> {
        let mut log = fs::File::options()
            .create(true)
            .append(true)
            .open(self.failures())?;
        Ok(writeln!(log, "Gemini returned no usable picture")?)
    }

    /// Moves the untouched download into this request.
    /// It leaves Downloads only after the saved copy has been read back and matches.
    pub fn receive(&self, drawing: &str, picture: &Picture, sent: &str) -> Result<PathBuf> {
        let saved = self.dir.join(format!("{drawing}.{}", picture.ending));
        let mut file = fs::File::create_new(&saved)
            .with_context(|| format!("Could not create {}", saved.display()))?;
        file.write_all(&picture.bytes)?;
        file.sync_all()?;
        ensure!(
            fs::read(&saved)? == picture.bytes,
            "The saved copy differs. Your download is still in Downloads."
        );
        let mut receipt = fs::File::options()
            .create(true)
            .append(true)
            .open(self.dir.join("receipt.txt"))?;
        let gap = if receipt.metadata()?.len() > 0 {
            "\n"
        } else {
            ""
        };
        write!(
            receipt,
            "{gap}Drawing: {}, {}, sha256 {}\nDownloaded as: {}\n\n{sent}",
            saved.file_name().unwrap_or_default().to_string_lossy(),
            picture.size(),
            sha(&picture.bytes),
            picture.name()
        )?;
        fs::remove_file(&picture.file)?;
        Ok(saved)
    }
}
