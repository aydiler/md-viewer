// SPDX-License-Identifier: GPL-3.0-or-later
//! Files opened from outside go to the window that is open already (devlog
//! 249).
//!
//! The first window listens on a socket in the app's data folder. A second
//! `md-viewer file.md` finds it there, hands the file over and ends. Anything
//! that goes wrong on the way means a window of its own, as before: the file
//! always opens. Only on Unix; on Windows each file still gets a window.
//!
//! On Wayland a window cannot bring itself to the front. The file manager
//! gives the program it starts a token for that, which is handed over with
//! the file.

use serde::{Deserialize, Serialize};

/// What a second start asks the open window for.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub(crate) struct Request {
    /// Absolute paths of files, or web addresses.
    pub(crate) open: Vec<String>,
    /// The start's `XDG_ACTIVATION_TOKEN`.
    pub(crate) token: Option<String>,
}

#[cfg(unix)]
pub(crate) use unix::{hand_over, OneWindow};

#[cfg(unix)]
mod unix {
    use super::Request;
    use crate::egui;
    use std::io::{self, BufRead, BufReader, Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, Sender};
    use std::sync::Arc;
    use std::time::Duration;

    /// How long either side waits for the other.
    const PATIENCE: Duration = Duration::from_secs(2);
    /// How often a window looks whether the one that listened has gone.
    const RETRY: Duration = Duration::from_secs(2);
    const LONGEST: u64 = 1024 * 1024;
    const TAKEN: &str = "taken\n";

    /// Where the window on this screen listens. Another screen or login has
    /// a window of its own.
    fn address() -> Option<PathBuf> {
        let screen = ["WAYLAND_DISPLAY", "DISPLAY"]
            .map(|name| std::env::var(name).unwrap_or_default())
            .join("|");
        let name = format!("window-{:016x}.sock", {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(&screen, &mut hasher);
            std::hash::Hasher::finish(&hasher)
        });
        let path = eframe::storage_dir("md-viewer")?.join(name);
        // A socket's path has to fit in 104 bytes.
        (path.as_os_str().len() < 100).then_some(path)
    }

    /// Give `request` to the open window. Whether one took it.
    pub(crate) fn hand_over(request: &Request) -> bool {
        address().is_some_and(|address| ask(&address, request).unwrap_or(false))
    }

    fn ask(address: &Path, request: &Request) -> io::Result<bool> {
        let mut stream = UnixStream::connect(address)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        writeln!(stream, "{}", serde_json::to_string(request)?)?;
        let mut reply = String::new();
        stream.take(TAKEN.len() as u64).read_to_string(&mut reply)?;
        Ok(reply == TAKEN)
    }

    /// The open window's ear. Dropped, the next start gets its own window.
    pub(crate) struct OneWindow {
        requests: Receiver<Request>,
        stop: Arc<AtomicBool>,
        address: PathBuf,
    }

    impl OneWindow {
        /// Listen, now or as soon as the window that does is closed. `raise`
        /// gets each token on the listening thread: a minimized window draws
        /// no frame that could use it.
        pub(crate) fn new(
            ctx: &egui::Context,
            raise: impl Fn(&str) + Send + 'static,
        ) -> Option<Self> {
            Self::at(address()?, ctx, raise)
        }

        fn at(
            address: PathBuf,
            ctx: &egui::Context,
            raise: impl Fn(&str) + Send + 'static,
        ) -> Option<Self> {
            let (sender, requests) = std::sync::mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            let (at, stopped, ctx) = (address.clone(), stop.clone(), ctx.clone());
            let listen = move || {
                while !stopped.load(Ordering::Relaxed) {
                    match bind(&at) {
                        Ok(listener) => return serve(&listener, &stopped, &sender, &ctx, &raise),
                        Err(error) => log::debug!("not listening yet: {error}"),
                    }
                    std::thread::sleep(RETRY);
                }
            };
            let thread = std::thread::Builder::new().name("one-window".to_owned());
            thread.spawn(listen).ok()?;
            Some(Self {
                requests,
                stop,
                address,
            })
        }

