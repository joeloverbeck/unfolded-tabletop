use unfolded_dev_tools::shared_pins::{
    Args, Failure, REPOSITORY, check, check_files, declarations, run,
};

const REPO_URL: &str = "https://github.com/joeloverbeck/unfolded-tabletop";
const REV_A: &str = "5e4ca4d3a5d9e50db1b0864123e19d511278a3c0";
const REV_B: &str = "9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8";

fn sample_manifests(revision: &str) -> (String, String) {
    let root = format!(
        "[dependencies]\n\
         unfolded-assets = {{ git = \"{REPO_URL}\", rev = \"{revision}\" }}\n\
         unfolded-random = {{ git = \"{REPO_URL}\", rev = \"{revision}\" }}\n\
         [dev-dependencies]\n\
         unfolded-seat-protocol = {{ git = \"{REPO_URL}\", rev = \"{revision}\" }}\n\
         [patch.crates-io]\n\
         wgpu-hal = {{ git = \"{REPO_URL}\", rev = \"{revision}\" }}\n"
    );
    let tools = format!(
        "[dependencies]\n\
         unfolded-dev-tools = {{ git = \"{REPO_URL}\", rev = \"{revision}\" }}\n"
    );
    (root, tools)
}

fn drift(text: &str, name: &str, from: &str, to: &str) -> String {
    let mut moved = 0;
    let lines: Vec<_> = text
        .lines()
        .map(|line| {
            if line.starts_with(&format!("{name} = ")) && line.contains(REPO_URL) {
                moved += 1;
                line.replace(from, to)
            } else {
                line.to_owned()
            }
        })
        .collect();
    assert_eq!(moved, 1, "{name}");
    lines.join("\n")
}

#[test]
fn aligned_manifests_pass_with_summary() {
    assert_eq!(REPOSITORY, "github.com/joeloverbeck/unfolded-tabletop");
    let (root, tools) = sample_manifests(REV_A);
    let summary = check(&[("Cargo.toml", &root), ("tools/Cargo.toml", &tools)]).unwrap();
    assert!(summary.contains("All 5 declarations"), "{summary}");
    assert!(summary.contains(REV_A), "{summary}");
    assert!(
        summary.ends_with("(Cargo.toml: 4, tools/Cargo.toml: 1)"),
        "{summary}"
    );
}

#[test]
fn one_drifting_declaration_in_either_manifest_names_both_revisions() {
    let (root, tools) = sample_manifests(REV_A);
    for (name, report) in [
        (
            "unfolded-random",
            check(&[
                ("Cargo.toml", &drift(&root, "unfolded-random", REV_A, REV_B)),
                ("tools/Cargo.toml", &tools),
            ]),
        ),
        (
            "unfolded-seat-protocol",
            check(&[
                (
                    "Cargo.toml",
                    &drift(&root, "unfolded-seat-protocol", REV_A, REV_B),
                ),
                ("tools/Cargo.toml", &tools),
            ]),
        ),
        (
            "unfolded-dev-tools",
            check(&[
                ("Cargo.toml", &root),
                (
                    "tools/Cargo.toml",
                    &drift(&tools, "unfolded-dev-tools", REV_A, REV_B),
                ),
            ]),
        ),
        (
            "wgpu-hal",
            check(&[
                ("Cargo.toml", &drift(&root, "wgpu-hal", REV_A, REV_B)),
                ("tools/Cargo.toml", &tools),
            ]),
        ),
    ] {
        let report = report.unwrap_err();
        assert!(report.contains("name 2 revisions"), "{report}");
        assert!(report.contains(REV_A) && report.contains(REV_B), "{report}");
        let rest = report.split_once(&format!("  {REV_B}\n")).unwrap().1;
        let (moved, _) = rest.split_once("Move them all").unwrap();
        assert_eq!(moved.lines().count(), 1, "{report}");
        assert!(moved.trim_end().ends_with(&format!(" {name}")), "{report}");
    }
}

