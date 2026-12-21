//! A WSL child replaces each Unix connection. A bounded reader lets the
//! existing RPC deadlines apply even when a distribution stops responding.
use std::{
    fs,
    io::{self, Cursor, Read, Write},
    net::Shutdown,
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

pub fn command() -> io::Result<Command> {
    let root =
        std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("SystemRoot missing"))?;
    let mut cmd = Command::new(Path::new(&root).join("System32/wsl.exe"));
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    Ok(cmd)
}

struct Process {
    child: Mutex<Child>,
    input: Mutex<ChildStdin>,
}
impl Drop for Process {
    fn drop(&mut self) {
        let child = self.child.get_mut().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}

struct Output {
    chunks: Receiver<io::Result<Vec<u8>>>,
    current: Cursor<Vec<u8>>,
    timeout: Option<Duration>,
}

#[derive(Clone)]
pub(crate) struct Stream {
    process: Arc<Process>,
    output: Arc<Mutex<Output>>,
}

impl Stream {
    pub fn connect(selection: &Path) -> io::Result<Self> {
        let distro = fs::read_to_string(selection)?;
        if distro.is_empty() || distro.starts_with('-') || distro.contains(['\r', '\n']) {
            return Err(io::Error::other("Invalid WSL distribution"));
        }
        let mut child = command()?
            .args(["-d", &distro, "--", "ptyra", "bridge"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take().unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let (tx, chunks) = mpsc::sync_channel(4);
        thread::spawn(move || loop {
            let mut data = vec![0; 16384];
            match stdout.read(&mut data) {
                Ok(0) => break,
                Ok(n) => data.truncate(n),
                Err(e) => {
                    let _ = tx.send(Err(e));
                    break;
                }
            }
            if tx.send(Ok(data)).is_err() {
                break;
            }
        });
        Ok(Self {
            process: Arc::new(Process {
                child: Mutex::new(child),
                input: Mutex::new(input),
            }),
            output: Arc::new(Mutex::new(Output {
                chunks,
                current: Cursor::default(),
                timeout: None,
            })),
        })
    }
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(self.clone())
    }
    pub fn shutdown(&self, _: Shutdown) -> io::Result<()> {
        self.process.child.lock().unwrap().kill()
    }
    pub fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        self.output.lock().unwrap().timeout = t;
        Ok(())
    }
}
impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut out = self.output.lock().unwrap();
        let n = out.current.read(buf)?;
        if n > 0 || buf.is_empty() {
            return Ok(n);
        }
        let next = match out.timeout {
            Some(t) => out.chunks.recv_timeout(t),
            None => out
                .chunks
                .recv()
                .map_err(|_| RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(data) => {
                out.current = Cursor::new(data?);
                out.current.read(buf)
            }
            Err(RecvTimeoutError::Timeout) => Err(io::ErrorKind::TimedOut.into()),
            Err(RecvTimeoutError::Disconnected) => Ok(0),
        }
    }
}
impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.process.input.lock().unwrap().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.process.input.lock().unwrap().flush()
    }
}
