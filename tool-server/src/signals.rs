//! The signals with which a client ends its tool server, held back until the session has
//! left its seat.

use std::io;

const ENDING: [libc::c_int; 3] = [libc::SIGTERM, libc::SIGHUP, libc::SIGINT];

/// The held signals. None of them ends the process by itself any more.
#[derive(Clone, Copy)]
pub(crate) struct Signals(libc::sigset_t);

impl Signals {
    /// Hold the signals back in this thread and in every thread that it starts from now on.
    /// One that this process inherited as ignored stays ignored.
    pub(crate) fn hold() -> io::Result<Self> {
        // SAFETY: each call gets initialised arguments, and an all-zero `sigset_t` or
        // `sigaction` is a valid one to write to.
        unsafe {
            let mut signals: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut signals);
            for signal in ENDING {
                let mut current: libc::sigaction = std::mem::zeroed();
                libc::sigaction(signal, std::ptr::null(), &mut current);
                if current.sa_sigaction != libc::SIG_IGN {
                    libc::sigaddset(&mut signals, signal);
                }
            }
            match libc::pthread_sigmask(libc::SIG_BLOCK, &signals, std::ptr::null_mut()) {
                0 => Ok(Self(signals)),
                error => Err(io::Error::from_raw_os_error(error)),
            }
        }
    }

    /// Wait for one of the signals.
    pub(crate) fn next(&self) -> Option<libc::c_int> {
        let mut signal = 0;
        // SAFETY: the set is initialised, and `signal` is a place to write to.
        let waited = unsafe { libc::sigwait(&self.0, &mut signal) };
        (waited == 0).then_some(signal)
    }

    /// End this process as `signal` would have.
    pub(crate) fn end_by(&self, signal: libc::c_int) -> ! {
        // SAFETY: the set is initialised. Let through here, the signal's default action ends
        // the process.
        unsafe {
            libc::pthread_sigmask(libc::SIG_UNBLOCK, &self.0, std::ptr::null_mut());
            libc::raise(signal);
        }
        std::process::exit(128 + signal)
    }
}