#[test]
fn the_report_of_a_split_ends_with_the_command_that_mends_it() {
    let (root, tools) = sample_manifests(REV_A);
    let report = check(&[
        ("Cargo.toml", &drift(&root, "wgpu-hal", REV_A, REV_B)),
        ("tools/Cargo.toml", &tools),
    ])
    .unwrap_err();
    assert_eq!(
        report,
        "The manifests name 2 revisions of github.com/joeloverbeck/unfolded-tabletop; every declaration must name the same one:
  5e4ca4d3a5d9e50db1b0864123e19d511278a3c0
    Cargo.toml:2 unfolded-assets
    Cargo.toml:3 unfolded-random
    Cargo.toml:5 unfolded-seat-protocol
    tools/Cargo.toml:2 unfolded-dev-tools
  9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8
    Cargo.toml:7 wgpu-hal
Move them all to one revision with a checkout of unfolded-tabletop:
  cargo run --manifest-path …/unfolded-tabletop/Cargo.toml -p unfolded-dev-tools --bin move-pin -- --align <game checkout> <full commit hash>
"
    );
}

/// Each case's readable pins disagree as well, so a remedy given to any failure would show.
#[test]
fn a_failure_that_is_no_split_names_no_remedy() {
    let split = format!(
        "a = {{ git = \"{REPO_URL}\", rev = \"{REV_A}\" }}\n\
         b = {{ git = \"{REPO_URL}\", rev = \"{REV_B}\" }}"
    );
    let heading = "Every declaration of github.com/joeloverbeck/unfolded-tabletop must be a readable 40-character pin:";
    for (tools, problem) in [
        (
            format!("c = {{ git = \"{REPO_URL}\", branch = \"main\" }}"),
            "  tools/Cargo.toml:1: `c` names no `rev`; pin the shared revision",
        ),
        (
            "c = \"1\"".to_owned(),
            "  tools/Cargo.toml: declares no package from github.com/joeloverbeck/unfolded-tabletop",
        ),
    ] {
        let report = check(&[("Cargo.toml", &split), ("tools/Cargo.toml", &tools)]).unwrap_err();
        assert_eq!(report, format!("{heading}\n{problem}\n"));
    }
}

#[test]
fn a_coordinated_update_to_another_revision_passes() {
    let (root, tools) = sample_manifests(REV_B);
    let summary = check(&[("Cargo.toml", &root), ("tools/Cargo.toml", &tools)]).unwrap();
    assert!(
        summary.contains(REV_B) && !summary.contains(REV_A),
        "{summary}"
    );
}

#[test]
fn short_or_non_hex_revisions_are_refused() {
    let valid = format!("a = {{ git = \"{REPO_URL}\", rev = \"{REV_A}\" }}");
    for (case, bad_rev) in [
        ("short sha", "0510364"),
        ("empty", ""),
        ("branch name", "main"),
        ("39 hex chars", "5e4ca4d3a5d9e50db1b0864123e19d511278a3c"),
        ("41 hex chars", "5e4ca4d3a5d9e50db1b0864123e19d511278a3c00"),
        (
            "40 chars with non-hex",
            "5e4ca4d3a5d9e50db1b0864123e19d511278a3cg",
        ),
    ] {
        if case == "40 chars with non-hex" {
            assert_eq!(bad_rev.len(), 40);
        }
        let bad = format!("b = {{ git = \"{REPO_URL}\", rev = \"{bad_rev}\" }}");
        let report = check(&[
            ("Cargo.toml", &valid),
            ("tools/Cargo.toml", &format!("{valid}\n{bad}")),
        ])
        .unwrap_err();
        assert!(
            report.contains("40-character hexadecimal"),
            "{case}: {report}"
        );
        assert!(report.contains("tools/Cargo.toml:2:"), "{case}: {report}");
    }
    // A single-pin manifest with an invalid rev reports the invalid rev without a false
    // "declares no package" line.
    let agreed_short = format!("a = {{ git = \"{REPO_URL}\", rev = \"0510364\" }}");
    let report = check(&[
        ("Cargo.toml", &agreed_short),
        ("tools/Cargo.toml", &agreed_short),
    ])
    .unwrap_err();
    assert!(report.contains("40-character hexadecimal"), "{report}");
    assert!(!report.contains("declares no package"), "{report}");
}

