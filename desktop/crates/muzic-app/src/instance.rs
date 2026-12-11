//! Opening files while MuzicStream already runs: the new process hands its files to the
//! running one over a local connection and exits.

use std::fs::{File, TryLockError};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The files named on the command line (made absolute for the handover).
pub fn files_from_args() -> Vec<PathBuf> {
    std::env::args_os().skip(1).filter_map(|a| std::path::absolute(a).ok()).filter(|p| p.is_file()).collect()
}

/// True: a running MuzicStream took `files`, so this process is done. Otherwise it stays,
/// and, if it is the first one, files from later processes arrive on `tx`.
pub fn hand_over(dir: &Path, files: &[PathBuf], tx: async_channel::Sender<PathBuf>) -> bool {
    let Ok(lock) = File::options().create(true).truncate(false).write(true).open(dir.join("instance.lock")) else { return false };
    let addr = dir.join("instance.addr");
    match lock.try_lock() {
        Ok(()) => {
            // Held until the process ends
            std::mem::forget(lock);
            listen(&addr, tx);
            false
        }
        Err(TryLockError::WouldBlock) if !files.is_empty() => {
            // The first process may still be writing its address
            (0..30).any(|i| {
                if i > 0 {
                    std::thread::sleep(Duration::from_millis(100));
                }
                send(&addr, files).is_some()
            })
        }
        Err(_) => false,
    }
}

fn listen(addr: &Path, tx: async_channel::Sender<PathBuf>) {
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) else { return };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    // Only who can read the data folder may make the app open files (a web page can reach localhost)
    let secret = muzic_host::repo::new_secret();
    if std::fs::write(addr, format!("{port} {secret}")).is_err() {
        return;
    }
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut lines = BufReader::new((&stream).take(64 * 1024)).lines().map_while(Result::ok);
            if lines.next().as_deref() != Some(secret.as_str()) {
                continue;
            }
            for file in lines.map(PathBuf::from).filter(|p| p.is_file()) {
                let _ = tx.send_blocking(file);
            }
            let _ = stream.write_all(b"ok");
        }
    });
}

fn send(addr: &Path, files: &[PathBuf]) -> Option<()> {
    let text = std::fs::read_to_string(addr).ok()?;
    let (port, secret) = text.split_once(' ')?;
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse().ok()?)).ok()?;
    // Windows only lets the running app bring its new window to the front if we allow it
    #[cfg(windows)]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            safe fn AllowSetForegroundWindow(process: u32) -> i32;
        }
        AllowSetForegroundWindow(u32::MAX);
    }
    let mut msg = format!("{secret}\n");
    for f in files {
        msg += &format!("{}\n", f.display());
    }
    stream.write_all(msg.as_bytes()).ok()?;
    stream.shutdown(std::net::Shutdown::Write).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut ok = [0; 2];
    stream.read_exact(&mut ok).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_process_hands_its_file_over() {
        let dir = std::env::temp_dir().join(format!("muzic-instance-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.mp3");
        std::fs::write(&file, "x").unwrap();
        let (tx, rx) = async_channel::unbounded();
        assert!(!hand_over(&dir, &[], tx));
        assert!(hand_over(&dir, std::slice::from_ref(&file), async_channel::unbounded().0));
        assert_eq!(rx.recv_blocking().unwrap(), file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
