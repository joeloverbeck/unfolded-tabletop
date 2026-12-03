#![cfg(target_os = "linux")]

use std::{fs, os::unix::process::CommandExt, path::Path, process::Command};
use unfolded_dev_tools::copy_verified;

const COPY_DIRECTORY: &str = "UNFOLDED_TEST_COPY_DIRECTORY";
const SOURCE_BYTES: usize = 128 * 1024;
// SHA-256 for SOURCE_BYTES zero bytes, from sha256sum.
const SELECTED: &str = "fa43239bcee7b97ca62f007cc68487560a39e19f74f3dde7486db3f98df8e471";

#[test]
fn a_short_write_leaves_no_partial_file_and_reports_the_cause() {
    if let Some(directory) = std::env::var_os(COPY_DIRECTORY) {
        let directory = Path::new(&directory);
        let source = directory.join("source");
        let destination = directory.join("retained");
        let error = copy_verified(&source, &destination, SELECTED, None).unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<std::io::Error>()
                .unwrap()
                .raw_os_error(),
            Some(libc::EFBIG)
        );
        let report = format!("{error:#}");
        assert!(report.contains(source.to_str().unwrap()), "{report}");
        assert!(report.contains(destination.to_str().unwrap()), "{report}");
        return;
    }

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source");
    let prior = directory.path().join("prior");
    let bytes = vec![0; SOURCE_BYTES];
    fs::write(&source, &bytes).unwrap();
    fs::write(&prior, b"prior evidence").unwrap();

    let mut child = Command::new(std::env::current_exe().unwrap());
    child.env(COPY_DIRECTORY, directory.path());
    // SAFETY: these async-signal-safe calls change only the test subprocess.
    unsafe {
        child.pre_exec(|| {
            libc::signal(libc::SIGXFSZ, libc::SIG_IGN);
            let limit = libc::rlimit {
                rlim_cur: 64 * 1024,
                rlim_max: 64 * 1024,
            };
            if libc::setrlimit(libc::RLIMIT_FSIZE, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let output = child.output().unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert_eq!(fs::read(&prior).unwrap(), b"prior evidence");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 2);
}