#[test]
fn declarations_the_check_cannot_read_are_refused_not_skipped() {
    let pinned = format!("a = {{ git = \"{REPO_URL}\", rev = \"{REV_B}\" }}");
    for (case, text) in [
        (
            "dotted table",
            format!("[dependencies.a]\ngit = \"{REPO_URL}\"\nrev = \"{REV_B}\""),
        ),
        (
            "branch",
            format!("a = {{ git = \"{REPO_URL}\", branch = \"main\" }}"),
        ),
        (
            "tag",
            format!("a = {{ git = \"{REPO_URL}\", tag = \"v0.1.0\" }}"),
        ),
        ("no revision", format!("a = {{ git = \"{REPO_URL}\" }}")),
        (
            "multi-line",
            format!("a = {{ git = \"{REPO_URL}\", features = [\n  \"x\",\n] }}"),
        ),
        (
            "unterminated",
            format!("a = {{ git = \"{REPO_URL}, rev = \"{REV_B}\" }}"),
        ),
        (
            "repeated",
            format!("a = {{ git = \"{REPO_URL}\", rev = \"{REV_B}\", rev = \"x\" }}"),
        ),
        ("trailing text", format!("{pinned} b")),
        (
            "quoted git key",
            format!("[dependencies.b]\n\"git\" = \"{REPO_URL}\""),
        ),
        ("spaced dotted key", format!("b . git = \"{REPO_URL}\"")),
        ("quoted dotted key", format!("b.\"git\" = \"{REPO_URL}\"")),
        (
            "letter case",
            "[dependencies.b]\ngit = \"https://github.com/JoelOverbeck/unfolded-tabletop\""
                .to_owned(),
        ),
        (
            "escaped table form",
            "b.git = \"https://github.com/joeloverbeck/unfolded\\u002Dtabletop\"".to_owned(),
        ),
        (
            "escaped without revision",
            "b = { git = \"https://github.com/joeloverbeck/unfolded\\u002Dtabletop\" }".to_owned(),
        ),
        (
            "patch header",
            format!("[patch.\"{REPO_URL}\"]\nunfolded-assets = {{ path = \"x\" }}"),
        ),
        (
            "patch header with a dot segment",
            format!("[patch.\"{REPO_URL}/.\"]\nunfolded-assets = {{ path = \"x\" }}"),
        ),
        (
            "escaped patch header",
            "[patch.\"https://github.com/joeloverbeck/unfolded\\u002Dtabletop\"]\nunfolded-assets = { path = \"x\" }".to_owned(),
        ),
        (
            "continuation",
            format!("b = {{\n  version = \"1\", git = \"{REPO_URL}\", rev = \"{REV_B}\" }}"),
        ),
        (
            "invalid escape",
            format!("b = {{ git = \"{REPO_URL}\", rev = \"\\u00\" }}"),
        ),
    ] {
        let report = check(&[
            ("Cargo.toml", &pinned),
            ("tools/Cargo.toml", &format!("{pinned}\n{text}")),
        ])
        .unwrap_err();
        assert!(report.starts_with("Every declaration"), "{case}: {report}");
        assert!(report.contains("  tools/Cargo.toml:"), "{case}: {report}");
        assert!(!report.contains("declares no package"), "{case}: {report}");
    }
    let report = check(&[("Cargo.toml", &pinned), ("tools/Cargo.toml", "a = \"1\"")]).unwrap_err();
    assert!(
        report.contains("tools/Cargo.toml: declares no package"),
        "{report}"
    );
}

