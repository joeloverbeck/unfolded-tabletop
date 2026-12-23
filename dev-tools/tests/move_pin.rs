//! The `move-pin` binary on checkouts each test builds with `git`. Only one tracks a
//! `Cargo.lock`, beside a manifest Cargo cannot read, so no test refreshes one; every
//! expected manifest and line of output is written out by hand.

use std::{path::Path, process::Command};

const OLD: &str = "9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8";
const NEW: &str = "29de68fb8e18df19facdf41b61727453e04ce5fb";

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn run(checkout: &Path, revision: &str) -> Run {
    run_with(checkout, revision, &[])
}

fn run_with(checkout: &Path, revision: &str, options: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_move-pin"))
        .args(options)
        .arg(checkout)
        .arg(revision)
        .output()
        .unwrap();
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// A Git working tree holding `tracked` files in its index and `untracked` beside them.
fn checkout(tracked: &[(&str, &str)], untracked: &[(&str, &str)]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(directory.path())
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    for (path, text) in tracked.iter().chain(untracked) {
        let file = directory.path().join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    for (path, _) in tracked {
        git(&["add", path]);
    }
    directory
}

fn read(directory: &tempfile::TempDir, path: &str) -> String {
    std::fs::read_to_string(directory.path().join(path)).unwrap()
}

fn root(rev: &str) -> String {
    format!(
        "[dependencies]\n\
         unfolded-random = {{ git = \"https://github.com/joeloverbeck/unfolded-tabletop\", rev = \"{rev}\" }}\n\
         other = {{ git = \"https://example.com/other\", rev = \"0123\" }}\n\
         \n\
         [patch.crates-io]\n\
         wgpu-hal = {{ git = \"https://github.com/joeloverbeck/unfolded-tabletop\", rev = \"{rev}\" }}\n"
    )
}

fn tools(rev: &str) -> String {
    format!(
        "[dependencies]\n\
         unfolded-dev-tools = {{ git = \"https://github.com/joeloverbeck/unfolded-tabletop\", rev=\"{rev}\", optional = true }}\n"
    )
}

#[test]
fn every_tracked_pin_moves_and_nothing_else_does() {
    let stale = root(OLD);
    let directory = checkout(
        &[
            ("Cargo.toml", &root(OLD)),
            ("tools/Cargo.toml", &tools(OLD)),
        ],
        &[("target/stale/Cargo.toml", &stale)],
    );

    let run = run(directory.path(), NEW);

    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        run.stdout,
        format!("Cargo.toml: 2 pin(s) {OLD} -> {NEW}\ntools/Cargo.toml: 1 pin(s) {OLD} -> {NEW}\n")
    );
    assert_eq!(read(&directory, "Cargo.toml"), root(NEW));
    assert_eq!(read(&directory, "tools/Cargo.toml"), tools(NEW));
    assert_eq!(read(&directory, "target/stale/Cargo.toml"), stale);
}

#[test]
fn a_checkout_at_the_revision_is_left_as_it_is() {
    let directory = checkout(&[("Cargo.toml", &root(NEW))], &[]);

    let run = run(directory.path(), NEW);

    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.stdout, format!("already pinned at {NEW}\n"));
    assert_eq!(read(&directory, "Cargo.toml"), root(NEW));
}

#[test]
fn pins_that_disagree_are_named_and_nothing_moves() {
    let directory = checkout(
        &[
            ("Cargo.toml", &root(OLD)),
            ("tools/Cargo.toml", &tools(NEW)),
        ],
        &[],
    );

    let run = run(directory.path(), NEW);

    assert_eq!(run.code, Some(1));
    assert_eq!(
        run.stderr,
        format!(
            "move-pin: the pins disagree, so nothing moved:\n  \
             Cargo.toml:2: {OLD}\n  Cargo.toml:6: {OLD}\n  tools/Cargo.toml:2: {NEW}\n\
             To move every one of them to {NEW} anyway, run again with --align.\n"
        )
    );
    assert_eq!(read(&directory, "Cargo.toml"), root(OLD));
    assert_eq!(read(&directory, "tools/Cargo.toml"), tools(NEW));
}

