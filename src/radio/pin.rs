//! An opt-in, one-use BlueZ pairing agent. It is registered only on the
//! connection issuing Pair and never becomes the desktop's default agent.
use super::{Address, Connection, Event, Nearby, ObjectPath, Proxy};
use anyhow::{Context, Result, ensure};
use async_channel::{Receiver, Sender};
use std::sync::Mutex;
use zbus::{DBusError, message::Header};
use zeroize::Zeroizing;

const PATH: &str = "/nz/jmw/Keyway/Pairing";
const MANAGER: &str = "org.bluez.AgentManager1";
const REJECTED: &str = "Unexpected pairing request.";

pub(crate) struct Prompt {
    pub peer: Address,
    pub name: String,
    pub numeric: bool,
    reply: Sender<Zeroizing<String>>,
}

impl Prompt {
    #[cfg(test)]
    pub(super) fn fixture(peer: &Nearby) -> (Self, Receiver<Zeroizing<String>>) {
        let (reply, rx) = async_channel::bounded(1);
        (Self { peer: peer.address, name: peer.name.clone(), numeric: true, reply }, rx)
    }

    #[cfg(feature = "desktop")]
    pub fn active(&self) -> bool {
        !self.reply.is_closed()
    }

    pub fn accepts(&self, text: &str) -> bool {
        if self.numeric {
            (1..=6).contains(&text.len()) && text.bytes().all(|c| c.is_ascii_digit())
        } else {
            (1..=16).contains(&text.len()) && text.bytes().all(|c| c.is_ascii_alphanumeric())
        }
    }

    pub fn hint(&self) -> &'static str {
        if self.numeric { "1–6 digits" } else { "1–16 letters or digits" }
    }

    pub fn respond(self, text: Zeroizing<String>) {
        if self.accepts(&text) {
            let _ = self.reply.try_send(text);
        }
        // Dropping the only sender also cancels the request on invalid input.
    }
}

#[derive(Debug, DBusError)]
#[zbus(prefix = "org.bluez.Error", impl_display = true)]
enum Error {
    Rejected(String),
    Canceled(String),
}

struct Agent {
    owner: String,
    device: Nearby,
    events: Sender<Event>,
    request: Mutex<Option<Sender<Zeroizing<String>>>>,
    answer: Receiver<Zeroizing<String>>,
}

impl Agent {
    fn check(&self, header: &Header<'_>) -> Result<(), Error> {
        if header.sender().is_some_and(|s| s.as_str() == self.owner) {
            Ok(())
        } else {
            Err(Error::Rejected(REJECTED.into()))
        }
    }

    async fn ask(
        &self,
        header: Header<'_>,
        device: ObjectPath<'_>,
        numeric: bool,
    ) -> Result<Zeroizing<String>, Error> {
        self.check(&header)?;
        if self.device.path != device.as_str() || self.answer.is_closed() {
            return Err(Error::Rejected(REJECTED.into()));
        }
        let reply = self
            .request
            .lock()
            .ok()
            .and_then(|mut tx| tx.take())
            .ok_or_else(|| Error::Rejected(REJECTED.into()))?;
        let prompt =
            Prompt { peer: self.device.address, name: self.device.name.clone(), numeric, reply };
        self.events
            .try_send(Event::Pin(prompt))
            .map_err(|_| Error::Canceled("Pairing closed.".into()))?;
        self.answer.recv().await.map_err(|_| Error::Canceled("Pairing canceled.".into()))
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    async fn request_pin_code(
        &self,
        device: ObjectPath<'_>,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<String, Error> {
        let mut pin = self.ask(header, device, false).await?;
        // Hand ownership of the single remaining string to the D-Bus reply.
        Ok(std::mem::take(&mut *pin))
    }

    async fn request_passkey(
        &self,
        device: ObjectPath<'_>,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<u32, Error> {
        self.ask(header, device, true).await?.parse().map_err(|_| Error::Rejected(REJECTED.into()))
    }

    fn cancel(&self, #[zbus(header)] header: Header<'_>) -> Result<(), Error> {
        self.check(&header)?;
        self.answer.close();
        Ok(())
    }

    fn release(&self, #[zbus(header)] header: Header<'_>) -> Result<(), Error> {
        self.cancel(header)
    }
}

pub(super) struct Registration<'a> {
    bus: &'a Connection,
    manager: Proxy<'a>,
    answer: Receiver<Zeroizing<String>>,
}

impl<'a> Registration<'a> {
    pub fn start(
        bus: &'a Connection,
        owner: &'a str,
        device: &Nearby,
        events: &Sender<Event>,
    ) -> Result<Self> {
        let (tx, answer) = async_channel::bounded(1);
        let agent = Agent {
            owner: owner.into(),
            device: device.clone(),
            events: events.clone(),
            request: Mutex::new(Some(tx)),
            answer: answer.clone(),
        };
        let manager = Proxy::new(bus, owner, "/org/bluez", MANAGER)?;
        let path = ObjectPath::try_from(PATH)?;
        ensure!(bus.object_server().at(path.clone(), agent)?, "Pairing is already in progress.");
        if let Err(e) = manager.call::<_, _, ()>("RegisterAgent", &(path, "KeyboardOnly")) {
            let _ = bus.object_server().remove::<Agent, _>(PATH);
            return Err(e).context("PIN entry unavailable. Try system pairing.");
        }
        Ok(Self { bus, manager, answer })
    }
}

impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.answer.close();
        if let Ok(path) = ObjectPath::try_from(PATH) {
            let _ = self.manager.call::<_, _, ()>("UnregisterAgent", &(path,));
        }
        let _ = self.bus.object_server().remove::<Agent, _>(PATH);
    }
}