/// Forms that a reading line by line passes over. Cargo reads each as a dependency or a
/// patch, but for two: it refuses the key that holds `=`, and a dependency in an array. `A` and `B` stand for two revisions and `URL` for the repository's. Each
/// follows a pin at `A` on the manifest's first line.
const PASSED_OVER: &[(&str, &str, &str)] = &[
    (
        "inside another inline table",
        r#"dependencies = { b = { git = "URL", rev = "B" } }"#,
        "    Cargo.toml:2 b",
    ),
    (
        "dotted keys inside an inline table",
        r#"dependencies = { b.git = "URL", b.rev = "B" }"#,
        "  Cargo.toml:2: declares the repository outside a one-line inline table",
    ),
    (
        "an escape in the URL, over two lines",
        r#"b = { git = "https://github.com/joeloverbeck/unfolded\u002dtabletop", rev = "B", features = [
] }"#,
        "  Cargo.toml:2: declares the repository outside a one-line inline table",
    ),
    (
        "the URL in a key",
        r#"patch."URL".b = { path = "b" }"#,
        "  Cargo.toml:2: names the repository in a key or a table header, which this check cannot compare",
    ),
    (
        "after a multi-line string that ends on a line starting with #",
        r##"b = { note = """
# """, git = "URL", rev = "B" }"##,
        "  Cargo.toml:3: declares the repository outside a one-line inline table",
    ),
    (
        "a key that holds = and then #",
        r##""b=c#" = { git = "URL", rev = "B" }"##,
        "    Cargo.toml:2 b=c#",
    ),
    (
        "an escape in a triple-quoted URL",
        r#"b = { git = """https://github.com/joeloverbeck/unfolded\u002dtabletop""", rev = "B" }"#,
        "    Cargo.toml:2 b",
    ),
    (
        "a URL split over two lines",
        r#"b = { rev = "B", git = """https://github.com/joeloverbeck/\
  unfolded-tabletop""" }"#,
        "  Cargo.toml:2: declares the repository outside a one-line inline table",
    ),
    (
        "a URL with a fragment",
        r##"b = { git = "URL#main", rev = "B" }"##,
        "    Cargo.toml:2 b",
    ),
    (
        "a URL with a query",
        r#"b = { git = "URL?x=1", rev = "B" }"#,
        "    Cargo.toml:2 b",
    ),
    (
        "a URL with a space after it",
        r#"b = { git = "URL ", rev = "B" }"#,
        "    Cargo.toml:2 b",
    ),
    (
        "a URL with a tab in it",
        r#"b = { git = "URL\t.git", rev = "B" }"#,
        "    Cargo.toml:2 b",
    ),
    (
        "a URL with a dot segment after it",
        r#"b = { git = "URL/.", rev = "B" }"#,
        "    Cargo.toml:2 b",
    ),
    (
        "in an array",
        r#"b = [{ git = "URL", rev = "B" }]"#,
        "    Cargo.toml:2 b",
    ),
];

#[test]
fn a_pin_in_any_form_is_compared_or_refused_by_line() {
    let mut wrong = Vec::new();
    for (form, lines, expected) in PASSED_OVER {
        let manifest = format!("a = {{ git = \"URL\", rev = \"A\" }}\n{lines}\n")
            .replace("\"A\"", &format!("\"{REV_A}\""))
            .replace("\"B\"", &format!("\"{REV_B}\""))
            .replace("URL", REPO_URL);
        let expected = if expected.starts_with("    ") {
            format!(
                "The manifests name 2 revisions of {REPOSITORY}; every declaration must name the same one:\n  \
                 {REV_A}\n    Cargo.toml:1 a\n  {REV_B}\n{expected}\nMove them all"
            )
        } else {
            format!(
                "Every declaration of {REPOSITORY} must be a readable 40-character pin:\n{expected}\n"
            )
        };
        let result = check(&[("Cargo.toml", &manifest)]);
        if !matches!(&result, Err(report) if report.starts_with(&expected)) {
            wrong.push(format!("{form}: {result:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn unusual_spellings_of_the_repository_join_the_comparison() {
    let pinned = format!("a = {{ git = \"{REPO_URL}\", rev = \"{REV_B}\" }}");
    for git in [
        "https://github.com/JoelOverbeck/Unfolded-Tabletop",
        "https://github.com/joeloverbeck/unfolded\\u002Dtabletop",
        "ssh://git@github.com/joeloverbeck/unfolded-tabletop.git",
    ] {
        let other = format!("b = {{ git = \"{git}\", rev = \"{REV_A}\" }}");
        let report = check(&[
            ("Cargo.toml", &pinned),
            ("tools/Cargo.toml", &format!("{pinned}\n{other}")),
        ])
        .unwrap_err();
        assert!(report.contains("name 2 revisions"), "{git}: {report}");
        assert!(report.contains("tools/Cargo.toml:2 b"), "{git}: {report}");
    }
}

#[test]
fn other_values_and_spellings_are_read_as_toml() {
    let text = [
        format!("# {REPO_URL} at any revision"),
        format!("homepage = \"{REPO_URL}\""),
        "other = { git = \"https://github.com/joeloverbeck/other\", branch = \"main\" }".into(),
        format!(
            "a = {{ git = \"{REPO_URL}.git\", rev = \"{REV_B}\", features = [\"x\", \"y\"], optional = true }} # pin"
        ),
        format!(
            "b = {{ version = \"1\", git = '{REPO_URL}/', rev = '{REV_B}', default-features = false, }}"
        ),
        format!("\"c\" = {{ rev = \"{REV_B}\", git = \"{REPO_URL}\", package = \"d\" }}"),
    ]
    .join("\n");
    let summary = check(&[
        ("Cargo.toml", &text),
        (
            "tools/Cargo.toml",
            &format!("a = {{ git = \"{REPO_URL}\", rev = \"{REV_B}\" }}"),
        ),
    ])
    .unwrap();
    assert!(summary.starts_with("All 4 declarations"), "{summary}");
    assert!(
        summary.ends_with("(Cargo.toml: 3, tools/Cargo.toml: 1)"),
        "{summary}"
    );
}

#[test]
fn text_that_declares_nothing_from_the_repository_is_left_alone() {
    for (case, text) in [
        ("a list of links", format!("links = [\"{REPO_URL}\"]")),
        (
            "a multi-line description",
            format!("description = \"\"\"\nsee\n{REPO_URL}\n\"\"\""),
        ),
        (
            "repositories whose names begin with this one's",
            format!(
                "b = {{ git = \"{REPO_URL}-extras\" }}\nc = {{ git = \"{REPO_URL}.extras\" }}\n\
                 d = {{ git = \"{REPO_URL}/extras\" }}"
            ),
        ),
        (
            "a key that names a longer repository",
            format!("patch.\"{REPO_URL}-extras\".b = {{ path = \"b\" }}"),
        ),
    ] {
        let manifest = format!("a = {{ git = \"{REPO_URL}\", rev = \"{REV_A}\" }}\n{text}\n");
        assert_eq!(
            check(&[("Cargo.toml", &manifest)]),
            Ok(format!(
                "All 1 declarations of {REPOSITORY} name {REV_A} (Cargo.toml: 1)"
            )),
            "{case}"
        );
    }
}

/// Cargo cannot read such a manifest either.
#[test]
fn a_manifest_that_is_not_toml_is_refused_by_line_when_it_names_the_repository() {
    let pinned = format!("a = {{ git = \"{REPO_URL}\", rev = \"{REV_A}\" }}\n");
    let report = check(&[("Cargo.toml", &format!("{pinned}b = = 1\n"))]).unwrap_err();
    assert!(
        report.contains("\n  Cargo.toml:2: is not valid TOML: "),
        "{report}"
    );
    assert_eq!(declarations("b = = 1\n"), []);
}

#[test]
fn check_files_and_run_report_exit_codes_for_aligned_drifted_missing_and_empty() {
    let dir = tempfile::tempdir().unwrap();
    let root_path = dir.path().join("Cargo.toml");
    let tools_path = dir.path().join("tools.Cargo.toml");
    let (root, tools) = sample_manifests(REV_A);
    std::fs::write(&root_path, &root).unwrap();
    std::fs::write(&tools_path, &tools).unwrap();

    let summary = check_files(&[&root_path, &tools_path]).unwrap();
    assert!(summary.contains(REV_A), "{summary}");
    assert_eq!(
        run(Args {
            manifests: vec![root_path.clone(), tools_path.clone()]
        }),
        0
    );

    std::fs::write(
        &tools_path,
        drift(&tools, "unfolded-dev-tools", REV_A, REV_B),
    )
    .unwrap();
    let err = check_files(&[&root_path, &tools_path]).unwrap_err();
    assert!(matches!(err, Failure::Check(_)), "{err}");
    assert_eq!(err.exit_code(), 1);
    assert_eq!(
        run(Args {
            manifests: vec![root_path.clone(), tools_path.clone()]
        }),
        1
    );

    let missing = dir.path().join("missing.toml");
    let err = check_files(&[&missing]).unwrap_err();
    assert!(matches!(err, Failure::Read { .. }), "{err}");
    assert_eq!(err.exit_code(), 2);
    assert_eq!(
        run(Args {
            manifests: vec![missing]
        }),
        2
    );

    let empty: &[&std::path::Path] = &[];
    let err = check_files(empty).unwrap_err();
    assert!(matches!(err, Failure::NoManifests), "{err}");
    assert_eq!(err.exit_code(), 2);
    assert_eq!(run(Args { manifests: vec![] }), 2);
}
