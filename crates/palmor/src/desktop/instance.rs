//! One running copy of an app. A second one hands over its arguments and leaves.

use std::fs::File;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

/// Arguments are short. This stops a broken client from filling the memory.
const MAX: u64 = 1 << 20;

/// What [`claim`] found out
pub(crate) enum Instance {
    /// We are the first. Later copies report through the callback for as long as this lives.
    First(#[allow(dead_code)] Option<File>),
    /// Another copy runs and has got our arguments
    Other,
}

pub(crate) fn claim(id: &str, opened: impl Fn(Vec<String>) + Send + 'static) -> Instance {
    // Only the user can get into this folder. Without it every copy runs on its own.
    let Some(dir) = private_dir(id) else {
        return Instance::First(None);
    };
    let place = dir.join(format!("{id}.socket"));
    let Ok(lock) = File::create(dir.join(format!("{id}.lock"))) else {
        return Instance::First(None);
    };
    // The system drops the lock when its owner dies, so a crash leaves nothing behind
    for _ in 0..100 {
        if lock.try_lock().is_ok() {
            if let Err(error) = wire::listen(&place, opened) {
                eprintln!("palmor: later copies cannot reach this one: {error}");
            }
            break;
        }
        if hand_over(&place).is_ok() {
            return Instance::Other;
        }
        // The other copy is just starting or ending
        std::thread::sleep(Duration::from_millis(20));
    }
    Instance::First(Some(lock))
}

fn hand_over(place: &std::path::Path) -> std::io::Result<()> {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let mut stream = wire::connect(place)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(&serde_json::to_vec(&args)?)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    stream.read_exact(&mut [0; 2])
}

fn serve(mut stream: impl Read + Write, opened: &impl Fn(Vec<String>)) {
    let mut text = String::new();
    if (&mut stream).take(MAX).read_to_string(&mut text).is_ok()
        && let Ok(args) = serde_json::from_str(&text)
    {
        opened(args);
        let _ = stream.write_all(b"ok");
    }
}

fn private_dir(id: &str) -> Option<PathBuf> {
    let variable = if cfg!(windows) {
        "LOCALAPPDATA"
    } else if cfg!(target_os = "macos") {
        "TMPDIR"
    } else {
        "XDG_RUNTIME_DIR"
    };
    let dir = PathBuf::from(std::env::var_os(variable)?);
    if !cfg!(windows) {
        return Some(dir);
    }
    let dir = dir.join(id);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

#[cfg(unix)]
mod wire {
    use super::*;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;

    pub fn listen(
        place: &Path,
        opened: impl Fn(Vec<String>) + Send + 'static,
    ) -> std::io::Result<()> {
        let _ = std::fs::remove_file(place);
        let listener = UnixListener::bind(place)?;
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                serve(stream, &opened);
            }
        });
        Ok(())
    }

    pub fn connect(place: &Path) -> std::io::Result<UnixStream> {
        UnixStream::connect(place)
    }
}

/// Without Unix sockets: a local port. A secret in a file that only the user can read keeps
/// other users of the computer out.
#[cfg(not(unix))]
mod wire {
    use super::*;
    use std::hash::{BuildHasher as _, RandomState};
    use std::net::{Ipv4Addr, TcpListener, TcpStream};
    use std::path::Path;

    pub fn listen(
        place: &Path,
        opened: impl Fn(Vec<String>) + Send + 'static,
    ) -> std::io::Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        // The keys come from the random generator of the system
        let secret: String = (0..4)
            .map(|i| format!("{:016x}", RandomState::new().hash_one(i)))
            .collect();
        std::fs::write(place, format!("{port} {secret}"))?;
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut told = [0; 64];
                if stream.read_exact(&mut told).is_ok() && told == secret.as_bytes() {
                    serve(stream, &opened);
                }
            }
        });
        Ok(())
    }

    pub fn connect(place: &Path) -> std::io::Result<TcpStream> {
        let text = std::fs::read_to_string(place)?;
        let (port, secret) = text
            .split_once(' ')
            .ok_or(std::io::ErrorKind::InvalidData)?;
        let port: u16 = port
            .parse()
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
        stream.write_all(secret.as_bytes())?;
        Ok(stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_second_copy_hands_over() {
        let id = format!("dev.palmor.test-{}", std::process::id());
        let (sender, receiver) = std::sync::mpsc::channel();
        let first = claim(&id, move |args| sender.send(args).unwrap());
        if matches!(first, Instance::First(None)) {
            eprintln!("skipped: no private folder");
            return;
        }
        assert!(matches!(claim(&id, |_| {}), Instance::Other));
        let args = receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(args, std::env::args().skip(1).collect::<Vec<_>>());
        drop(first);
        assert!(matches!(claim(&id, |_| {}), Instance::First(Some(_))));
        let dir = private_dir(&id).unwrap();
        for end in ["lock", "socket"] {
            let _ = std::fs::remove_file(dir.join(format!("{id}.{end}")));
        }
    }
}
