use std::fs;
use unfolded_dev_tools::copy_verified;

// SHA-256 for the three bytes `abc`.
const SELECTED: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn installs_the_selected_bytes_at_a_fresh_destination() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("retained");
    fs::write(&source, b"abc").unwrap();

    copy_verified(&source, &destination, SELECTED, None).unwrap();

    assert_eq!(fs::read(&destination).unwrap(), b"abc");
    assert_eq!(fs::read(&source).unwrap(), b"abc");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}

#[test]
fn refuses_a_source_that_no_longer_matches_the_selection() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("retained");
    fs::write(&source, b"rebuilt").unwrap();

    let error = copy_verified(&source, &destination, SELECTED, None).unwrap_err();

    assert!(format!("{error:#}").contains("Selected source changed"));
    assert!(!destination.exists());
    assert_eq!(fs::read(&source).unwrap(), b"rebuilt");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn leaves_an_occupied_destination_intact() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let destination = directory.path().join("retained");
    fs::write(&source, b"abc").unwrap();
    fs::write(&destination, b"prior evidence").unwrap();

    let error = copy_verified(&source, &destination, SELECTED, None).unwrap_err();

    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&destination).unwrap(), b"prior evidence");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}