        pub(crate) fn poll(&self) -> Option<Request> {
            self.requests.try_recv().ok()
        }
    }

    impl Drop for OneWindow {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            // Wake the thread. If it is another window's socket, that one
            // sees an empty message.
            let _ = UnixStream::connect(&self.address);
        }
    }

    fn bind(address: &Path) -> io::Result<UnixListener> {
        if UnixStream::connect(address).is_ok() {
            return Err(io::Error::other("another window listens"));
        }
        if let Some(folder) = address.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Left behind by a window that did not end properly.
        let _ = std::fs::remove_file(address);
        let listener = UnixListener::bind(address)?;
        std::fs::set_permissions(address, std::fs::Permissions::from_mode(0o600))?;
        Ok(listener)
    }

    fn serve(
        listener: &UnixListener,
        stopped: &AtomicBool,
        sender: &Sender<Request>,
        ctx: &egui::Context,
        raise: &impl Fn(&str),
    ) {
        for stream in listener.incoming() {
            if stopped.load(Ordering::Relaxed) {
                break;
            }
            let Some(request) = stream.ok().and_then(|stream| take(stream, sender).ok()) else {
                continue;
            };
            if let Some(token) = &request.token {
                raise(token);
            }
            ctx.request_repaint();
        }
        // Not another window's: this one held it until now.
        if let Ok(address) = listener.local_addr() {
            if let Some(path) = address.as_pathname() {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    /// Read one request, pass it on, and only then say that it is taken.
    fn take(stream: UnixStream, sender: &Sender<Request>) -> io::Result<Request> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let mut line = String::new();
        BufReader::new((&stream).take(LONGEST)).read_line(&mut line)?;
        let request: Request = serde_json::from_str(&line)?;
        sender
            .send(request.clone())
            .map_err(|_| io::Error::other("the window is closing"))?;
        (&stream).write_all(TAKEN.as_bytes())?;
        Ok(request)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn wait(mut done: impl FnMut() -> bool) -> bool {
            (0..400).any(|_| {
                std::thread::sleep(Duration::from_millis(10));
                done()
            })
        }

        #[test]
        fn a_second_start_hands_its_file_to_the_open_window() {
            let folder = std::env::temp_dir().join(format!("mdv-one-{}", std::process::id()));
            let address = folder.join("w.sock");
            let request = Request {
                open: vec!["/notes/größe.md".to_owned()],
                token: Some("t1".to_owned()),
            };
            assert!(ask(&address, &request).is_err(), "no window yet");

            // Left behind by a crash.
            std::fs::create_dir_all(&folder).unwrap();
            drop(UnixListener::bind(&address).unwrap());
            let ctx = egui::Context::default();
            let (raised, tokens) = std::sync::mpsc::channel();
            let first = OneWindow::at(address.clone(), &ctx, move |token| {
                raised.send(token.to_owned()).unwrap();
            })
            .unwrap();
            assert!(wait(|| ask(&address, &request).unwrap_or(false)));
            assert_eq!(first.poll(), Some(request.clone()));
            assert_eq!(tokens.recv_timeout(PATIENCE).unwrap(), "t1");
            let mode = std::fs::metadata(&address).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);

            // A second window waits, and takes over when the first closes.
            let second = OneWindow::at(address.clone(), &ctx, |_| ()).unwrap();
            assert!(ask(&address, &request).unwrap());
            assert!(second.poll().is_none() && first.poll().is_some());
            drop(first);
            assert!(wait(
                || ask(&address, &request).unwrap_or(false) && second.poll().is_some()
            ));
            drop(second);
            assert!(wait(|| !address.exists()));
            let _ = std::fs::remove_dir_all(&folder);
        }
    }
}

#[cfg(not(unix))]
pub(crate) fn hand_over(_request: &Request) -> bool {
    false
}

#[cfg(not(unix))]
pub(crate) struct OneWindow;

#[cfg(not(unix))]
impl OneWindow {
    pub(crate) fn new(_: &crate::egui::Context, _: impl Fn(&str) + Send + 'static) -> Option<Self> {
        None
    }

    pub(crate) fn poll(&self) -> Option<Request> {
        None
    }
}
