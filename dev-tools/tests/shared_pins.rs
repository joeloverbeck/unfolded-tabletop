use unfolded_dev_tools::shared_pins::{Args, Failure, REPOSITORY, check, check_files, run};

const REV_A: &str = "5e4ca4d3a5d9e50db1b0864123e19d511278a3c0";
const REV_B: &str = "9ab6f1ebc3c4162a09681d5d215f26c04cd93cd8";

fn sample_manifests(revision: &str) -> (String, String) {
    let url = format!("https://{REPOSITORY}");
    let root = format!(
        "[dependencies]\n\
         unfolded-assets = {{ git = \"{url}\", rev = \"{revision}\" }}\n\
         unfolded-random = {{ git = \"{url}\", rev = \"{revision}\" }}\n\
         [patch.crates-io]\n\
         wgpu-hal = {{ git = \"{url}\", rev = \"{revision}\" }}\n"
    );
    let tools = format!(
        "[dependencies]\n\
         unfolded-dev-tools = {{ git = \"{url}\", rev = \"{revision}\" }}\n"
    );
    (root, tools)
}

fn drift(text: &str, name: &str, from: &str, to: &str) -> String {
    let mut moved = 0;
    let lines: Vec<_> = text
        .lines()
        .map(|line| {
            if line.starts_with(&format!("{name} = ")) && line.contains(REPOSITORY) {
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
    let (root, tools) = sample_manifests(REV_A);
    let summary = check(&[("Cargo.toml", &root), ("tools/Cargo.toml", &tools)]).unwrap();
    assert!(summary.contains("All 4 declarations"), "{summary}");
    assert!(summary.contains(REV_A), "{summary}");
    assert!(
        summary.ends_with("(Cargo.toml: 3, tools/Cargo.toml: 1)"),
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
        let moved = report.split_once(&format!("  {REV_B}\n")).unwrap().1;
        assert_eq!(moved.lines().count(), 1, "{report}");
        assert!(moved.trim_end().ends_with(&format!(" {name}")), "{report}");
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
    let url = format!("https://{REPOSITORY}");
    let valid = format!("a = {{ git = \"{url}\", rev = \"{REV_A}\" }}");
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
        let bad = format!("b = {{ git = \"{url}\", rev = \"{bad_rev}\" }}");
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
    let agreed_short = format!("a = {{ git = \"{url}\", rev = \"0510364\" }}");
    let report = check(&[
        ("Cargo.toml", &agreed_short),
        ("tools/Cargo.toml", &agreed_short),
    ])
    .unwrap_err();
    assert!(report.contains("40-character hexadecimal"), "{report}");
}

#[test]
fn declarations_the_check_cannot_read_are_refused_not_skipped() {
    let url = format!("https://{REPOSITORY}");
    let pinned = format!("a = {{ git = \"{url}\", rev = \"{REV_B}\" }}");
    for (case, text) in [
        (
            "dotted table",
            format!("[dependencies.a]\ngit = \"{url}\"\nrev = \"{REV_B}\""),
        ),
        (
            "branch",
            format!("a = {{ git = \"{url}\", branch = \"main\" }}"),
        ),
        ("no revision", format!("a = {{ git = \"{url}\" }}")),
        (
            "multi-line",
            format!("a = {{ git = \"{url}\", features = [\n  \"x\",\n] }}"),
        ),
        (
            "unterminated",
            format!("a = {{ git = \"{url}, rev = \"{REV_B}\" }}"),
        ),
        (
            "repeated",
            format!("a = {{ git = \"{url}\", rev = \"{REV_B}\", rev = \"x\" }}"),
        ),
        ("trailing text", format!("{pinned} b")),
        (
            "quoted git key",
            format!("[dependencies.b]\n\"git\" = \"{url}\""),
        ),
        ("spaced dotted key", format!("b . git = \"{url}\"")),
        ("quoted dotted key", format!("b.\"git\" = \"{url}\"")),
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
            format!("[patch.\"{url}\"]\nunfolded-assets = {{ path = \"x\" }}"),
        ),
        (
            "continuation",
            format!("b = {{\n  version = \"1\", git = \"{url}\", rev = \"{REV_B}\" }}"),
        ),
        (
            "invalid escape",
            format!("b = {{ git = \"{url}\", rev = \"\\u00\" }}"),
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

#[test]
fn unusual_spellings_of_the_repository_join_the_comparison() {
    let pinned = format!("a = {{ git = \"https://{REPOSITORY}\", rev = \"{REV_B}\" }}");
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
    let url = format!("https://{REPOSITORY}");
    let text = [
        format!("# {url} at any revision"),
        format!("homepage = \"{url}\""),
        "other = { git = \"https://github.com/joeloverbeck/other\", branch = \"main\" }".into(),
        format!(
            "a = {{ git = \"{url}.git\", rev = \"{REV_B}\", features = [\"x\", \"y\"], optional = true }} # pin"
        ),
        format!(
            "b = {{ version = \"1\", git = '{url}/', rev = '{REV_B}', default-features = false, }}"
        ),
        format!("\"c\" = {{ rev = \"{REV_B}\", git = \"{url}\", package = \"d\" }}"),
    ]
    .join("\n");
    let summary = check(&[
        ("Cargo.toml", &text),
        (
            "tools/Cargo.toml",
            &format!("a = {{ git = \"{url}\", rev = \"{REV_B}\" }}"),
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
