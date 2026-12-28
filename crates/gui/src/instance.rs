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

/// The running copy, for as long as this is kept.
pub struct Instance {
    _lock: File,
    listener: UnixListener,
}

impl Instance {
    /// Returns `None` when another copy is running, after telling it.
    pub fn claim(directory: &Path) -> io::Result<Option<Self>> {
        // Anyone who can enter the directory could reach the socket.
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(directory)?;
        let socket = directory.join("socket");
        let lock = File::create(directory.join("lock"))?;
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
        Ok(Some(Self {
            _lock: lock,
            listener,
        }))
    }

    /// Calls `on_start` each time the app is started again.
    pub fn listen(&self, on_start: impl Fn() + Send + 'static) -> io::Result<()> {
        let listener = self.listener.try_clone()?;
        thread::spawn(move || {
            // Connecting is the whole message.
            for _ in listener.incoming().flatten() {
                on_start();
            }
        });
        Ok(())
    }
}

fn tell(socket: &Path) -> io::Result<()> {
    // The other copy opens its socket a moment after it takes the lock.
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
        let first = Instance::claim(directory.path()).unwrap().unwrap();
        first.listen(move || sender.send(()).unwrap()).unwrap();

        let second = Instance::claim(directory.path()).unwrap();

        assert!(second.is_none());
        starts.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn a_socket_left_by_a_crash_is_no_obstacle() {
        let directory = tempfile::tempdir().unwrap();
        drop(UnixListener::bind(directory.path().join("socket")).unwrap());

        assert!(Instance::claim(directory.path()).unwrap().is_some());
    }
}
