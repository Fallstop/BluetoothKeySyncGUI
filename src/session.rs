use std::{
    env,
    fs::File,
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use rustix::process::geteuid;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use zeroize::Zeroizing;

use crate::{Receipt, Report, Selection, discovery, engine::Engine};

const TIMEOUT: &str = "The comparison session ended. Reopen the Windows drive and compare again.";
const LOST: &str = "The worker disconnected before confirming the result. Compare again before making any more changes.";
const AUTH: &str = "Access was not granted. Check that a polkit authentication agent is running.";
pub const MAX_UNLOCK_BYTES: usize = 4096;
const MAX_REQUEST: usize = 256 * 1024;
const MAX_REPLY: usize = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
enum Request {
    Sync(Selection),
    Undo,
    Refresh,
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Unlock { retry: bool },
    Ready(Report),
    Applied(Receipt, Option<Report>),
    Error(String),
}

fn send<T: Serialize>(socket: &mut UnixStream, message: &T) -> Result<()> {
    let bytes = serde_json::to_vec(message)?;
    ensure!(bytes.len() <= MAX_REPLY, "Too many devices to display.");
    socket.write_all(&(bytes.len() as u32).to_be_bytes())?;
    socket.write_all(&bytes)?;
    Ok(())
}

fn receive<T: DeserializeOwned>(socket: &mut UnixStream, limit: usize) -> Result<T> {
    let mut len = [0; 4];
    socket.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    ensure!(len <= limit, "Invalid session message.");
    let mut bytes = vec![0; len];
    socket.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn serve(mut socket: UnixStream, start: Result<Engine>) -> Result<()> {
    let mut engine = match start {
        Ok(engine) => engine,
        Err(e) => return send(&mut socket, &Reply::Error(e.to_string())),
    };
    send(&mut socket, &Reply::Ready(engine.report.clone()))?;
    while let Ok(request) = receive(&mut socket, MAX_REQUEST) {
        let result = match request {
            Request::Sync(plan) => engine.sync(plan),
            Request::Undo => engine.undo(),
            Request::Refresh => {
                engine = match engine.refresh() {
                    Ok(new) => new,
                    Err(error) => return send(&mut socket, &Reply::Error(error.to_string())),
                };
                send(&mut socket, &Reply::Ready(engine.report.clone()))?;
                continue;
            }
        };
        match result {
            Ok(mut receipt) => {
                engine = match engine.refresh() {
                    Ok(new) => new,
                    Err(_) => {
                        let warning = receipt.warning.get_or_insert_default();
                        warning.push_str(" Reopen the drive to refresh the device list.");
                        return send(&mut socket, &Reply::Applied(receipt, None));
                    }
                };
                send(&mut socket, &Reply::Applied(receipt, Some(engine.report.clone())))?;
            }
            Err(e) => send(&mut socket, &Reply::Error(e.to_string()))?,
        }
    }
    Ok(())
}

// The file picker hands over its already-open descriptor. For unmounted
// drives the worker resolves a bounded block identity, then uses UDisks.
// Neither mode accepts an arbitrary Windows path from the desktop.
pub fn run_worker(volume: bool) -> Result<()> {
    ensure!(
        geteuid().is_root()
            && env::var("PKEXEC_UID").ok().and_then(|v| v.parse::<u32>().ok()).is_some_and(|v| v > 0),
        "Start Keyway from your desktop."
    );
    let mut socket = UnixStream::from(io::stdout().as_fd().try_clone_to_owned()?);
    socket.set_read_timeout(Some(PendingUnlock::IDLE_TIMEOUT))?;
    socket.set_write_timeout(Some(Duration::from_secs(30)))?;
    if volume {
        let request = receive(&mut socket, 4096)?;
        let result = discovery::open_volume(request, |retry| {
            send(&mut socket, &Reply::Unlock { retry })?;
            read_unlock(&mut socket)
        });
        return match result {
            Ok((file, _lease)) => serve(socket, Engine::local(file)),
            Err(e) => send(&mut socket, &Reply::Error(e.to_string())),
        };
    }
    let file = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    serve(socket, Engine::local(file))
}

// A credential is a one-shot length-prefixed buffer. Never put it in an
// argument, an environment variable, a JSON message, or a diagnostic.
fn read_unlock(socket: &mut UnixStream) -> Result<Zeroizing<String>> {
    let mut header = [0; 2];
    socket.read_exact(&mut header)?;
    let len = usize::from(u16::from_be_bytes(header));
    ensure!((1..=MAX_UNLOCK_BYTES).contains(&len), "Invalid unlock response.");
    let mut bytes = Zeroizing::new(vec![0; len]);
    socket.read_exact(&mut bytes)?;
    let value = std::str::from_utf8(&bytes).context("Invalid unlock response.")?;
    ensure!(!value.contains('\0'), "Invalid unlock response.");
    Ok(Zeroizing::new(value.to_owned()))
}

pub(crate) fn recovery_shape(value: &str) -> bool {
    match value.len() {
        48 => value.bytes().all(|c| c.is_ascii_digit()),
        55 => value
            .bytes()
            .enumerate()
            .all(|(i, b)| if i % 7 == 6 { b == b' ' } else { b.is_ascii_digit() }),
        _ => false,
    }
}

pub(crate) fn format_unlock(value: Zeroizing<String>, verbatim: bool) -> Zeroizing<String> {
    // cryptsetup expects hyphens between the eight groups. The user can
    // opt out for a password which happens to have the same shape.
    if verbatim || !recovery_shape(&value) {
        return value;
    }
    let mut key = Zeroizing::new(String::with_capacity(55));
    for (i, ch) in value.chars().filter(|c| *c != ' ').enumerate() {
        if i > 0 && i % 6 == 0 {
            key.push('-');
        }
        key.push(ch);
    }
    key
}

pub enum Opening {
    Ready(Session),
    Unlock(PendingUnlock),
}

// Closing this socket while awaiting input cancels the worker. It has not
// unlocked or mounted anything at this point.
pub struct PendingUnlock {
    socket: UnixStream,
    cleanup: thread::JoinHandle<()>,
    pub retry: bool,
}

impl PendingUnlock {
    pub const IDLE_TIMEOUT: Duration = Duration::from_secs(600);

    pub fn unlock(mut self, value: Zeroizing<String>) -> Result<Opening> {
        ensure!(
            (1..=MAX_UNLOCK_BYTES).contains(&value.len()) && !value.contains('\0'),
            "Enter a BitLocker password or recovery key."
        );
        self.socket.write_all(&(value.len() as u16).to_be_bytes()).context(TIMEOUT)?;
        self.socket.write_all(value.as_bytes()).context(TIMEOUT)?;
        drop(value);
        Session::start(self.socket, self.cleanup, true)
    }
}

pub struct Session {
    socket: UnixStream,
    cleanup: Option<thread::JoinHandle<()>>,
    closed: bool,
    pub report: Report,
}

impl Session {
    pub fn connect(source: &discovery::Source, allow_updates: bool) -> Result<Opening> {
        Self::connect_with_agent(source, allow_updates, false)
    }

    pub(crate) fn connect_with_agent(
        source: &discovery::Source,
        allow_updates: bool,
        terminal: bool,
    ) -> Result<Opening> {
        let (input, worker_mode, volume) = match source.prepare(allow_updates)? {
            discovery::Prepared::File(file) => (Stdio::from(file), "--worker", None),
            discovery::Prepared::Volume(spec) => (Stdio::null(), "--volume-worker", Some(spec)),
        };
        let (mut client, worker) = UnixStream::pair()?;
        let mut command = Command::new("/usr/bin/pkexec");
        if !terminal {
            command.arg("--disable-internal-agent");
        }
        let mut child = command
            .arg(env::current_exe()?)
            .arg(worker_mode)
            .stdin(input)
            .stdout(Stdio::from(OwnedFd::from(worker)))
            .stderr(if terminal { Stdio::inherit() } else { Stdio::null() })
            .spawn()
            .context("Install polkit with pkexec to compare Linux pairings.")?;
        let cleanup = thread::spawn(move || {
            let _ = child.wait();
        });
        if let Some(volume) = volume {
            send(&mut client, &volume).context(AUTH)?;
        }
        Self::start(client, cleanup, source.locked())
    }

    fn start(mut socket: UnixStream, cleanup: thread::JoinHandle<()>, locked: bool) -> Result<Opening> {
        socket.set_read_timeout(Some(Duration::from_secs(180)))?;
        let response = receive(&mut socket, MAX_REPLY).context(AUTH)?;
        // Once connected, wait for the worker's transaction to finish. A client
        // timeout could otherwise present an applied batch as safe to repeat.
        socket.set_read_timeout(None)?;
        match response {
            Reply::Unlock { retry } if locked => {
                Ok(Opening::Unlock(PendingUnlock { socket, cleanup, retry }))
            }
            Reply::Ready(report) => {
                Ok(Opening::Ready(Self { socket, cleanup: Some(cleanup), closed: false, report }))
            }
            Reply::Error(message) => bail!("{message}"),
            _ => bail!(AUTH),
        }
    }

    fn request(&mut self, request: Request) -> Result<Option<Receipt>> {
        ensure!(!self.closed, TIMEOUT);
        // Mark the session unusable on a transport error. A partial frame
        // cannot safely be followed by another operation on this connection.
        let refresh = matches!(request, Request::Refresh);
        self.closed = true;
        send(&mut self.socket, &request).context(TIMEOUT)?;
        let response =
            receive(&mut self.socket, MAX_REPLY).context(if refresh { TIMEOUT } else { LOST })?;
        match response {
            Reply::Unlock { .. } => bail!(LOST),
            Reply::Applied(receipt, report) => {
                self.closed = report.is_none();
                self.report = report.unwrap_or_default();
                Ok(Some(receipt))
            }
            Reply::Ready(report) => {
                self.closed = false;
                self.report = report;
                Ok(None)
            }
            Reply::Error(message) => {
                self.closed = refresh;
                bail!("{message}")
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn sync(&mut self, selection: Selection) -> Result<Receipt> {
        self.report.review(&selection)?;
        let request = Request::Sync(selection);
        // A large settings import must not send an oversized frame and lose
        // the comparison session. Let the user remove changes and retry.
        ensure!(
            serde_json::to_vec(&request)?.len() <= MAX_REQUEST,
            "Too many changes in one batch. Select fewer devices."
        );
        self.request(request)?.context(TIMEOUT)
    }

    pub fn undo(&mut self) -> Result<Receipt> {
        self.request(Request::Undo)?.context(TIMEOUT)
    }

    pub fn refresh(&mut self) -> Result<()> {
        self.request(Request::Refresh).map(|_| ())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(Shutdown::Both);
        if let Some(cleanup) = self.cleanup.take() {
            let _ = cleanup.join();
        }
    }
}

#[cfg(test)]
pub(crate) fn fixture(locked: bool, write: bool) -> Result<Opening> {
    let (client, mut worker) = UnixStream::pair()?;
    let (state, files) = crate::engine::fixtures::with_access(write)?;
    let cleanup = thread::spawn(move || {
        let _files = files;
        if locked
            && (send(&mut worker, &Reply::Unlock { retry: false }).is_err()
                || read_unlock(&mut worker).is_err())
        {
            return;
        }
        let _ = serve(worker, Ok(state));
    });
    Session::start(client, cleanup, locked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Direction, Pair};

    fn ready(opening: Opening) -> Result<Session> {
        match opening {
            Opening::Ready(session) => Ok(session),
            Opening::Unlock(_) => bail!("Unexpected unlock request"),
        }
    }

    #[test]
    fn session_uses_the_full_worker_protocol() -> Result<()> {
        let mut app = ready(fixture(false, true)?)?;
        let before = app.report.clone();
        let direction = Direction::ToLinux;
        let links = app.report.pairs.iter().filter(|p| p.can_sync(direction)).map(Pair::link).collect();
        let result = app.sync(Selection::one_way(direction, links))?;
        assert!(result.warning.is_none());
        app.refresh()?;
        assert!(app.report.pairs.iter().all(|pair| pair.changes.is_empty()));
        app.undo()?;
        assert_eq!(app.report, before);
        Ok(())
    }

    #[test]
    fn creation_and_removal_use_the_worker_protocol() -> Result<()> {
        use crate::{DeviceAction, Operation};
        let mut session = ready(fixture(false, true)?)?;
        let before = session.report.clone();
        let id = |items: &[crate::Device], name| items.iter().find(|d| d.name == name).unwrap().id;
        let mouse = id(&before.windows_only, "Surface Mouse");
        let speaker = id(&before.linux_only, "Bose SoundLink");
        let mut plan = Selection::one_way(Direction::ToLinux, vec![]);
        plan.actions = vec![
            DeviceAction { id: mouse, target: Direction::ToLinux, operation: Operation::Add },
            DeviceAction { id: speaker, target: Direction::ToWindows, operation: Operation::Add },
        ];
        session.sync(plan.clone())?;
        assert!(session.sync(plan.clone()).is_err());
        assert_eq!(session.report.pairs.len(), before.pairs.len() + 2);
        session.undo()?;
        assert_eq!(session.report, before);
        for action in &mut plan.actions {
            action.operation = Operation::Remove;
            action.target = action.target.reverse();
        }
        session.sync(plan)?;
        assert_eq!(session.report.windows_only.len() + 1, before.windows_only.len());
        assert_eq!(session.report.linux_only.len() + 1, before.linux_only.len());
        session.undo()?;
        assert_eq!(session.report, before);
        Ok(())
    }

    #[test]
    fn reject_oversized_request_without_allocating_it() -> Result<()> {
        let (mut client, mut server) = UnixStream::pair()?;
        client.write_all(&u32::MAX.to_be_bytes())?;
        assert!(receive::<Request>(&mut server, MAX_REQUEST).is_err());
        Ok(())
    }

    #[test]
    fn disconnection_during_a_write_requires_a_new_comparison() -> Result<()> {
        let (client, mut worker) = UnixStream::pair()?;
        let cleanup = thread::spawn(move || {
            send(&mut worker, &Reply::Ready(Report::default())).unwrap();
            assert!(matches!(receive(&mut worker, MAX_REQUEST), Ok(Request::Undo)));
        });
        let mut app = ready(Session::start(client, cleanup, false)?)?;
        assert_eq!(app.undo().unwrap_err().to_string(), LOST);
        assert!(app.is_closed());
        assert_eq!(app.refresh().unwrap_err().to_string(), TIMEOUT);
        Ok(())
    }
}

#[cfg(test)]
mod unlock_tests {
    use super::*;

    #[test]
    fn retry_and_open_reuse_the_same_worker() -> Result<()> {
        let (client, mut worker) = UnixStream::pair()?;
        let cleanup = thread::spawn(move || {
            for retry in [false, true] {
                send(&mut worker, &Reply::Unlock { retry }).unwrap();
                let input = read_unlock(&mut worker).unwrap();
                assert!(input.as_str() == if retry { "second input" } else { "first input" });
            }
            send(&mut worker, &Reply::Ready(Report::default())).unwrap();
        });
        let mut opening = Session::start(client, cleanup, true)?;
        for (retry, text) in [(false, "first input"), (true, "second input")] {
            let Opening::Unlock(challenge) = opening else { bail!("Expected unlock step") };
            assert_eq!(challenge.retry, retry);
            opening = challenge.unlock(Zeroizing::new(text.into()))?;
        }
        assert!(matches!(opening, Opening::Ready(_)));
        Ok(())
    }

    #[test]
    fn cancel_closes_the_channel_without_sending_a_credential() -> Result<()> {
        for encrypted in [true, false] {
            let (client, mut worker) = UnixStream::pair()?;
            send(&mut worker, &Reply::Unlock { retry: false })?;
            worker.set_read_timeout(Some(Duration::from_secs(3)))?;
            let start = Session::start(client, thread::spawn(|| {}), encrypted);
            assert_eq!(matches!(start, Ok(Opening::Unlock(_))), encrypted);
            drop(start);
            assert_eq!(worker.read(&mut [0; 1])?, 0);
        }
        Ok(())
    }

    #[test]
    fn invalid_credential_frames_are_rejected_before_unlock() -> Result<()> {
        for data in [&[][..], b"contains\0nul", &[0xff], &vec![0; MAX_UNLOCK_BYTES + 1]] {
            let (mut client, mut worker) = UnixStream::pair()?;
            client.write_all(&(data.len() as u16).to_be_bytes())?;
            client.write_all(data)?;
            assert!(read_unlock(&mut worker).is_err());
        }
        Ok(())
    }
}