#[test]
fn pins_that_disagree_move_together_with_align() {
    // A tools manifest left behind when the root pin last moved.
    let behind = "3121c60b39744f8cd92e46ce3d634d7674897ebb";
    let directory = checkout(
        &[
            ("Cargo.toml", &root(OLD)),
            ("tools/Cargo.toml", &tools(behind)),
        ],
        &[],
    );

    let run = run_with(directory.path(), NEW, &["--align"]);

    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        run.stdout,
        format!(
            "Cargo.toml: 2 pin(s) {OLD} -> {NEW}\ntools/Cargo.toml: 1 pin(s) {behind} -> {NEW}\n"
        )
    );
    assert_eq!(read(&directory, "Cargo.toml"), root(NEW));
    assert_eq!(read(&directory, "tools/Cargo.toml"), tools(NEW));
}

/// Each spelling of a pin that `shared_pins` accepts, with `REV` where its revision stands.
/// The last four have another line that names the repository, or one like it, and pins nothing.
const SPELLINGS: [(&str, &str); 19] = [
    (
        "as the README has it",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "REV" }"#,
    ),
    (
        "after a two-byte letter, with Windows line ends",
        "# caf\u{e9}\r\np = { git = \"https://github.com/joeloverbeck/unfolded-tabletop\", rev = \"REV\" }\r",
    ),
    (
        "a .git ending",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop.git", rev = "REV" }"#,
    ),
    (
        "a trailing slash",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop/", rev = "REV" }"#,
    ),
    (
        "another letter case",
        r#"p = { git = "https://github.com/JoelOverbeck/unfolded-tabletop", rev = "REV" }"#,
    ),
    (
        "another scheme",
        r#"p = { git = "ssh://git@github.com/joeloverbeck/unfolded-tabletop", rev = "REV" }"#,
    ),
    (
        "single quotes",
        "p = { git = 'https://github.com/joeloverbeck/unfolded-tabletop', rev = 'REV' }",
    ),
    (
        "single quotes around rev alone",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = 'REV' }"#,
    ),
    (
        "an escape in the URL",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded\u002dtabletop", rev = "REV" }"#,
    ),
    (
        "quoted keys",
        r#"p = { "git" = "https://github.com/joeloverbeck/unfolded-tabletop", "rev" = "REV" }"#,
    ),
    (
        "inside other inline tables",
        r#"p = "1"
[target]
"cfg(unix)" = { dependencies = { p = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "REV", optional = true } } }"#,
    ),
    (
        "in an array",
        r#"p = [{ git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "REV" }]"#,
    ),
    (
        "a space after the URL",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop ", rev = "REV" }"#,
    ),
    (
        "a fragment",
        r##"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop#main", rev = "REV" }"##,
    ),
    (
        "triple quotes",
        r#"p = { git = """https://github.com/joeloverbeck/unfolded-tabletop""", rev = """REV""" }"#,
    ),
    (
        "beside a list of links",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "REV" }
[package.metadata]
links = ["https://github.com/joeloverbeck/unfolded-tabletop"]"#,
    ),
    (
        "beside a comment",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "REV" }
# from "https://github.com/joeloverbeck/unfolded-tabletop""#,
    ),
    (
        "beside a plain value",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "REV" }
[package.metadata]
engine = "https://github.com/joeloverbeck/unfolded-tabletop""#,
    ),
    (
        "beside a repository whose name begins with this one's",
        r#"p = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "REV" }
q = { git = "https://github.com/joeloverbeck/unfolded-tabletop-assets", rev = "0123" }"#,
    ),
];

