use super::Sources;
use anyhow::{Context, Result, bail};
use std::path::Path;
use std::process::Command;

/// Reads current files from a working tree and base files from a Git revision.
///
/// Uses `git ls-tree` to test whether a path exists at `revision`, so an unresolvable
/// base revision returns an error rather than reporting the path as newly added.
pub struct GitSources<'a> {
    pub root: &'a Path,
    pub revision: &'a str,
}

impl<'a> GitSources<'a> {
    /// Creates a [`Sources`] adapter over the checkout at `root`, comparing against `revision`.
    pub fn new(root: &'a Path, revision: &'a str) -> Self {
        Self { root, revision }
    }

    fn git(&self) -> Command {
        let mut command = Command::new("git");
        command.arg("-C").arg(self.root);
        command
    }

    fn in_base(&self, path: &str) -> Result<bool> {
        let output = self
            .git()
            .args([
                "--literal-pathspecs",
                "ls-tree",
                "--full-tree",
                "-z",
                self.revision,
                "--",
                path,
            ])
            .output()
            .context("running git ls-tree")?;
        if !output.status.success() {
            bail!(
                "git ls-tree {} -- {path} failed: {}",
                self.revision,
                String::from_utf8_lossy(&output.stderr).trim_end()
            );
        }
        Ok(!output.stdout.is_empty())
    }
}

impl Sources for GitSources<'_> {
    fn current(&self, path: &str) -> Result<Option<String>> {
        match std::fs::read_to_string(self.root.join(path)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("reading {path}")),
        }
    }

    fn base(&self, path: &str) -> Result<Option<String>> {
        if !self.in_base(path)? {
            return Ok(None);
        }
        let object = format!("{}:{path}", self.revision);
        let output = self
            .git()
            .args(["show", &object])
            .output()
            .context("running git show")?;
        if !output.status.success() {
            bail!(
                "git show {object} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim_end()
            );
        }
        Ok(Some(
            String::from_utf8(output.stdout).with_context(|| format!("{object} is not UTF-8"))?,
        ))
    }

    fn present(&self, path: &str) -> Result<bool> {
        // `symlink_metadata` keeps a symlink whose target is missing present.
        match std::fs::symlink_metadata(self.root.join(path)) {
            // A directory now where a file stood means the file is gone.
            Ok(metadata) => Ok(!metadata.is_dir()),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(false)
            }
            Err(e) => Err(e).with_context(|| format!("checking whether {path} exists")),
        }
    }

    fn differs(&self, path: &str) -> Result<bool> {
        if !self.in_base(path)? {
            // `git diff` does not see a file the base lacks, such as an untracked one.
            return self.present(path);
        }
        let status = self
            .git()
            .args(["diff", "--quiet", "--no-renames", self.revision, "--", path])
            .status()
            .context("running git diff")?;
        match status.code() {
            Some(0) => Ok(false),
            Some(1) => Ok(true),
            _ => bail!("git diff {} -- {path} failed", self.revision),
        }
    }
}
