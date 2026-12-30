//! One running copy of an app. A second one hands over its arguments and leaves.

/// What [`claim`] found out
pub(crate) enum Instance {
    /// We are the first. Later copies report through the callback for as long as this lives.
    First(#[allow(dead_code)] Option<std::fs::File>),
    /// Another copy runs and has got our arguments
    Other,
}

#[cfg(not(unix))]
pub(crate) fn claim(_: &str, _: impl Fn(Vec<String>) + Send + 'static) -> Instance {
    Instance::First(None)
}

#[cfg(unix)]
pub(crate) fn claim(id: &str, opened: impl Fn(Vec<String>) + Send + 'static) -> Instance {
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::Duration;

    /// Arguments are short. This stops a broken client from filling the memory.
    const MAX: u64 = 1 << 20;

    // Only the user can get into this folder. Without it every copy runs on its own.
    let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from) else {
        return Instance::First(None);
    };
    let socket = dir.join(format!("{id}.socket"));
    let lock = dir.join(format!("{id}.lock"));
    let Ok(lock) = std::fs::File::create(lock) else {
        return Instance::First(None);
    };
    // The system drops the lock when its owner dies, so a crash leaves nothing behind
    for _ in 0..100 {
        if lock.try_lock().is_ok() {
            let _ = std::fs::remove_file(&socket);
            let Ok(listener) = UnixListener::bind(&socket) else {
                break;
            };
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    let mut text = String::new();
                    if (&stream).take(MAX).read_to_string(&mut text).is_ok()
                        && let Ok(args) = serde_json::from_str(&text)
                    {
                        opened(args);
                        let _ = (&stream).write_all(b"ok");
                    }
                }
            });
            break;
        }
        let args: Vec<_> = std::env::args_os()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let hand_over = || -> std::io::Result<()> {
            let mut stream = UnixStream::connect(&socket)?;
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            stream.write_all(&serde_json::to_vec(&args)?)?;
            stream.shutdown(std::net::Shutdown::Write)?;
            stream.read_exact(&mut [0; 2])
        };
        if hand_over().is_ok() {
            return Instance::Other;
        }
        // The other copy is just starting or ending
        std::thread::sleep(Duration::from_millis(20));
    }
    Instance::First(Some(lock))
}