/// Every run is made before any is judged, so a failure lists each spelling it holds for.
#[test]
fn a_pin_moves_in_every_spelling_shared_pins_accepts() {
    let mut wrong = Vec::new();
    for (spelling, lines) in SPELLINGS {
        let spelled = |rev: &str| format!("[dependencies]\n{}\n", lines.replace("REV", rev));
        for (root_at, options) in [(OLD, &[][..]), (NEW, &["--align"][..])] {
            let directory = checkout(
                &[
                    ("Cargo.toml", &root(root_at)),
                    ("tools/Cargo.toml", &spelled(OLD)),
                ],
                &[],
            );

            let run = run_with(directory.path(), NEW, options);

            let moved = (
                read(&directory, "Cargo.toml"),
                read(&directory, "tools/Cargo.toml"),
            );
            let checked = unfolded_dev_tools::shared_pins::check(&[
                ("Cargo.toml", &moved.0),
                ("tools/Cargo.toml", &moved.1),
            ]);
            let printed = format!(
                "Cargo.toml: 2 pin(s) {root_at} -> {NEW}\ntools/Cargo.toml: 1 pin(s) {OLD} -> {NEW}\n"
            );
            if run.code != Some(0)
                || run.stdout != printed
                || moved != (root(NEW), spelled(NEW))
                || checked.is_err()
            {
                wrong.push(format!(
                    "{spelling} {options:?}: exit {:?}\n{}{}{}",
                    run.code,
                    run.stdout,
                    run.stderr,
                    checked.err().unwrap_or_default()
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} runs:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_pin_that_disagrees_in_another_spelling_is_named_and_nothing_moves() {
    let ahead = format!(
        "[dependencies]\n\
         p = {{ git = 'ssh://git@github.com/JoelOverbeck/unfolded-tabletop.git', rev = '{NEW}' }}\n"
    );
    let directory = checkout(
        &[("Cargo.toml", &tools(OLD)), ("tools/Cargo.toml", &ahead)],
        &[],
    );

    let run = run(directory.path(), NEW);

    assert_eq!(run.code, Some(1));
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        format!(
            "move-pin: the pins disagree, so nothing moved:\n  \
             Cargo.toml:2: {OLD}\n  tools/Cargo.toml:2: {NEW}\n\
             To move every one of them to {NEW} anyway, run again with --align.\n"
        )
    );
    assert_eq!(read(&directory, "Cargo.toml"), tools(OLD));
    assert_eq!(read(&directory, "tools/Cargo.toml"), ahead);
}

/// The root manifest's pins could move, so a line that was skipped would show there.
#[test]
fn a_line_that_names_the_repository_without_pinning_it_stops_every_move() {
    for (tools, problems) in [
        (
            "[dependencies]\n\
             p = { git = \"https://github.com/joeloverbeck/unfolded-tabletop.git\" }\n",
            "  tools/Cargo.toml:2: `p` names no `rev`; pin the shared revision\n",
        ),
        (
            "[dependencies.p]\n\
             git = \"https://github.com/JoelOverbeck/unfolded-tabletop\"\n\
             rev = \"9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8\"\n",
            "  tools/Cargo.toml:2: declares the repository outside a one-line inline table\n",
        ),
        (
            "[dependencies]\n\
             p = { git = 'https://github.com/joeloverbeck/unfolded-tabletop', features = [\n\
             ], rev = '9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8' }\n\
             \n\
             [patch.\"ssh://git@github.com/joeloverbeck/unfolded-tabletop\"]\n\
             q = { path = \"q\" }\n",
            "  tools/Cargo.toml:2: declares the repository outside a one-line inline table\n  \
             tools/Cargo.toml:5: names the repository in a key or a table header, which this check cannot compare\n",
        ),
        // The pin on the first line could move.
        (
            "dependencies = { p = { git = \"https://github.com/joeloverbeck/unfolded-tabletop\", rev = \"9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8\" } }\n\
             patch = { crates-io = { q = { path = \"q\" }, wgpu-hal = { git = 'https://github.com/joeloverbeck/unfolded-tabletop.git' } } } # one\n\
             x = { p.git = \"https://github.com/joeloverbeck/unfolded\\u002dtabletop\", p.rev = \"9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8\" }\n\
             replace.\"https://github.com/joeloverbeck/unfolded-tabletop\".q = { path = \"q\" }\n",
            "  tools/Cargo.toml:2: `wgpu-hal` names no `rev`; pin the shared revision\n  \
             tools/Cargo.toml:3: declares the repository outside a one-line inline table\n  \
             tools/Cargo.toml:4: names the repository in a key or a table header, which this check cannot compare\n",
        ),
    ] {
        let directory = checkout(
            &[("Cargo.toml", &root(OLD)), ("tools/Cargo.toml", tools)],
            &[],
        );

        let run = run(directory.path(), NEW);

        assert_eq!(run.code, Some(1), "{problems}");
        assert_eq!(run.stdout, "");
        assert_eq!(
            run.stderr,
            format!(
                "move-pin: cannot move every line that names github.com/joeloverbeck/unfolded-tabletop, so nothing moved:\n{problems}"
            )
        );
        assert_eq!(read(&directory, "Cargo.toml"), root(OLD));
        assert_eq!(read(&directory, "tools/Cargo.toml"), tools);
    }
}

/// The inner `rev` is shorter than the new one, so the outer one no longer stands where it did.
#[test]
fn a_pin_inside_another_pin_moves_with_it() {
    let nested = |outer: &str, inner: &str| {
        format!(
            "[package.metadata]\n\
             p = {{ git = \"https://github.com/joeloverbeck/unfolded-tabletop\", q = {{ git = \"https://github.com/joeloverbeck/unfolded-tabletop\", rev = \"{inner}\" }}, rev = \"{outer}\" }}\n"
        )
    };
    let directory = checkout(&[("Cargo.toml", &nested(OLD, "9ab6f1e"))], &[]);

    let run = run_with(directory.path(), NEW, &["--align"]);

    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(read(&directory, "Cargo.toml"), nested(NEW, NEW));
}

/// `shared_pins` reports the first of these. Moving it is what mends it.
#[test]
fn a_shortened_rev_and_one_written_with_escapes_become_the_full_revision() {
    for (written, named) in [
        ("9ab6f1e", "9ab6f1e"),
        (
            r"\u0039ab6f1ebc3c4162a09681d5d215f26c04cd93cd8",
            "9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8",
        ),
    ] {
        let directory = checkout(&[("Cargo.toml", &tools(written))], &[]);

        let run = run(directory.path(), NEW);

        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert_eq!(
            run.stdout,
            format!("Cargo.toml: 1 pin(s) {named} -> {NEW}\n")
        );
        assert_eq!(read(&directory, "Cargo.toml"), tools(NEW));
    }
}

/// `shared_pins` holds this command as text. After a rename of the option, the binary or the
/// package that the other tests here follow, only this one shows that the report is stale.
#[test]
fn the_command_in_the_report_of_a_split_brings_its_pins_together() {
    let (split_root, split_tools) = (root(OLD), tools(NEW));
    let manifests = [
        ("Cargo.toml", split_root.as_str()),
        ("tools/Cargo.toml", split_tools.as_str()),
    ];
    let report = unfolded_dev_tools::shared_pins::check(&manifests).unwrap_err();
    let binary = Path::new(env!("CARGO_BIN_EXE_move-pin")).file_name();
    let command = format!(
        " -p {} --bin {} -- ",
        env!("CARGO_PKG_NAME"),
        binary.unwrap().to_str().unwrap()
    );
    let (_, arguments) = report.split_once(&command).expect(&report);
    let options = arguments
        .strip_suffix(" <game checkout> <full commit hash>\n")
        .expect(&report);
    let directory = checkout(&manifests, &[]);

    let run = run_with(
        directory.path(),
        NEW,
        &options.split(' ').collect::<Vec<_>>(),
    );

    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(read(&directory, "Cargo.toml"), root(NEW));
    assert_eq!(read(&directory, "tools/Cargo.toml"), tools(NEW));
}

#[test]
fn every_refusal_changes_nothing() {
    let split = "[dependencies]\n\
                 unfolded-random = { git = \"https://github.com/joeloverbeck/unfolded-tabletop\",\n  \
                 rev = \"9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8\" }\n";
    let unpinned =
        "[dependencies]\nother = { git = \"https://example.com/other\", rev = \"0123\" }\n";
    for (manifest, revision, error) in [
        (
            split,
            NEW,
            "move-pin: cannot move every line that names github.com/joeloverbeck/unfolded-tabletop, so nothing moved:\n  \
             Cargo.toml:2: declares the repository outside a one-line inline table\n",
        ),
        (
            unpinned,
            NEW,
            "move-pin: no Cargo.toml that Git tracks in {} pins https://github.com/joeloverbeck/unfolded-tabletop\n",
        ),
        (
            &root(OLD),
            "29de68f",
            "move-pin: \"29de68f\" is not a full 40-character commit hash\n",
        ),
    ] {
        let directory = checkout(&[("Cargo.toml", manifest)], &[]);
        let run = run(directory.path(), revision);
        assert_eq!(run.code, Some(1), "{error}");
        assert_eq!(
            run.stderr,
            error.replace("{}", &directory.path().display().to_string())
        );
        assert_eq!(run.stdout, "");
        assert_eq!(read(&directory, "Cargo.toml"), manifest);
    }
}

#[test]
fn a_tracked_manifest_that_is_not_toml_stops_a_move_only_when_it_names_the_repository() {
    let broken = "[dependencies]\n\
                  p = { git = \"https://github.com/joeloverbeck/unfolded-tabletop-extras\" }\n\
                  other = = \"1\"\n";
    let directory = checkout(
        &[("Cargo.toml", &root(OLD)), ("fixture/Cargo.toml", broken)],
        &[],
    );
    let passed_over = run(directory.path(), NEW);
    assert_eq!(passed_over.code, Some(0), "{}", passed_over.stderr);
    assert_eq!(read(&directory, "Cargo.toml"), root(NEW));
    assert_eq!(read(&directory, "fixture/Cargo.toml"), broken);

    let pinned = format!("{}{broken}", tools(OLD).replace("[dependencies]\n", ""));
    let directory = checkout(
        &[("Cargo.toml", &root(OLD)), ("fixture/Cargo.toml", &pinned)],
        &[],
    );
    let refused = run(directory.path(), NEW);
    assert_eq!(refused.code, Some(1));
    assert_eq!(refused.stdout, "");
    assert!(
        refused
            .stderr
            .contains("\n  fixture/Cargo.toml:4: is not valid TOML: "),
        "{}",
        refused.stderr
    );
    assert_eq!(read(&directory, "Cargo.toml"), root(OLD));
    assert_eq!(read(&directory, "fixture/Cargo.toml"), pinned);
}

#[test]
fn a_directory_outside_git_is_refused() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("Cargo.toml"), root(OLD)).unwrap();

    let run = run(directory.path(), NEW);

    assert_eq!(run.code, Some(1));
    assert!(
        run.stderr.starts_with(&format!(
            "move-pin: {} is not a Git working tree",
            directory.path().display()
        )),
        "{}",
        run.stderr
    );
    assert_eq!(read_plain(directory.path()), root(OLD));
}

fn read_plain(directory: &Path) -> String {
    std::fs::read_to_string(directory.join("Cargo.toml")).unwrap()
}

#[test]
fn a_lockfile_that_cannot_be_refreshed_puts_every_pin_back() {
    // Cargo reads no package from either manifest, so its refresh fails offline,
    // as it does for a revision that is not on GitHub yet.
    let lock = "# a lockfile\n";
    let directory = checkout(
        &[
            ("Cargo.toml", &root(OLD)),
            ("tools/Cargo.toml", &tools(OLD)),
            ("Cargo.lock", lock),
        ],
        &[],
    );

    let run = run(directory.path(), NEW);

    assert_eq!(run.code, Some(1));
    assert_eq!(run.stdout, "");
    // Cargo's own reason comes first, then the tool's.
    assert!(
        run.stderr.ends_with(&format!(
            "move-pin: cargo metadata could not refresh Cargo.lock, so every manifest and lockfile was put back and nothing moved. Cargo fetches {NEW} from GitHub: is it pushed?\n"
        )),
        "{}",
        run.stderr
    );
    assert_eq!(read(&directory, "Cargo.toml"), root(OLD));
    assert_eq!(read(&directory, "tools/Cargo.toml"), tools(OLD));
    assert_eq!(read(&directory, "Cargo.lock"), lock);
}
