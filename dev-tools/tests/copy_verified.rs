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

#[cfg(target_os = "linux")]
#[test]
fn rejects_a_source_replaced_while_the_selected_bytes_are_being_read() {
    use std::{
        ffi::CString,
        io::Write,
        os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
        thread,
        time::{Duration, Instant},
    };

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let source_name = CString::new(source.as_os_str().as_bytes()).unwrap();
    // SAFETY: the name is a live NUL-terminated path in the test directory.
    assert_eq!(unsafe { libc::mkfifo(source_name.as_ptr(), 0o600) }, 0);
    let replacement = directory.path().join("replacement");
    fs::write(&replacement, b"rebuilt").unwrap();
    let destination = directory.path().join("retained");

    let error = thread::scope(|scope| {
        let copy = scope.spawn(|| copy_verified(&source, &destination, SELECTED, None));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut writer = loop {
            let opened = fs::OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&source);
            match opened {
                Ok(writer) => break writer,
                Err(error)
                    if error.raw_os_error() == Some(libc::ENXIO) && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("Cannot open the staged copy's source FIFO: {error}"),
            }
        };
        // The copy already opened the FIFO. It cannot reach EOF until we have
        // installed the replacement, written the selected bytes and closed.
        fs::rename(&replacement, &source).unwrap();
        writer.write_all(b"abc").unwrap();
        drop(writer);
        copy.join().unwrap().unwrap_err()
    });

    assert!(format!("{error:#}").contains("Selected source changed"));
    assert_eq!(fs::read(&source).unwrap(), b"rebuilt");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}
