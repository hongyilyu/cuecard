//! Puts text on the system clipboard so that it outlives this process.

#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    #[error(transparent)]
    System(#[from] arboard::Error),
    #[cfg(target_os = "linux")]
    #[error("{0}")]
    Holder(String),
    #[cfg(target_os = "linux")]
    #[error("the clipboard holder failed: {0}")]
    HolderIo(#[from] std::io::Error),
}

#[cfg(not(target_os = "linux"))]
pub fn set_text(text: &str) -> Result<(), ClipboardError> {
    Ok(arboard::Clipboard::new()?.set_text(text)?)
}

#[cfg(target_os = "linux")]
pub use holder::{HOLD_COMMAND, hold, set_text};

/// On Linux the clipboard's contents live in the process that set them. A copy
/// of this binary stays in the background to serve the text and exits once
/// something else is copied.
#[cfg(target_os = "linux")]
mod holder {
    use std::{
        env,
        io::{self, BufRead, BufReader, Read, Write, pipe},
        os::unix::process::CommandExt,
        process::{self, Command, Stdio},
        sync::mpsc::{self, Receiver, RecvTimeoutError},
        thread,
        time::Duration,
    };

    use arboard::{Clipboard, SetExtLinux};

    use super::ClipboardError;

    pub const HOLD_COMMAND: &str = "hold-clipboard";
    const READY: &str = "ready";
    /// Below the library's 5-second busy timeout, since a copy keeps the library
    /// locked while it waits.
    const DISPLAY_TIMEOUT: Duration = Duration::from_secs(3);
    const DISPLAY_CHECK_INTERVAL: Duration = Duration::from_secs(30);

    /// Returns once the holder has the clipboard, or with the reason it doesn't.
    pub fn set_text(text: &str) -> Result<(), ClipboardError> {
        let (text_reader, mut text_writer) = pipe()?;
        let (status_reader, status_writer) = pipe()?;
        // Never waited for: it outlives this process, which exits right after.
        Command::new(env::current_exe()?)
            .arg(HOLD_COMMAND)
            .stdin(text_reader)
            .stdout(status_writer)
            .stderr(Stdio::null())
            .current_dir("/")
            // Keeps Ctrl-C or a closing terminal from taking the clipboard with it.
            .process_group(0)
            .spawn()?;

        // A holder that dies early breaks this pipe and leaves no status below.
        let _ = text_writer.write_all(text.as_bytes());
        drop(text_writer);

        let mut status_reader = BufReader::new(status_reader);
        let mut status = String::new();
        status_reader.read_line(&mut status)?;
        if status.trim_end() == READY {
            return Ok(());
        }
        status_reader.read_to_string(&mut status)?;
        let reason = match status.trim() {
            "" => "the clipboard holder stopped unexpectedly",
            reason => reason,
        };
        Err(ClipboardError::Holder(reason.to_owned()))
    }

    /// Runs the holder: takes the text from standard input, reports on standard
    /// output, then serves the clipboard until something else is copied.
    pub fn hold() -> Result<(), ClipboardError> {
        let text = io::read_to_string(io::stdin())?;
        let mut stdout = io::stdout();
        let (taken, waiting) = mpsc::channel();
        thread::spawn(move || exit_without_display(&waiting));
        let mut clipboard = match take(&text) {
            Ok(clipboard) => clipboard,
            Err(error) => {
                writeln!(stdout, "{error}")?;
                return Err(error.into());
            }
        };
        // Stops the countdown in `exit_without_display`.
        drop(taken);
        writeln!(stdout, "{READY}")?;
        // Returns only once something else is copied, so `take` sets the text first
        // to learn whether that works.
        clipboard.set().wait().text(text)?;
        Ok(())
    }

    fn take(text: &str) -> Result<Clipboard, arboard::Error> {
        let mut clipboard = Clipboard::new()?;
        clipboard.set_text(text)?;
        Ok(clipboard)
    }

    /// Ends the holder when the display doesn't answer at first, and when it goes
    /// away later. arboard never wakes `wait` when the X server is gone, which
    /// would leave a holder behind after every logout.
    fn exit_without_display(taken: &Receiver<()>) {
        if taken.recv_timeout(DISPLAY_TIMEOUT) == Err(RecvTimeoutError::Timeout) {
            // The command that started this holder may be gone too.
            let _ = writeln!(io::stdout(), "the display didn't respond");
            process::exit(1);
        }
        loop {
            thread::sleep(DISPLAY_CHECK_INTERVAL);
            if Clipboard::new()
                .and_then(|mut clipboard| clipboard.get_text())
                .is_err()
            {
                process::exit(0);
            }
        }
    }
}
