//! Keeps one copy of the app running per user. Starting it again asks the first
//! copy to show or dismiss its window, so any desktop's own shortcut settings can
//! run `cuecard-gui`.

use std::{
    fs::{self, DirBuilder, File, TryLockError},
    io,
    os::unix::{
        fs::DirBuilderExt,
        net::{UnixListener, UnixStream},
    },
    path::Path,
    thread,
    time::Duration,
};

/// Makes this the running copy for as long as the returned file stays open, and
/// calls `on_start` each time the app is started again. Returns `None` when
/// another copy is running, after telling it.
pub fn claim(directory: &Path, on_start: impl Fn() + Send + 'static) -> io::Result<Option<File>> {
    // Anyone who can enter the directory can reach the socket.
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    let socket = directory.join("gui.sock");
    let lock = File::create(directory.join("gui.lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return tell(&socket).map(|()| None),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    // The lock was free, so this socket is from a copy that is gone.
    match fs::remove_file(&socket) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(&socket)?;
    thread::spawn(move || {
        // Connecting is the whole message.
        for _ in listener.incoming().flatten() {
            on_start();
        }
    });
    Ok(Some(lock))
}

fn tell(socket: &Path) -> io::Result<()> {
    // The other copy starts listening a moment after it takes the lock.
    for _ in 0..20 {
        if UnixStream::connect(socket).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
    UnixStream::connect(socket).map(drop)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn a_second_copy_tells_the_first_and_steps_aside() {
        let directory = tempfile::tempdir().unwrap();
        let (sender, starts) = mpsc::channel();
        let first = claim(directory.path(), move || sender.send(()).unwrap()).unwrap();
        assert!(first.is_some());

        let second = claim(directory.path(), || {}).unwrap();

        assert!(second.is_none());
        starts.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn a_socket_left_by_a_crash_is_no_obstacle() {
        let directory = tempfile::tempdir().unwrap();
        drop(UnixListener::bind(directory.path().join("gui.sock")).unwrap());

        assert!(claim(directory.path(), || {}).unwrap().is_some());
    }
}
